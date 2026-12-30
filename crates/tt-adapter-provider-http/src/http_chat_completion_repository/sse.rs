use tt_domain::errors::DomainError;
use tt_ports::repositories::chat_completion_repository::{
    ChatCompletionCancelReceiver, ChatCompletionStreamSender,
};

use super::HttpChatCompletionRepository;

/// Max time without any data from the upstream stream. A provider that keeps
/// the connection open but stops sending would otherwise pin the task and its
/// stream buffer forever (connect timeout does not apply to an established
/// connection).
const STREAM_IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Default)]
pub(super) struct SseEventAccumulator {
    data: Vec<u8>,
}

impl SseEventAccumulator {
    fn on_line<F: FnMut(&[u8]) -> Result<(), DomainError>>(
        &mut self,
        line: &[u8],
        sender: &ChatCompletionStreamSender,
        hook: &mut F,
    ) -> Result<(), DomainError> {
        if line.is_empty() {
            return self.dispatch(sender, hook);
        }

        if line.first().is_some_and(|byte| *byte == b':') {
            return Ok(());
        }

        let (field, value) = split_sse_field(line);
        if field == b"data" {
            if !self.data.is_empty() {
                self.data.push(b'\n');
            }
            self.data.extend_from_slice(value);
        }

        Ok(())
    }

    pub(super) fn finish<F: FnMut(&[u8]) -> Result<(), DomainError>>(
        &mut self,
        sender: &ChatCompletionStreamSender,
        hook: &mut F,
    ) -> Result<(), DomainError> {
        self.dispatch(sender, hook)
    }

    fn dispatch<F: FnMut(&[u8]) -> Result<(), DomainError>>(
        &mut self,
        sender: &ChatCompletionStreamSender,
        hook: &mut F,
    ) -> Result<(), DomainError> {
        if self.data.is_empty() {
            return Ok(());
        }

        let payload = std::mem::take(&mut self.data);
        hook(payload.as_slice())?;

        let payload = std::str::from_utf8(payload.as_slice()).map_err(|error| {
            DomainError::InternalError(format!("SSE payload is not valid UTF-8: {error}"))
        })?;

        if sender.send(payload.to_string()).is_err() {
            return Ok(());
        }

        Ok(())
    }
}

fn split_sse_field(line: &[u8]) -> (&[u8], &[u8]) {
    let Some(colon_index) = line.iter().position(|byte| *byte == b':') else {
        return (line, b"");
    };

    let field = &line[..colon_index];
    let mut value = &line[colon_index + 1..];
    let value_start = value
        .iter()
        .position(|byte| *byte != b' ' && *byte != b'\t')
        .unwrap_or(value.len());
    value = &value[value_start..];

    (field, value)
}

impl HttpChatCompletionRepository {
    pub(super) async fn stream_sse_response(
        provider_name: &str,
        response: reqwest::Response,
        sender: ChatCompletionStreamSender,
        cancel: ChatCompletionCancelReceiver,
    ) -> Result<(), DomainError> {
        Self::stream_sse_response_internal(provider_name, response, sender, cancel, |_| Ok(()))
            .await
    }

    pub(super) async fn stream_sse_response_internal<F>(
        provider_name: &str,
        mut response: reqwest::Response,
        sender: ChatCompletionStreamSender,
        mut cancel: ChatCompletionCancelReceiver,
        mut hook: F,
    ) -> Result<(), DomainError>
    where
        F: FnMut(&[u8]) -> Result<(), DomainError>,
    {
        let mut buffer = Vec::<u8>::new();
        let mut accumulator = SseEventAccumulator::default();
        let endpoint = response.url().clone();

        loop {
            if *cancel.borrow() {
                return Ok(());
            }

            let chunk = tokio::select! {
                _ = cancel.changed() => {
                    if *cancel.borrow() {
                        return Ok(());
                    }
                    continue;
                }
                chunk = response.chunk() => {
                    chunk.map_err(|error| {
                        let failure =
                            crate::http_error::reqwest_body_failure(&error, Some(&endpoint));
                        tracing::warn!(
                            provider = provider_name,
                            operation = "stream",
                            code = %failure.code,
                            category = %failure.category,
                            endpoint = failure.endpoint.as_deref().unwrap_or(""),
                            timeout = error.is_timeout(),
                            connect = error.is_connect(),
                            body = error.is_body(),
                            request = error.is_request(),
                            "upstream stream read failed",
                        );
                        DomainError::upstream_failure(failure)
                    })?
                }
                _ = tokio::time::sleep(STREAM_IDLE_TIMEOUT) => {
                    let failure = crate::http_error::idle_timeout_failure(&endpoint);
                    tracing::warn!(
                        provider = provider_name,
                        operation = "stream",
                        code = %failure.code,
                        category = %failure.category,
                        endpoint = failure.endpoint.as_deref().unwrap_or(""),
                        timeout = true,
                        "upstream stream idle timeout",
                    );
                    return Err(DomainError::upstream_failure(failure));
                }
            };

            let Some(chunk) = chunk else {
                break;
            };

            buffer.extend_from_slice(&chunk);
            Self::forward_sse_events(&mut buffer, &mut accumulator, &sender, &mut hook)?;
        }

        if !buffer.is_empty() {
            Self::forward_sse_events(&mut buffer, &mut accumulator, &sender, &mut hook)?;
            Self::forward_sse_line(buffer.as_slice(), &mut accumulator, &sender, &mut hook)?;
            buffer.clear();
        }

        accumulator.finish(&sender, &mut hook)?;
        Ok(())
    }

    pub(super) fn forward_sse_events<F: FnMut(&[u8]) -> Result<(), DomainError>>(
        buffer: &mut Vec<u8>,
        accumulator: &mut SseEventAccumulator,
        sender: &ChatCompletionStreamSender,
        hook: &mut F,
    ) -> Result<(), DomainError> {
        let mut line_start = 0_usize;
        let mut consumed = 0_usize;

        for (index, byte) in buffer.iter().enumerate() {
            if *byte != b'\n' {
                continue;
            }

            let mut line = &buffer[line_start..index];
            if line.last().is_some_and(|byte| *byte == b'\r') {
                line = &line[..line.len() - 1];
            }

            accumulator.on_line(line, sender, hook)?;
            consumed = index + 1;
            line_start = consumed;
        }

        if consumed > 0 {
            buffer.drain(..consumed);
        }

        Ok(())
    }

    pub(super) fn forward_sse_line<F: FnMut(&[u8]) -> Result<(), DomainError>>(
        line: &[u8],
        accumulator: &mut SseEventAccumulator,
        sender: &ChatCompletionStreamSender,
        hook: &mut F,
    ) -> Result<(), DomainError> {
        let mut line = line;
        if line.last().is_some_and(|byte| *byte == b'\r') {
            line = &line[..line.len() - 1];
        }

        accumulator.on_line(line, sender, hook)
    }
}
