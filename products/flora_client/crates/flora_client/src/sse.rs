//! Server-Sent Events framing — a port of `parseSseChunk` from
//! `packages/flora_client_core/src/signals/stream.ts`.
//!
//! Behaviour is kept identical to the TS source, including its quirks:
//!
//! - blocks are separated by a blank line written as exactly `\n\n` (a CRLF stream is *not*
//!   split, because the TS client splits on `\n\n` too — parity, not the stricter SSE spec);
//! - a block is skipped when it is blank or when its first non-space character is `:` (a
//!   comment), even if it also carries `data:`;
//! - `event:` and `data:` field values are trimmed; several `data:` lines are joined with `\n`;
//!   the last `event:` in a block wins;
//! - a block with no `data:` line produces no event; a missing `event:` defaults to `message`;
//! - an incomplete trailing block stays buffered until the next push.

/// One decoded SSE event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    /// Event name from the `event:` field, or `"message"` when absent.
    pub event: String,
    /// Event payload: the trimmed `data:` lines joined with `\n`.
    pub data: String,
}

/// Incremental SSE frame parser.
///
/// Feed it decoded body text with [`SseParser::push`]; it returns the events that completed in
/// that chunk and keeps the trailing partial block for the next call.
#[derive(Debug, Clone, Default)]
pub struct SseParser {
    buffer: String,
}

impl SseParser {
    /// A parser with an empty buffer.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            buffer: String::new(),
        }
    }

    /// Number of buffered bytes that do not yet form a complete block.
    #[must_use]
    pub fn buffered_len(&self) -> usize {
        self.buffer.len()
    }

    /// Append `chunk` and return every event that completed, in stream order.
    pub fn push(&mut self, chunk: &str) -> Vec<SseEvent> {
        self.buffer.push_str(chunk);
        let mut events = Vec::new();
        let mut consumed = 0;
        while let Some(offset) = self.buffer[consumed..].find("\n\n") {
            let block = &self.buffer[consumed..consumed + offset];
            parse_block(block, &mut events);
            consumed += offset + 2;
        }
        if consumed > 0 {
            self.buffer.drain(..consumed);
        }
        events
    }
}

fn parse_block(block: &str, events: &mut Vec<SseEvent>) {
    if block.trim().is_empty() || block.trim_start().starts_with(':') {
        return;
    }
    let mut event = "message";
    let mut data_lines: Vec<&str> = Vec::new();
    for line in block.split('\n') {
        if let Some(rest) = line.strip_prefix("event:") {
            event = rest.trim();
        } else if let Some(rest) = line.strip_prefix("data:") {
            data_lines.push(rest.trim());
        }
    }
    if !data_lines.is_empty() {
        events.push(SseEvent {
            event: event.to_owned(),
            data: data_lines.join("\n"),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(name: &str, data: &str) -> SseEvent {
        SseEvent {
            event: name.to_owned(),
            data: data.to_owned(),
        }
    }

    #[test]
    fn parses_a_complete_block() {
        let mut parser = SseParser::new();
        let events = parser.push("event: message\ndata: {\"a\":1}\n\n");
        assert_eq!(events, vec![event("message", "{\"a\":1}")]);
        assert_eq!(parser.buffered_len(), 0);
    }

    #[test]
    fn defaults_the_event_name_to_message() {
        let mut parser = SseParser::new();
        let events = parser.push("data: hello\n\n");
        assert_eq!(events, vec![event("message", "hello")]);
    }

    #[test]
    fn keeps_event_order_within_one_chunk() {
        let mut parser = SseParser::new();
        let events = parser.push("event: connected\ndata: 1\n\nevent: read\ndata: 2\n\n");
        assert_eq!(events, vec![event("connected", "1"), event("read", "2")]);
    }

    #[test]
    fn buffers_a_block_split_across_chunks() {
        let mut parser = SseParser::new();
        assert!(parser.push("event: message\nda").is_empty());
        assert_eq!(parser.buffered_len(), 17);
        let events = parser.push("ta: split\n\n");
        assert_eq!(events, vec![event("message", "split")]);
        assert_eq!(parser.buffered_len(), 0);
    }

    #[test]
    fn joins_multiple_data_lines_with_newlines() {
        let mut parser = SseParser::new();
        let events = parser.push("data: line one\ndata: line two\n\n");
        assert_eq!(events, vec![event("message", "line one\nline two")]);
    }

    #[test]
    fn last_event_field_in_a_block_wins() {
        let mut parser = SseParser::new();
        let events = parser.push("event: first\nevent: second\ndata: x\n\n");
        assert_eq!(events, vec![event("second", "x")]);
    }

    #[test]
    fn skips_blank_blocks_and_comments() {
        let mut parser = SseParser::new();
        let events = parser.push("\n\n: keep-alive\n\ndata: real\n\n");
        assert_eq!(events, vec![event("message", "real")]);
    }

    #[test]
    fn a_block_without_data_produces_no_event() {
        let mut parser = SseParser::new();
        assert!(parser.push("event: message\n\n").is_empty());
    }

    #[test]
    fn trims_field_values() {
        let mut parser = SseParser::new();
        let events = parser.push("event:  message \ndata:   spaced   \n\n");
        assert_eq!(events, vec![event("message", "spaced")]);
    }

    #[test]
    fn trailing_carriage_return_is_trimmed_like_the_ts_client() {
        let mut parser = SseParser::new();
        let events = parser.push("event: message\ndata: x\r\n\n");
        assert_eq!(events, vec![event("message", "x")]);
    }
}
