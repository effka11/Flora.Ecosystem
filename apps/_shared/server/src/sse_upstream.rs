//! Upstream SSE transport for the shell edge (`next_architecture.md` §9.2).
//!
//! The shell subscribes once per session to `flora-api`'s
//! `GET /api/auth/signals/stream` and republishes the frames into the
//! [`crate::sse::SseHub`]. This module owns the parts that are specific to the
//! upstream side:
//!
//! - the request (session access token, `Accept: text/event-stream`, no
//!   buffering) and the closed error set the supervisor retries on;
//! - incremental UTF-8 decoding, because one chunk can end inside a multi-byte
//!   character and the JSON carries user text;
//! - incremental SSE framing: `event`, multi-line `data`, comments
//!   (`: ping` keep-alive) and unknown fields. `id`/`retry` are parsed but
//!   ignored: the shell allocates its own cursors, so an upstream id is not a
//!   cursor the browser could use.
//!
//! Frames arrive through a bounded channel owned by a reading task. Dropping the
//! receiver stops the task on its next send, which is how a cancelled
//! subscription releases the upstream connection.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use axum::http::{HeaderValue, header};
use thiserror::Error;
use tokio::sync::mpsc;
use tokio_stream::StreamExt;

/// `flora-api` route that carries the per-user realtime signals.
pub const SIGNALS_STREAM_PATH: &str = "/api/auth/signals/stream";

/// Connect timeout for the upstream stream; there is no read timeout.
pub const SSE_UPSTREAM_CONNECT_TIMEOUT_SECONDS: u64 = 5;

/// Frames buffered between the reader task and the supervisor.
pub const SSE_UPSTREAM_QUEUE: usize = 16;

/// Largest incomplete frame the parser buffers before failing closed.
pub const SSE_UPSTREAM_MAX_FRAME_BYTES: usize = 64 * 1024;

/// Boxed future returned by [`SseUpstream::open`].
pub type SseUpstreamFuture<'a> =
    Pin<Box<dyn Future<Output = Result<SseUpstreamConnection, SseUpstreamError>> + Send + 'a>>;

/// One decoded upstream frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpstreamFrame {
    /// Event name; `message` when the frame carried no `event` field.
    pub event: String,
    /// `data` lines joined with `\n`.
    pub data: String,
}

/// Upstream failure. Every variant is retryable at the supervisor except
/// [`Self::InvalidBase`], which is a deployment error.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SseUpstreamError {
    /// The configured base is not an absolute `http(s)` origin.
    #[error("sse upstream base is invalid")]
    InvalidBase,
    /// The upstream answered with a non-success status.
    #[error("sse upstream answered {0}")]
    Status(u16),
    /// The upstream answered but not with an event stream.
    #[error("sse upstream did not return an event stream")]
    NotStream,
    /// Connect or transport failure.
    #[error("sse upstream is unavailable")]
    Unavailable,
    /// The stream carried bytes the parser cannot frame.
    #[error("sse upstream frame is malformed")]
    Malformed,
}

/// Opened upstream stream; `None` from the receiver means the body ended.
pub struct SseUpstreamConnection {
    /// Decoded frames; a parse or transport failure ends the channel with one
    /// error item.
    pub frames: mpsc::Receiver<Result<UpstreamFrame, SseUpstreamError>>,
}

/// Opens one authenticated upstream signals stream.
pub trait SseUpstream: Send + Sync {
    /// Opens the stream with the shell-held access token.
    fn open<'a>(&'a self, access_token: &'a str) -> SseUpstreamFuture<'a>;
}

/// `reqwest`-backed upstream transport for one `flora-api` base.
#[derive(Clone)]
pub struct ReqwestSseUpstream {
    client: reqwest::Client,
    base: String,
}

impl std::fmt::Debug for ReqwestSseUpstream {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ReqwestSseUpstream")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl ReqwestSseUpstream {
    /// Builds the transport for one `flora-api` base.
    ///
    /// # Errors
    ///
    /// Returns [`SseUpstreamError::InvalidBase`] for a non-absolute base, a base
    /// with a path/query, or a client that cannot be created.
    pub fn new(base: &str) -> Result<Self, SseUpstreamError> {
        let base =
            crate::messaging_proxy::normalize_base(base).ok_or(SseUpstreamError::InvalidBase)?;
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(SSE_UPSTREAM_CONNECT_TIMEOUT_SECONDS))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| SseUpstreamError::InvalidBase)?;
        Ok(Self { client, base })
    }
}

impl SseUpstream for ReqwestSseUpstream {
    fn open<'a>(&'a self, access_token: &'a str) -> SseUpstreamFuture<'a> {
        Box::pin(async move {
            let authorization = HeaderValue::from_str(&format!("Bearer {access_token}"))
                .map_err(|_| SseUpstreamError::Unavailable)?;
            let response = self
                .client
                .get(format!("{}{SIGNALS_STREAM_PATH}", self.base))
                .header(header::AUTHORIZATION, authorization)
                .header(header::ACCEPT, "text/event-stream")
                .header(header::CACHE_CONTROL, "no-cache")
                .send()
                .await
                .map_err(|_| SseUpstreamError::Unavailable)?;
            let status = response.status();
            if !status.is_success() {
                return Err(SseUpstreamError::Status(status.as_u16()));
            }
            let is_stream = response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| {
                    value
                        .split(';')
                        .next()
                        .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("text/event-stream"))
                });
            if !is_stream {
                return Err(SseUpstreamError::NotStream);
            }

            let (sender, frames) = mpsc::channel(SSE_UPSTREAM_QUEUE);
            tokio::spawn(read_frames(response, sender));
            Ok(SseUpstreamConnection { frames })
        })
    }
}

/// Reads the body until it ends or the receiver is dropped.
async fn read_frames(
    response: reqwest::Response,
    sender: mpsc::Sender<Result<UpstreamFrame, SseUpstreamError>>,
) {
    let mut body = response.bytes_stream();
    let mut decoder = Utf8Decoder::default();
    let mut parser = UpstreamParser::default();
    while let Some(chunk) = body.next().await {
        let chunk = match chunk {
            Ok(chunk) => chunk,
            Err(_) => {
                let _ = sender.send(Err(SseUpstreamError::Unavailable)).await;
                return;
            }
        };
        let text = match decoder.push(&chunk) {
            Ok(text) => text,
            Err(error) => {
                let _ = sender.send(Err(error)).await;
                return;
            }
        };
        let frames = match parser.push(&text) {
            Ok(frames) => frames,
            Err(error) => {
                let _ = sender.send(Err(error)).await;
                return;
            }
        };
        for frame in frames {
            if sender.send(Ok(frame)).await.is_err() {
                return;
            }
        }
    }
}

/// Incremental UTF-8 decoder: keeps an incomplete trailing character.
#[derive(Debug, Default)]
pub struct Utf8Decoder {
    pending: Vec<u8>,
}

impl Utf8Decoder {
    /// Decodes every complete character in `chunk` and buffers an incomplete
    /// tail for the next call.
    ///
    /// # Errors
    ///
    /// Returns [`SseUpstreamError::Malformed`] for bytes that are not UTF-8.
    pub fn push(&mut self, chunk: &[u8]) -> Result<String, SseUpstreamError> {
        self.pending.extend_from_slice(chunk);
        match std::str::from_utf8(&self.pending) {
            Ok(text) => {
                let text = text.to_string();
                self.pending.clear();
                Ok(text)
            }
            Err(error) => {
                if error.error_len().is_some() {
                    return Err(SseUpstreamError::Malformed);
                }
                let valid = error.valid_up_to();
                let text = std::str::from_utf8(&self.pending[..valid])
                    .map_err(|_| SseUpstreamError::Malformed)?
                    .to_string();
                self.pending.drain(..valid);
                Ok(text)
            }
        }
    }
}

/// Incremental SSE parser for the upstream stream.
#[derive(Debug, Default)]
pub struct UpstreamParser {
    buffer: String,
    event: Option<String>,
    data: Vec<String>,
}

impl UpstreamParser {
    /// Appends `chunk` and returns every frame that completed.
    ///
    /// # Errors
    ///
    /// Returns [`SseUpstreamError::Malformed`] when one incomplete frame grows
    /// past [`SSE_UPSTREAM_MAX_FRAME_BYTES`].
    pub fn push(&mut self, chunk: &str) -> Result<Vec<UpstreamFrame>, SseUpstreamError> {
        self.buffer.push_str(chunk);
        let mut frames = Vec::new();
        while let Some(newline) = self.buffer.find('\n') {
            let mut line = self.buffer[..newline].to_string();
            self.buffer.drain(..=newline);
            if line.ends_with('\r') {
                line.pop();
            }
            if line.is_empty() {
                if let Some(frame) = self.flush() {
                    frames.push(frame);
                }
                continue;
            }
            if line.starts_with(':') {
                continue;
            }
            let (name, rest) = line.split_once(':').unwrap_or((line.as_str(), ""));
            let value = rest.strip_prefix(' ').unwrap_or(rest);
            match name {
                "event" => self.event = Some(value.to_string()),
                "data" => self.data.push(value.to_string()),
                // `id`/`retry` belong to the upstream transport; the shell owns
                // browser cursors, so they are not forwarded.
                _ => {}
            }
        }
        if self.buffer.len() > SSE_UPSTREAM_MAX_FRAME_BYTES {
            return Err(SseUpstreamError::Malformed);
        }
        Ok(frames)
    }

    fn flush(&mut self) -> Option<UpstreamFrame> {
        let data = std::mem::take(&mut self.data);
        let event = self.event.take();
        if data.is_empty() {
            return None;
        }
        Some(UpstreamFrame {
            event: event.unwrap_or_else(|| "message".to_string()),
            data: data.join("\n"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(event: &str, data: &str) -> UpstreamFrame {
        UpstreamFrame {
            event: event.to_string(),
            data: data.to_string(),
        }
    }

    #[test]
    fn parses_upstream_frames_and_keep_alives() {
        let mut parser = UpstreamParser::default();
        let frames = parser
            .push(": ping\n\nevent: connected\ndata: {\"connectionId\":\"c1\"}\n\nevent: message\ndata: {\"conversationUuid\":\"u\"}\n\n")
            .expect("frames");
        assert_eq!(
            frames,
            vec![
                frame("connected", "{\"connectionId\":\"c1\"}"),
                frame("message", "{\"conversationUuid\":\"u\"}"),
            ]
        );
    }

    #[test]
    fn joins_data_lines_and_defaults_the_event_name() {
        let mut parser = UpstreamParser::default();
        let frames = parser.push("data: one\ndata: two\n\n").expect("frames");
        assert_eq!(frames, vec![frame("message", "one\ntwo")]);
    }

    #[test]
    fn buffers_a_frame_split_across_chunks_and_handles_crlf() {
        let mut parser = UpstreamParser::default();
        assert!(
            parser
                .push("event: message\ndata: par")
                .expect("part")
                .is_empty()
        );
        let frames = parser.push("t\r\n\r\n").expect("rest");
        assert_eq!(frames, vec![frame("message", "part")]);
    }

    #[test]
    fn unknown_fields_are_ignored_and_empty_frames_produce_nothing() {
        let mut parser = UpstreamParser::default();
        let frames = parser
            .push("id: 7\nretry: 500\n\nevent: message\n\n:only-comment\n\ndata: real\n\n")
            .expect("frames");
        assert_eq!(frames, vec![frame("message", "real")]);
    }

    #[test]
    fn oversize_frames_fail_closed() {
        let mut parser = UpstreamParser::default();
        let chunk = "x".repeat(SSE_UPSTREAM_MAX_FRAME_BYTES + 1);
        assert_eq!(parser.push(&chunk), Err(SseUpstreamError::Malformed));
    }

    #[test]
    fn a_multi_byte_character_split_across_chunks_survives() {
        let mut decoder = Utf8Decoder::default();
        let bytes = "привет".as_bytes();
        let (head, tail) = bytes.split_at(3);
        // "п" is two bytes; the third byte starts the next character.
        assert_eq!(decoder.push(head).expect("head"), "п");
        assert_eq!(decoder.push(tail).expect("tail"), "ривет");
    }

    #[test]
    fn invalid_utf8_fails_closed() {
        let mut decoder = Utf8Decoder::default();
        assert_eq!(
            decoder.push(&[0xff, 0xfe]),
            Err(SseUpstreamError::Malformed)
        );
    }
}
