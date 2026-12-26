//! Server-sent events, line by line: `GET /api/v1/stream/{id}` frames.
//!
//! The reader owns the socket; this only turns the lines it yields into
//! complete messages, so it can be checked without a server.

/// One complete SSE message. Only `data` carries frames on this server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseMessage {
    pub event: Option<String>,
    pub data: String,
}

#[derive(Debug, Default)]
pub struct SseParser {
    event: Option<String>,
    data: Vec<String>,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds one line without its line ending; `Some` once a message is complete.
    pub fn push_line(&mut self, line: &str) -> Option<SseMessage> {
        let line = line.strip_prefix('\u{feff}').unwrap_or(line);
        if line.is_empty() {
            return self.dispatch();
        }
        if line.starts_with(':') {
            return None;
        }
        let (field, value) = match line.split_once(':') {
            Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
            None => (line, ""),
        };
        match field {
            "event" => self.event = Some(value.to_string()),
            "data" => self.data.push(value.to_string()),
            // `id` and `retry` are not used; an unknown field is ignored.
            _ => {}
        }
        None
    }

    /// Flushes a stream that ended without a final blank line.
    pub fn finish(&mut self) -> Option<SseMessage> {
        self.dispatch()
    }

    fn dispatch(&mut self) -> Option<SseMessage> {
        if self.event.is_none() && self.data.is_empty() {
            return None;
        }
        let message = SseMessage {
            event: self.event.take(),
            data: std::mem::take(&mut self.data).join("\n"),
        };
        Some(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(lines: &[&str]) -> Vec<SseMessage> {
        let mut parser = SseParser::new();
        let mut out = Vec::new();
        for line in lines {
            out.extend(parser.push_line(line));
        }
        out.extend(parser.finish());
        out
    }

    #[test]
    fn frames_split_on_blank_lines_and_keep_their_json() {
        let frames = parse(&[
            "data: {\"type\":\"started\",\"generation_id\":\"a\"}",
            "",
            ": keepalive",
            "data: {\"type\":\"delta\",\"text\":\"你\"}",
            "",
        ]);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].event, None);
        assert!(frames[0].data.contains("\"started\""));
        assert!(frames[1].data.contains("你"));
    }

    #[test]
    fn data_lines_join_and_a_torn_tail_is_flushed_by_finish() {
        let frames = parse(&["event: note", "data: one", "data: two"]);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].event.as_deref(), Some("note"));
        assert_eq!(frames[0].data, "one\ntwo");
    }

    #[test]
    fn comment_only_traffic_yields_nothing() {
        assert!(parse(&[": ping", "", ""]).is_empty());
    }
}
