//! Live streaming, global event sync, and interactive state operations.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::Value;

use crate::api::{
    Chat, Client, DiceRoll, GlobalEvent, ReactionMode, ResourceChanged, Started, StreamFrame,
    ToolRun, WidgetCardAction,
};

use super::types::{Effect, JobKind, Live, Modal, RetryNotice, optional};
use super::worker::{
    backoff_delay, card_event_body, chat_target_character, chat_target_touches_open, land,
    resync_event, sleep_interruptibly, started_generation,
};
use super::App;

impl App {
    fn ensure_events_listener(&mut self) {
        let identity = self.connection.base_url.clone();
        if self.event_cancel.is_some() && self.event_connection.as_deref() == Some(identity.as_str())
        {
            return;
        }
        self.stop_events_listener();
        let cancel = Arc::new(AtomicBool::new(false));
        self.event_cancel = Some(cancel.clone());
        self.event_connection = Some(identity);
        let connection = self.connection.clone();
        let tx = self.effect_tx.clone();
        let revision = self.revision.clone();
        let spawned = std::thread::Builder::new()
            .name("rusttavern-events".to_string())
            .spawn(move || {
                let mut attempt: u32 = 0;
                while !cancel.load(Ordering::Relaxed) {
                    let connected_tx = tx.clone();
                    let reconnecting = attempt > 0;
                    let mut connected_now = false;
                    let since = revision.load(Ordering::Relaxed);
                    let since = (since > 0).then_some(since);
                    let result = Client::new(&connection).stream_events(
                        since,
                        &cancel,
                        |event| match event {
                            GlobalEvent::ResourceChanged(changed) => {
                                if let Some(rev) = changed.revision {
                                    revision.fetch_max(rev, Ordering::Relaxed);
                                }
                                tx.send(Effect::Remote(changed));
                            }
                            GlobalEvent::Resync { current_revision } => {
                                if let Some(rev) = current_revision {
                                    revision.fetch_max(rev, Ordering::Relaxed);
                                }
                                tx.send(Effect::Remote(resync_event()));
                            }
                            GlobalEvent::Other { .. } => {}
                        },
                        || {
                            connected_now = true;
                            if reconnecting {
                                connected_tx.send(Effect::Remote(resync_event()));
                            }
                        },
                    );
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    // Clean EOF (server restart) and transport errors both
                    // back off; otherwise a restarted server would spin.
                    let _ = result;
                    if connected_now {
                        attempt = 0;
                    }
                    sleep_interruptibly(&cancel, backoff_delay(attempt));
                    attempt = attempt.saturating_add(1);
                }
            });
        if spawned.is_err() {
            self.event_cancel = None;
            self.event_connection = None;
        }
    }

    pub(super) fn stop_events_listener(&mut self) {
        if let Some(cancel) = self.event_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.event_connection = None;
    }

    /// Rolls `formula`, or the tray's own when empty. Label, DC and the
    /// target are sent when filled in; recording needs an open chat.
    pub fn roll(&mut self, formula: &str) {
        let Some(formula) = optional(formula).or_else(|| optional(&self.tray.formula)) else {
            self.notify("先输入骰子公式，例如 1d20+3", true);
            return;
        };
        let number = |text: &str| optional(text).map(|text| text.parse::<i64>());
        let (dc, target) = (number(&self.tray.dc), number(&self.tray.target_under));
        if matches!(dc, Some(Err(_))) || matches!(target, Some(Err(_))) {
            self.notify("DC 与目标必须是整数", true);
            return;
        }
        let (character, chat) = self.scope().unzip();
        self.post(JobKind::RollDice(DiceRoll {
            formula,
            label: optional(&self.tray.label),
            dc: dc.and_then(|number| number.ok()),
            target_under: target.and_then(|number| number.ok()),
            character,
            chat,
            record_event: Some(self.tray.record_event),
        }));
    }

    /// Reads the interactive state and native cards of the open chat again.
    pub fn refresh_state(&mut self) {
        if let Some((character, chat)) = self.scope() {
            self.post(JobKind::State {
                character: character.clone(),
                chat: chat.clone(),
            });
            self.post(JobKind::Cards { character, chat });
        }
    }

    pub fn set_reaction_mode(&mut self, mode: ReactionMode) {
        if let Some((character, chat)) = self.scope() {
            self.post(JobKind::PatchState {
                character,
                chat,
                patch: None,
                reaction_mode: Some(mode),
            });
        }
    }

    pub fn rollback(&mut self, target_version: u64) {
        if let Some((character, chat)) = self.scope() {
            self.post(JobKind::Rollback {
                character,
                chat,
                target_version,
            });
        }
    }

    /// Marks every pending event consumed (「清空」).
    pub fn consume(&mut self) {
        if let Some((character, chat)) = self.scope() {
            self.post(JobKind::Consume { character, chat });
        }
    }

    /// 「让 TA 回应」: the pending events are cleared and a reply is asked
    /// for them in one go.
    pub fn react(&mut self) {
        if self.live.is_some() {
            self.notify("生成进行中，先按停止", true);
            return;
        }
        let summaries: Vec<String> = self
            .interactive
            .iter()
            .flat_map(|state| state.pending())
            .filter_map(|event| optional(&event.summary))
            .collect();
        let text = if summaries.is_empty() {
            "请对这些互动事件做出回应。".to_string()
        } else {
            format!("（互动事件：{}）请对此做出回应。", summaries.join("；"))
        };
        self.consume();
        self.start(Some(text));
    }

    /// Runs a native widget card action (`POST /api/v1/interactive/events`).
    pub fn trigger_card_action(&mut self, action: &WidgetCardAction) {
        let Some((character, chat)) = self.scope() else {
            return;
        };
        let body = card_event_body(action, &character, &chat);
        self.post(JobKind::WidgetEvent { body });
    }

    pub fn abort(&mut self) {
        let Some(id) = self.live.as_ref().map(|live| live.generation_id.clone()) else {
            return;
        };
        self.post(JobKind::Abort(Some(id)));
    }

    /// Reads a generation's stream on its own thread, so aborts and other
    /// requests keep flowing while it runs.
    fn follow(&mut self, started: Started) {
        let Started {
            generation_id,
            estimated_prompt_tokens,
        } = started;
        self.follow_stream(generation_id, estimated_prompt_tokens, false);
    }

    /// Follows another device's live generation read-only, so this desktop
    /// watches the phone's reply through the same 33 ms coalescer.
    fn follow_remote(&mut self, generation_id: &str) {
        if self.live.is_some() {
            return;
        }
        self.follow_stream(generation_id.to_string(), 0, true);
    }

    fn follow_stream(
        &mut self,
        generation_id: String,
        estimated_prompt_tokens: usize,
        remote: bool,
    ) {
        let connection = self.connection.clone();
        let tx = self.effect_tx.clone();
        self.live = Some(Live {
            generation_id: generation_id.clone(),
            estimated_prompt_tokens,
            text: String::new(),
            reasoning: String::new(),
            runs: Vec::new(),
            retry: None,
            remote,
        });
        std::thread::Builder::new()
            .name("rusttavern-stream".to_string())
            .spawn(move || {
                let result = Client::new(&connection).stream(
                    &generation_id,
                    &AtomicBool::new(false),
                    |frame| {
                        let _ = tx.send(Effect::Stream(frame));
                    },
                );
                if let Err(error) = result {
                    let _ = tx.send(Effect::Stream(StreamFrame::Error {
                        code: "stream".to_string(),
                        message: error.to_string(),
                    }));
                }
            })
            .expect("spawn a stream reader");
    }

    pub(super) fn apply(&mut self, effect: Effect) {
        match effect {
            other @ (Effect::Characters(_)
            | Effect::Chats { .. }
            | Effect::Chat { .. }
            | Effect::Earlier { .. }
            | Effect::MessageSaved { .. }
            | Effect::Saved { .. }
            | Effect::Checkpoint { .. }
            | Effect::Prompt(_)
            | Effect::Assistant(_)
            | Effect::NewChat(_)
            | Effect::Backups(_)
            | Effect::BackupCreated(_)
            | Effect::BackupRestored(_)
            | Effect::CherryImported(_)) => self.apply_chat(other),
            Effect::Health(Ok(())) => {
                self.link = super::Link::Online;
                self.ensure_events_listener();
                self.post(JobKind::Characters);
                self.post(JobKind::Presets);
                self.post(JobKind::Settings);
                self.post(JobKind::Connections);
            }
            Effect::Health(Err(error)) => self.link = super::Link::Offline(error.to_string()),
            Effect::Cards { file, result } => match result {
                Ok(cards) => {
                    if self.chat_file.as_deref() == Some(file.as_str()) {
                        self.cards = Some(cards);
                    }
                }
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::WidgetEvent(result) => match result {
                Ok(_) => self.refresh_state(),
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::Dice(Ok(rolled)) => {
                self.tray.last = Some(rolled.result);
                if rolled.widget_event.is_some() {
                    self.refresh_state();
                }
            }
            Effect::Dice(Err(error)) => self.notify(error.to_string(), true),
            Effect::State { file, result } => match result {
                Ok(state) => {
                    // The answer for a chat that was left meanwhile is dropped.
                    if self.chat_file.as_deref() == Some(file.as_str()) {
                        self.interactive = Some(state);
                    }
                }
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::StateWritten(Ok(state)) => self.interactive = Some(state),
            Effect::StateWritten(Err(error)) => self.notify(error.to_string(), true),
            // Consuming flips no more than the flags; the server's word is
            // taken for those until the state is read back.
            Effect::Consumed(result) => match result {
                Ok(()) => {
                    if let Some(state) = &mut self.interactive {
                        for event in &mut state.widget_events {
                            event.consumed = true;
                        }
                    }
                    self.refresh_state();
                }
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::Connections(Ok(connections)) => self.connections = Some(connections),
            Effect::Switched(Ok(connections)) => {
                self.connections = Some(connections);
                self.post(JobKind::Settings);
                self.post(JobKind::Presets);
            }
            Effect::Connections(Err(error)) | Effect::Switched(Err(error)) => {
                self.notify(error.to_string(), true)
            }
            Effect::Started(Ok(started)) => self.follow(started),
            Effect::Started(Err(error)) => {
                self.withdraw_optimistic();
                self.notify(error.to_string(), true);
            }
            Effect::Abort(result) => match result {
                Ok(true) => {}
                Ok(false) => self.notify("没有正在进行的生成", false),
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::Stream(StreamFrame::Started) => {}
            Effect::Stream(StreamFrame::Delta { text, reasoning }) => {
                if let Some(live) = &mut self.live {
                    live.retry = None;
                    live.text.push_str(&text);
                    live.reasoning.push_str(&reasoning);
                }
            }
            Effect::Stream(StreamFrame::RetryScheduled {
                attempt,
                max_retries,
                delay_ms,
                reason,
                ..
            }) => {
                if let Some(live) = &mut self.live {
                    live.retry = Some(RetryNotice {
                        attempt,
                        max_retries,
                        delay_ms,
                        reason,
                    });
                }
            }
            Effect::Stream(StreamFrame::Done {
                text,
                message_index,
            }) => {
                let Some(live) = self.live.take() else {
                    return;
                };
                self.optimistic = None;
                match message_index {
                    // Impersonate persists nothing: the draft goes to the composer.
                    None => self.composer = text,
                    Some(index) => {
                        let reasoning = (!live.reasoning.is_empty()).then_some(live.reasoning);
                        if let Some(history) = &mut self.chat
                            && index >= history.offset
                        {
                            land(history, index - history.offset, text, reasoning);
                        }
                    }
                }
                // The stored message carries model, tokens, swipes and tool
                // runs; tools may also have patched the interactive state.
                self.refresh_chat();
                self.refresh_state();
            }
            Effect::Stream(StreamFrame::ToolCallRequest {
                call_id,
                name,
                arguments,
                ..
            }) => {
                if let Some(live) = &mut self.live {
                    live.runs.push(ToolRun {
                        call_id,
                        name,
                        arguments,
                        ..ToolRun::default()
                    });
                }
            }
            Effect::Stream(StreamFrame::ToolResult {
                call_id,
                name,
                ok,
                content,
                data,
                card_kind,
            }) => {
                let Some(live) = &mut self.live else {
                    return;
                };
                match live.runs.iter_mut().find(|run| run.call_id == call_id) {
                    Some(run) => {
                        run.ok = Some(ok);
                        run.content = content;
                        run.data = data;
                        run.card_kind = card_kind;
                    }
                    // The result of a call whose request this client never saw.
                    None => live.runs.push(ToolRun {
                        call_id,
                        name,
                        ok: Some(ok),
                        content,
                        data,
                        card_kind,
                        arguments: String::new(),
                    }),
                }
            }
            Effect::Stream(StreamFrame::Error { .. }) => {
                // Sent by the stream thread when the socket itself failed.
                self.live = None;
                self.withdraw_optimistic();
            }
            Effect::Slash(Ok(response)) => self.slash_done(response),
            Effect::Slash(Err(error)) => self.notify(error.to_string(), true),
            Effect::Settings(Ok(settings)) | Effect::Patched(Ok(settings)) => {
                self.settings = Some(settings);
            }
            Effect::Settings(Err(error)) | Effect::Patched(Err(error)) => {
                self.notify(error.to_string(), true)
            }
            Effect::Presets(Ok(presets)) => self.presets = presets,
            Effect::Presets(Err(error)) => self.notify(error.to_string(), true),
            Effect::Remote(changed) => self.apply_remote_change(changed),
        }
    }

    /// Refreshes the affected slice when another device edits data, skipping
    /// our own echo. Zero polling: only arrives on real `resource_changed`.
    fn apply_remote_change(&mut self, changed: ResourceChanged) {
        if let Some(revision) = changed.revision {
            self.last_revision = self.last_revision.max(revision);
        }
        if changed.origin_client_id.as_deref() == Some(crate::api::client_id()) {
            return;
        }
        if changed.resource == "resync" || changed.action == "resync" {
            self.resync();
            return;
        }
        match changed.resource.as_str() {
            "settings" => self.post(JobKind::Settings),
            "connections" => self.post(JobKind::Connections),
            "preset" | "presets" => self.post(JobKind::Presets),
            "character" => {
                self.post(JobKind::Characters);
                if let Some(character) = self.character().map(|c| c.name.clone()) {
                    self.post(JobKind::Chats(character));
                }
            }
            "chat" => {
                let current_character = self.character().map(|c| c.name.clone());
                let current_file = self.chat_file.clone();
                let target_character = changed.target.as_deref().and_then(|target| {
                    chat_target_character(target, current_character.as_deref())
                });
                if let Some(character) = target_character {
                    self.post(JobKind::Chats(character.to_string()));
                }
                let touches_open = chat_target_touches_open(
                    changed.target.as_deref(),
                    current_character.as_deref(),
                    current_file.as_deref(),
                );
                if changed.action == "generation_started" {
                    // Another device started a reply in the open chat: follow
                    // its stream read-only so this desktop watches it live.
                    if touches_open
                        && let Some(generation_id) = changed
                            .generation_id
                            .as_deref()
                            .filter(|id| !id.is_empty())
                    {
                        self.follow_remote(generation_id);
                    }
                    return;
                }
                if touches_open {
                    self.refresh_chat();
                    self.refresh_state();
                }
            }
            "backup" => {
                if self.modal == Modal::Backups {
                    self.refresh_backups();
                }
            }
            "interactive" | "state" | "cards" => self.refresh_state(),
            "worldinfo" | "group" | "groups" | "variables" | "quick_replies" | "extensions" => {
                self.refresh_active();
                if self.prompt_panel {
                    self.refresh_prompt();
                }
            }
            // personas / regex and future resources are not modelled by this
            // client; refresh the visible slices safely.
            _ => self.refresh_active(),
        }
    }

    /// Refreshes the character and chat lists plus the open chat.
    fn refresh_active(&mut self) {
        self.post(JobKind::Characters);
        if let Some(character) = self.character().map(|c| c.name.clone()) {
            self.post(JobKind::Chats(character));
        }
        self.refresh_chat();
        self.refresh_state();
    }

    /// Re-reads every slice after a reconnect or an explicit resync.
    fn resync(&mut self) {
        self.post(JobKind::Presets);
        self.post(JobKind::Settings);
        self.post(JobKind::Connections);
        self.refresh_active();
    }

    /// `POST /api/v1/slash/execute`'s outcome: the chat when it changed, the
    /// generation `/trigger` and friends started, and what went wrong.
    fn slash_done(&mut self, response: Value) {
        let result = &response["result"];
        if let Some(chat) = response.get("chat")
            && let Ok(chat) = serde_json::from_value::<Chat>(chat.clone())
            && self.chat_file.as_deref() == Some(chat.file_name.as_str())
        {
            self.chat = Some(chat);
        }
        if result["is_error"].as_bool() == Some(true) {
            let message = result["error_message"].as_str().unwrap_or_default();
            self.notify(format!("命令失败：{message}"), true);
            return;
        }
        for warning in result["warnings"].as_array().into_iter().flatten() {
            if let Some(warning) = warning.as_str() {
                self.notify(warning.to_string(), true);
            }
        }
        // `Effect` is externally tagged: `{"Generation": {"id": ..}}`.
        if let Some(id) = started_generation(result) {
            // A slash command gives the id only; there is no token estimate.
            self.follow(Started {
                generation_id: id.to_string(),
                estimated_prompt_tokens: 0,
            });
        }
    }
}
