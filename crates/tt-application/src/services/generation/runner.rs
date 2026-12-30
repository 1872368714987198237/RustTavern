use std::collections::HashSet;
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::sync::mpsc::unbounded_channel;
use tokio::sync::{oneshot, watch};
use tt_domain::models::chat::Chat;
use tt_domain::models::regex_script::RegexPlacement;

use crate::dto::chat_completion_dto::ChatCompletionGenerateRequestDto;
use crate::dto::chat_history_dto::{ChatHistoryLocator, CurrentCommitReason};
use crate::dto::settings_dto::{UserSettingsPatchDto, UserSettingsPatchOpDto};
use crate::dto::tokenization_dto::OpenAiTokenCountRequestDto;
use crate::errors::ApplicationError;
use crate::services::message_renderer::RenderRequest;
use crate::services::tokenization_service::TokenizationService;

use super::retry::{is_retryable_error_code, observed_completion_tokens};
use super::{
    CalibrationReport, GenerationEvent, GenerationRequest, GenerationResult, GenerationService, GenerationSink, HtmlThrottle, InFlight,
    MAX_TOOL_ROUNDS, PersistSettings, PersistedMessage, Phase, RENDER_INTERVAL, RenderCache, RenderContext, StreamError, ToolCallOutcome, ToolRunRecord,
    calibration, persist, persist_error, request, stream,
};

/// Marks a generation failed if its spawned task panics before reaching a
/// terminal phase, so `has_active_for_chat`, `wait` and subscribers never hang.
pub(super) struct RunDropGuard {
    entry: Option<Arc<InFlight>>,
}

impl RunDropGuard {
    pub(super) fn new(entry: Arc<InFlight>) -> Self {
        Self { entry: Some(entry) }
    }

    pub(super) fn disarm(&mut self) {
        self.entry = None;
    }
}

impl Drop for RunDropGuard {
    fn drop(&mut self) {
        let Some(entry) = self.entry.take() else {
            return;
        };
        entry.pending_tools.lock().unwrap_or_else(PoisonError::into_inner).clear();
        {
            let mut machine = entry.lock();
            if !machine.is_terminal() {
                let _ = machine.fail("internal", "generation task panicked");
            }
        }
        // Unwinding skips the normal completion path: always mark the entry
        // ended so `has_active_for_chat` and `wait` cannot hang.
        *entry.finished_at.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        entry.done.send_replace(true);
    }
}

impl GenerationService {
    pub(super) async fn run(self: Arc<Self>, request: GenerationRequest, entry: Arc<InFlight>, sink: Arc<dyn GenerationSink>) {
        let sink: &dyn GenerationSink = sink.as_ref();
        let id = request.id.clone();
        let operation = request.operation;
        let scope = json!({ "generation_id": id, "operation": operation, "character": request.character, "chat": request.chat });
        for event in entry.lock().begin() {
            entry.emit(sink, &event);
        }
        sink.publish("generation_started", &scope);

        let mut base_payload = request.prepared.payload.clone();
        let local_schemas = request.tool_executor.as_ref().map(|executor| executor.tool_schemas()).unwrap_or_default();
        let schemas = combine_tool_schemas(local_schemas, request.delegated_tools.clone());
        request::attach_tools(&mut base_payload, schemas);
        let delegated_tool_names: HashSet<String> = request.delegated_tools.iter().filter_map(tool_function_name).map(str::to_string).collect();

        let max_tool_rounds = request.max_tool_rounds.min(MAX_TOOL_ROUNDS);
        let auto_retry = request.auto_retry.normalized();
        let mut throttle = HtmlThrottle::new(RENDER_INTERVAL);
        let mut cache = RenderCache::default();
        let mut tool_runs: Vec<ToolRunRecord> = Vec::new();
        let mut first_prompt_tokens: Option<u32> = None;
        let mut aborted = false;
        let mut failed = false;
        let mut attempt: u32 = 0;

        'attempts: loop {
            if entry.lock().is_aborted() {
                aborted = true;
                break 'attempts;
            }
            let mut payload = base_payload.clone();
            let mut round: usize = 0;
            let mut attempt_error: Option<(String, String)> = None;
            tool_runs.clear();

        'rounds: loop {
            if entry.lock().is_aborted() {
                aborted = true;
                break;
            }

            let (sender, mut receiver) = unbounded_channel::<String>();
            let gateway_task = {
                let gateway = Arc::clone(&self.gateway);
                let gateway_id = id.clone();
                let payload = ChatCompletionGenerateRequestDto { payload: payload.clone() };
                Some(tokio::spawn(async move { gateway.stream(payload, &gateway_id, sender).await }))
            };

            let mut stream_error: Option<StreamError> = None;
            let mut stopped_by_marker = false;
            while let Some(chunk) = receiver.recv().await {
                let items = match stream::parse_chunk(&chunk, request.prepared.wire) {
                    Ok(items) => items,
                    Err(error) => {
                        stream_error = Some(error);
                        self.gateway.cancel(&id);
                        break;
                    }
                };
                let mut dirty = false;
                let events: Vec<GenerationEvent> = {
                    let mut machine = entry.lock();
                    items
                        .into_iter()
                        .flat_map(|item| machine.apply(item))
                        .inspect(|event| dirty |= matches!(event, GenerationEvent::Delta { .. }))
                        .collect()
                };
                for event in &events {
                    entry.emit(sink, event);
                }
                let (stopped, aborted_now, display_text) = {
                    let machine = entry.lock();
                    (machine.is_stopped(), machine.is_aborted(), machine.display_text().to_string())
                };
                if stopped || aborted_now {
                    self.gateway.cancel(&id);
                    stopped_by_marker = stopped;
                    break;
                }
                if dirty
                    && throttle.due(Instant::now())
                    && cache.get(&display_text).is_none()
                    && let Some(render) = &request.render
                {
                    let html = self.render(render, &display_text, true).await;
                    cache.put(&display_text, html.clone());
                    throttle.rendered(Instant::now());
                    let event = GenerationEvent::Html { html, text: display_text.clone(), is_final: false };
                    entry.emit(sink, &event);
                    sink.publish("message_updated", &json!({ "generation_id": id, "character": request.character, "chat": request.chat, "text": display_text, "is_final": false }));
                }
            }

            let outcome = match gateway_task {
                Some(task) => task.await.unwrap_or_else(|error| Err(ApplicationError::InternalError(format!("Stream task join failed: {error}")))),
                None => Ok(()),
            };
            if round == 0 && first_prompt_tokens.is_none() {
                first_prompt_tokens = entry.lock().usage().map(|usage| usage.prompt_tokens).filter(|prompt| *prompt > 0);
            }
            let phase = entry.lock().phase();
            if phase == Phase::Aborted {
                aborted = true;
                break 'attempts;
            }
            if let Some(error) = stream_error {
                attempt_error = Some(stream_failure(&error));
                break 'rounds;
            }
            if !stopped_by_marker && let Err(error) = outcome {
                attempt_error = Some(failure(&error));
                break 'rounds;
            }

            let (round_text, mut calls) = {
                let machine = entry.lock();
                (machine.text().to_string(), machine.tool_calls().to_vec())
            };
            calls.retain(|call| call.id.is_some() || call.name.is_some() || !call.arguments.is_empty());

            if round < max_tool_rounds && !calls.is_empty() && !stopped_by_marker {
                let mut round_results: Vec<(String, String, String)> = Vec::with_capacity(calls.len());
                let mut aborted_mid_round = false;
                for (index, call) in calls.iter_mut().enumerate() {
                    if entry.lock().is_aborted() {
                        aborted_mid_round = true;
                        break;
                    }
                    if call.id.as_deref().is_none_or(|call_id| call_id.trim().is_empty()) {
                        call.id = Some(format!("call_{round}_{index}"));
                    }
                    let call_id = call.id.clone().unwrap_or_else(|| format!("call_{round}_{index}"));
                    let name = call.name.clone().unwrap_or_default();
                    let arguments = call.arguments.clone();
                    let local_executor = request.tool_executor.as_ref().filter(|executor| executor.is_local(&name));
                    let delegated = local_executor.is_none() && delegated_tool_names.contains(&name);
                    // Register the pending call BEFORE emitting the request:
                    // a fast host may answer synchronously from the frame.
                    let mut pending_receiver = None;
                    if delegated {
                        let (sender, receiver) = oneshot::channel();
                        entry.pending_tools.lock().unwrap_or_else(PoisonError::into_inner).insert(call_id.clone(), sender);
                        pending_receiver = Some(receiver);
                    }
                    entry.emit(
                        sink,
                        &GenerationEvent::ToolCallRequest {
                            call_id: call_id.clone(),
                            name: name.clone(),
                            arguments: arguments.clone(),
                            delegated,
                        },
                    );

                    let outcome = match local_executor {
                        Some(executor) => Some(executor.execute_local(call).await),
                        None if !delegated => Some(ToolCallOutcome {
                            ok: false,
                            content: format!("Unknown tool: {name}"),
                            data: Value::Null,
                            card_kind: None,
                        }),
                        None => {
                            let receiver = pending_receiver.expect("a delegated call registered its receiver");
                            let abort_watch = entry.abort_watch.subscribe();
                            let outcome = tokio::select! {
                                biased;
                                () = wait_for_abort(abort_watch) => None,
                                result = receiver => Some(result.unwrap_or_else(|_| ToolCallOutcome {
                                    ok: false,
                                    content: "Tool execution was cancelled".to_string(),
                                    data: Value::Null,
                                    card_kind: None,
                                })),
                                () = tokio::time::sleep(request.tool_timeout) => Some(ToolCallOutcome {
                                    ok: false,
                                    content: "Tool execution timed out".to_string(),
                                    data: Value::Null,
                                    card_kind: None,
                                }),
                            };
                            entry.pending_tools.lock().unwrap_or_else(PoisonError::into_inner).remove(&call_id);
                            if outcome.is_none() || entry.lock().is_aborted() {
                                aborted_mid_round = true;
                                break;
                            }
                            outcome
                        }
                    };
                    let Some(outcome) = outcome else {
                        aborted_mid_round = true;
                        break;
                    };

                    entry.emit(
                        sink,
                        &GenerationEvent::ToolResult {
                            call_id: call_id.clone(),
                            name: name.clone(),
                            ok: outcome.ok,
                            content: outcome.content.clone(),
                            data: outcome.data.clone(),
                            card_kind: outcome.card_kind.clone(),
                        },
                    );
                    tool_runs.push(ToolRunRecord {
                        call_id: call_id.clone(),
                        name: name.clone(),
                        arguments,
                        ok: outcome.ok,
                        content: outcome.content.clone(),
                        data: outcome.data,
                        card_kind: outcome.card_kind,
                    });
                    round_results.push((call_id, name, outcome.content));
                    if entry.lock().is_aborted() {
                        aborted_mid_round = true;
                        break;
                    }
                }
                if aborted_mid_round || entry.lock().is_aborted() {
                    aborted = true;
                    break 'rounds;
                }
                request::append_tool_round_messages(&mut payload, &round_text, &calls, &round_results);
                entry.lock().start_next_round();
                round += 1;
                continue 'rounds;
            }
            break 'rounds;
        }

            if aborted || entry.lock().is_aborted() {
                aborted = true;
                break 'attempts;
            }

            let allow_retry = auto_retry.enabled && attempt < auto_retry.max_retries;
            let retry_reason = if let Some((code, message)) = attempt_error {
                if allow_retry && auto_retry.retry_on_error && is_retryable_error_code(&code) {
                    Some(format!("API 错误: {message}"))
                } else {
                    self.fail(&entry, sink, &scope, code, message);
                    failed = true;
                    break 'attempts;
                }
            } else {
                let (text, usage) = {
                    let machine = entry.lock();
                    (machine.text().to_string(), machine.usage())
                };
                if allow_retry && auto_retry.retry_on_empty && text.trim().is_empty() {
                    Some("输出为空".to_string())
                } else if allow_retry && auto_retry.min_tokens > 0 {
                    let observed = observed_completion_tokens(usage, &text);
                    if observed < auto_retry.min_tokens {
                        Some(format!("输出不足 {} tokens（实得 {}）", auto_retry.min_tokens, observed))
                    } else {
                        None
                    }
                } else {
                    None
                }
            };

            let Some(reason) = retry_reason else {
                break 'attempts;
            };
            let delay_ms = (auto_retry.retry_delay_ms as f64 * auto_retry.backoff_multiplier.powi(attempt as i32))
                .clamp(200.0, 60_000.0) as u64;
            let event = GenerationEvent::RetryScheduled {
                attempt: attempt + 1,
                max_retries: auto_retry.max_retries,
                delay_ms,
                reason,
            };
            entry.emit(sink, &event);
            let abort_wait = wait_for_abort(entry.abort_watch.subscribe());
            tokio::pin!(abort_wait);
            tokio::select! {
                biased;
                () = &mut abort_wait => {
                    aborted = true;
                }
                () = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
            }
            if aborted || entry.lock().is_aborted() {
                aborted = true;
                break 'attempts;
            }
            entry.lock().reset_for_retry(chrono::Utc::now());
            attempt += 1;
        }

        if failed {
            *entry.finished_at.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
            entry.done.send_replace(true);
            return;
        }
        entry.lock().set_tool_runs(tool_runs);
        let finished = entry.lock().finish(chrono::Utc::now());
        for event in &finished {
            entry.emit(sink, event);
        }
        let was_aborted = aborted || entry.lock().is_aborted();
        if !was_aborted
            && let Some(executor) = &request.tool_executor
            && let Err(error) = executor.finish().await
        {
            let (code, message) = failure(&error);
            tracing::error!(generation_id = %id, code = %code, "the tool executor could not finish: {message}");
            entry.lock().record_error(code, message);
        }
        self.complete(&request, &entry, sink, &mut cache, was_aborted, first_prompt_tokens).await;
        *entry.finished_at.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        // `send_replace`, not `send`: a `wait` subscriber may subscribe after
        // the run ended, and must still observe the terminal value.
        entry.done.send_replace(true);
    }

    /// The stream ended: save the reply, the variables and the calibration,
    /// send the final `html` and `done`.
    async fn complete(
        self: &Arc<Self>,
        request: &GenerationRequest,
        entry: &InFlight,
        sink: &dyn GenerationSink,
        cache: &mut RenderCache,
        aborted: bool,
        calibration_prompt_tokens: Option<u32>,
    ) {
        let id = &request.id;
        let Some(result) = entry.lock().result() else {
            return;
        };
        let mut final_text = result.text.clone();
        if request.operation.persists() {
            match self.persist(request, &result).await {
                Ok(Some((message, text))) => {
                    final_text = text;
                    entry.lock().record_persistence(Some(PersistedMessage { index: message.message_index.unwrap_or(0), swipe_id: message.swipe_id.unwrap_or(0), text: final_text.clone() }));
                    if let Some(chat_file) = request.chat.as_deref() {
                        let target = format!("{}/{}", request.character, chat_file);
                        sink.resource_changed("chat", "updated", Some(&target), request.client_id.as_deref());
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    // The reply failed to save, but the generation itself
                    // finished: record the error for `status`/`wait` instead
                    // of emitting an `error` frame, so the stream ends with
                    // the single terminal `done` (with `persisted: false`).
                    let (code, message) = failure(&error);
                    tracing::error!(generation_id = %id, code = %code, "the reply could not be saved: {message}");
                    entry.lock().record_error(code, message);
                }
            }
        } else {
            final_text = request.cleanup.clean(&result.text, true);
        }
        *entry.final_text.lock().unwrap_or_else(PoisonError::into_inner) = Some(final_text.clone());
        if let Err(error) = self.save_variables(request).await {
            let (code, message) = failure(&error);
            tracing::warn!(generation_id = %id, code = %code, "the variables could not be saved: {message}");
            entry.lock().record_error(code, message);
        }
        let local_schemas = request.tool_executor.as_ref().map(|executor| executor.tool_schemas()).unwrap_or_default();
        let has_tools = !local_schemas.is_empty() || !request.delegated_tools.is_empty();
        if !has_tools
            && let Some(report) = self.record_calibration(request, calibration_prompt_tokens).await
        {
            entry.lock().record_calibration(report);
        }

        if let Some(render) = &request.render {
            let text = entry.lock().display_text().to_string();
            let text = if final_text.starts_with(&text) { final_text } else { text };
            let html = match cache.get(&text) {
                Some(html) => html.to_string(),
                None => self.render(render, &text, false).await,
            };
            entry.emit(sink, &GenerationEvent::Html { html, text: text.clone(), is_final: true });
            sink.publish("message_updated", &json!({ "generation_id": id, "character": request.character, "chat": request.chat, "text": text, "is_final": true }));
        }
        if let Some(done) = entry.lock().done_event() {
            entry.emit(sink, &done);
        }
        let snapshot = entry.lock().snapshot();
        sink.publish(
            "generation_done",
            &json!({ "generation_id": id, "operation": request.operation, "character": request.character, "chat": request.chat, "status": snapshot.phase, "aborted": aborted, "message_index": snapshot.message_index, "swipe_id": snapshot.swipe_id, "persisted": snapshot.persisted }),
        );
    }

    /// Applies the reply to the chat and saves it. Returns where it went and
    /// the stored text.
    async fn persist(&self, request: &GenerationRequest, result: &GenerationResult) -> Result<Option<(persist::Persisted, String)>, ApplicationError> {
        let Some(chat_file) = request.chat.as_deref() else {
            return Err(ApplicationError::ValidationError("A chat is required to save a reply".to_string()));
        };
        // Count before reading the chat: no `.await` between the read and the
        // write, so a concurrent edit cannot slip in during token counting.
        let token_count = match (&self.tokenization, request.count_tokens) {
            (Some(tokenization), true) => count_tokens(tokenization, &request.prepared.model, result).await,
            _ => None,
        };
        let mut chat: Chat = self.chats.get_chat(&request.character, chat_file).await?;
        let settings = PersistSettings { continue_postfix: request.continue_postfix.clone(), cleanup: &request.cleanup, token_count };
        let persisted = persist::apply(&mut chat, request.operation, result, &settings).map_err(persist_error)?;
        let stored = persisted
            .message_index
            .and_then(|index| chat.messages.get(index))
            .map(|message| message.mes.clone())
            .unwrap_or_else(|| result.text.clone());
        self.chats.save(&chat).await?;
        self.note_committed(&request.character, chat_file).await;
        Ok(Some((persisted, stored)))
    }

    /// The variables the macros set: the chat's own into the chat header,
    /// the global ones into the settings document. Only what changed.
    async fn save_variables(&self, request: &GenerationRequest) -> Result<(), ApplicationError> {
        let Some(macros) = &request.macros else {
            return Ok(());
        };
        let variables = macros.environment().variables;
        // Compare with what is stored even when the map is now empty: deleting
        // the last variable must persist `{}`.
        if let Some(chat_file) = request.chat.as_deref() {
            let stored = self.chats.get_character_chat_metadata(&request.character, chat_file).await?;
            let stored = object_of(stored.get("variables"));
            let local = serde_json::to_value(&variables.local)
                .map_err(|error| ApplicationError::InternalError(format!("Could not serialize local variables: {error}")))?;
            if Value::Object(stored) != local {
                self.chats.set_character_chat_metadata_variables(&request.character, chat_file, local).await?;
            }
        }
        let document = self.settings.sillytavern_document().await?;
        let stored = object_of(document.pointer("/extension_settings/variables/global"));
        let global = serde_json::to_value(&variables.global)
            .map_err(|error| ApplicationError::InternalError(format!("Could not serialize global variables: {error}")))?;
        if Value::Object(stored) != global {
            let ops = calibration::set_nested(&document, &["extension_settings", "variables", "global"], global);
            self.save_settings(ops).await?;
        }
        Ok(())
    }

    /// The usage against the estimate, stored for the next request.
    async fn record_calibration(
        &self,
        request: &GenerationRequest,
        calibration_prompt_tokens: Option<u32>,
    ) -> Option<CalibrationReport> {
        // Round 0's prompt usage only: an accumulated multi-round total or a
        // prompt with attached tool schemas would skew the multiplier.
        let reported = calibration_prompt_tokens?;
        if reported == 0 || request.estimated_prompt_tokens == 0 {
            return None;
        }
        let updated = request.calibration.observe(reported, request.estimated_prompt_tokens);
        let document = match self.settings.sillytavern_document().await {
            Ok(document) => document,
            Err(error) => {
                tracing::warn!(%error, "the token calibration could not read the settings");
                return Some(CalibrationReport { applied: request.calibration.multiplier(), updated: updated.multiplier(), samples: updated.samples });
            }
        };
        let ops = calibration::patch_ops(&document, &request.prepared.connection_key, updated);
        if let Err(error) = self.save_settings(ops).await {
            tracing::warn!(%error, "the token calibration could not be saved");
        }
        Some(CalibrationReport { applied: request.calibration.multiplier(), updated: updated.multiplier(), samples: updated.samples })
    }

    /// A settings patch against the current revision; once more when the
    /// document changed in between.
    async fn save_settings(&self, ops: Vec<UserSettingsPatchOpDto>) -> Result<(), ApplicationError> {
        for attempt in 0..2 {
            let revision = self.settings.get_sillytavern_settings().await?.rusttavern_settings_revision;
            let document = self.settings.sillytavern_document().await?;
            let ops = if attempt == 0 { ops.clone() } else { rebase_ops(&ops, &document) };
            match self
                .settings
                .save_user_settings_patch(UserSettingsPatchDto { hash_algorithm: revision.hash_algorithm, base_hash: revision.settings_hash, ops })
                .await
            {
                Ok(_) => return Ok(()),
                Err(ApplicationError::Conflict(_)) if attempt == 0 => continue,
                Err(error) => return Err(error),
            }
        }
        Err(ApplicationError::Conflict("The settings changed while saving".to_string()))
    }

    async fn render(&self, render: &RenderContext, text: &str, streaming: bool) -> String {
        let request = RenderRequest {
            text: text.to_string(),
            placement: RegexPlacement::AiOutput,
            depth: Some(0),
            is_first: render.is_first,
            is_system: false,
            streaming,
            character_name: render.character_name.clone(),
            user_name: render.user_name.clone(),
            author_name: render.author_name.clone(),
            macros: render.macros.clone().map(|macros| macros as Arc<dyn crate::services::regex_service::MacroExpander>),
        };
        match self.renderer.render(Arc::clone(&render.scripts), request).await {
            Ok(rendered) => rendered.html,
            Err(error) => {
                tracing::warn!(%error, "the streaming message could not be rendered");
                String::new()
            }
        }
    }

    fn fail(&self, entry: &InFlight, sink: &dyn GenerationSink, scope: &Value, code: String, message: String) {
        let events = entry.lock().fail(code, message);
        for event in &events {
            entry.emit(sink, event);
        }
        let snapshot = entry.lock().snapshot();
        sink.publish(
            "generation_done",
            &json!({ "generation_id": scope["generation_id"], "operation": scope["operation"], "character": scope["character"], "chat": scope["chat"], "status": snapshot.phase, "persisted": false }),
        );
    }

    pub(super) async fn note_committed(&self, character: &str, chat_file: &str) {
        if let Some(history) = &self.history {
            history
                .note_current_committed(
                    ChatHistoryLocator::Character { character_id: character.to_string(), file_name: chat_file.to_string() },
                    CurrentCommitReason::GenerationCheckpoint,
                )
                .await;
        }
    }
}

/// `extra.token_count`: the legacy counted `reasoning + mes` with the model's tokenizer.
async fn count_tokens(tokenization: &TokenizationService, model: &str, result: &GenerationResult) -> Option<u32> {
    let content = format!("{}{}", result.reasoning, result.text);
    if content.is_empty() {
        return None;
    }
    match tokenization
        .count_openai_tokens(OpenAiTokenCountRequestDto { model: model.to_string(), messages: vec![json!({ "role": "assistant", "content": content })] })
        .await
    {
        Ok(count) => u32::try_from(count.token_count).ok(),
        Err(error) => {
            tracing::warn!(%error, "the reply's token count fell back to nothing");
            None
        }
    }
}

/// The variables object of a settings or metadata value; `{}` when absent.
fn object_of(value: Option<&Value>) -> serde_json::Map<String, Value> {
    value.and_then(Value::as_object).cloned().unwrap_or_default()
}

/// After a conflict, the same write against the document as it is now.
fn rebase_ops(ops: &[UserSettingsPatchOpDto], document: &Value) -> Vec<UserSettingsPatchOpDto> {
    ops.iter()
        .map(|op| match op {
            UserSettingsPatchOpDto::Set { path, value } => {
                let merged = merge_with_document(value, document, path);
                UserSettingsPatchOpDto::Set { path: path.clone(), value: merged }
            }
            other => other.clone(),
        })
        .collect()
}

/// The leaf keys of `value` written over what the document has at `path`.
fn merge_with_document(value: &Value, document: &Value, path: &[String]) -> Value {
    let current = path.iter().try_fold(document, |cursor, segment| cursor.get(segment).filter(|found| found.is_object()));
    let (Some(current), Some(incoming)) = (current.and_then(Value::as_object), value.as_object()) else {
        return value.clone();
    };
    let mut merged = current.clone();
    for (key, value) in incoming {
        merged.insert(key.clone(), value.clone());
    }
    Value::Object(merged)
}

fn failure(error: &ApplicationError) -> (String, String) {
    match error {
        ApplicationError::UpstreamFailure(failure) => ("upstream_failure".to_string(), failure.to_string()),
        ApplicationError::Cancelled(message) => ("cancelled".to_string(), message.clone()),
        ApplicationError::RateLimited(message) => ("too_many_requests".to_string(), message.clone()),
        ApplicationError::ValidationError(message) => ("bad_request".to_string(), message.clone()),
        ApplicationError::Conflict(message) => ("conflict".to_string(), message.clone()),
        ApplicationError::NotFound(message) => ("not_found".to_string(), message.clone()),
        ApplicationError::Unauthorized(message) | ApplicationError::PermissionDenied(message) => ("unauthorized".to_string(), message.clone()),
        ApplicationError::Transient(message) | ApplicationError::InternalError(message) => ("internal".to_string(), message.clone()),
    }
}

fn stream_failure(error: &StreamError) -> (String, String) {
    match error {
        StreamError::Upstream { code, message } => ("upstream_failure".to_string(), format!("{code}: {message}")),
        StreamError::InvalidJson(raw) => ("invalid_stream".to_string(), format!("Invalid JSON in the upstream stream: {raw}")),
    }
}

/// The OpenAI tool name of a function definition, if it has one.
fn tool_function_name(tool: &Value) -> Option<&str> {
    tool.get("function")
        .and_then(|function| function.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

/// Combines local and delegated tool definitions; local definitions win a
/// collision on the same function name.
pub(super) fn combine_tool_schemas(local: Vec<Value>, delegated: Vec<Value>) -> Vec<Value> {
    let mut seen = HashSet::new();
    let mut tools = Vec::new();
    for tool in local.into_iter().chain(delegated) {
        if let Some(name) = tool_function_name(&tool)
            && !seen.insert(name.to_string())
        {
            continue;
        }
        tools.push(tool);
    }
    tools
}

/// Resolves as soon as the generation is aborted.
async fn wait_for_abort(mut receiver: watch::Receiver<bool>) {
    let _ = receiver.wait_for(|aborted| *aborted).await;
}
