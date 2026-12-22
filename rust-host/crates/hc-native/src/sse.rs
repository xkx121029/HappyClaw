//! Server-Sent Events framing.
//!
//! Only the subset model APIs use is implemented: `event:` names, one or more
//! `data:` lines per event, `:` comments, and blank-line dispatch. Bytes may be
//! split anywhere — including inside a multi-byte UTF-8 character — because lines
//! are decoded only after a `\n` has been buffered.

/// One dispatched SSE event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

#[derive(Default)]
pub struct SseParser {
    buffer: Vec<u8>,
    event: Option<String>,
    data: Vec<String>,
}

impl SseParser {
    pub fn new() -> Self {
        SseParser::default()
    }

    /// Feed a chunk, returning every event completed by it (usually zero or one).
    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.buffer.extend_from_slice(chunk);
        let mut out = Vec::new();
        while let Some(position) = self.buffer.iter().position(|byte| *byte == b'\n') {
            let mut line: Vec<u8> = self.buffer.drain(..=position).collect();
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            let line = match std::str::from_utf8(&line) {
                Ok(line) => line,
                // A line that is not UTF-8 cannot be a JSON payload; skip it
                // instead of poisoning the whole stream.
                Err(_) => continue,
            };
            if line.is_empty() {
                if let Some(event) = self.dispatch() {
                    out.push(event);
                }
                continue;
            }
            if line.starts_with(':') {
                continue;
            }
            let (field, value) = match line.split_once(':') {
                Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
                None => (line, ""),
            };
            match field {
                "event" => self.event = Some(value.to_string()),
                "data" => self.data.push(value.to_string()),
                _ => {}
            }
        }
        out
    }

    fn dispatch(&mut self) -> Option<SseEvent> {
        if self.data.is_empty() {
            self.event = None;
            return None;
        }
        let event = self.event.take();
        let data = self.data.join("\n");
        self.data.clear();
        Some(SseEvent { event, data })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatches_on_a_blank_line() {
        let mut parser = SseParser::new();
        let events = parser.push(b"event: message\ndata: {\"a\":1}\n\n");
        assert_eq!(
            events,
            vec![SseEvent {
                event: Some("message".into()),
                data: "{\"a\":1}".into(),
            }]
        );
    }

    #[test]
    fn buffers_partial_lines_and_utf8() {
        let mut parser = SseParser::new();
        // "你" is split across two pushes, then the blank line lands separately.
        let payload = "data: 你好\n\n".as_bytes();
        let split = payload.len() - 4;
        assert!(parser.push(&payload[..split]).is_empty());
        let events = parser.push(&payload[split..]);
        assert_eq!(
            events,
            vec![SseEvent {
                event: None,
                data: "你好".into(),
            }]
        );
    }

    #[test]
    fn joins_multiple_data_lines_and_handles_crlf() {
        let mut parser = SseParser::new();
        let events = parser.push(b"data: line1\r\ndata: line2\r\n\r\n");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "line1\nline2");
        assert_eq!(events[0].event, None);
    }

    #[test]
    fn ignores_comments_and_unknown_fields() {
        let mut parser = SseParser::new();
        let events = parser.push(b": keep-alive\nid: 7\nretry: 100\ndata: x\n\n");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "x");
    }

    #[test]
    fn blank_event_without_data_is_not_dispatched() {
        let mut parser = SseParser::new();
        assert!(parser.push(b"\n\n").is_empty());
    }
}
