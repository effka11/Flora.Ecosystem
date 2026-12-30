#![forbid(unsafe_code)]
//! Chat data plane for the messaging-origin route group (`P6-2f`).
//!
//! The chat page is SSR-only: the browser entry fetches real 1:1 data through
//! the shell bridge (`/api/messaging/*`, `origin_bridge.md` §2) and repaints the
//! SSR skeleton. This module owns the host-testable half — URL building, status
//! mapping, contract parsing and the row models the DOM adapter renders — so the
//! wire decisions never live in `web_chat` DOM code.
//!
//! # Boundaries
//!
//! The messaging-origin entry is an app crate and cannot import
//! `flora-messaging-contracts`; it consumes the generated client copy
//! (`flora_client_api_contracts::generated::messaging_chat`).
//!
//! Nothing here sends a message: composing needs the FSCP unlock, so the
//! composer stays locked in this slice. Reading is real: the conversation list,
//! the thread and the read marker all go through the bridge.
//!
//! # Fail closed
//!
//! A conversation id from the list is re-validated as a UUID before it becomes a
//! path segment, the shell origin is re-validated as an absolute origin, and a
//! response outside the closed contract is [`ChatError::BadResponse`] instead of
//! a partially rendered thread.

use flora_client_api_contracts::{
    ConversationListItemDto, ConversationsPageDto, MessageItemDto, MessagesPageDto,
    PostConversationMessageRequest, SendMessageResultDto,
};
use flora_client_web::fscp_profile::{FscpEnrollmentState, FscpRecoveryError, TransportError};

use crate::bridge;

/// Conversation list path on the shell origin.
pub const CONVERSATIONS_PATH: &str = "/api/messaging/conversations";
/// Page size of the conversation list.
pub const CONVERSATIONS_TAKE: u32 = 20;
/// Page size of one thread.
pub const THREAD_TAKE: u32 = 50;
/// Voice asset path on the shell origin.
pub const VOICE_ASSETS_PATH: &str = "/api/messaging/voice-assets";
/// Photo asset path on the shell origin.
pub const IMAGE_ASSETS_PATH: &str = "/api/messaging/image-assets";
/// Video asset path on the shell origin.
pub const VIDEO_ASSETS_PATH: &str = "/api/messaging/video-assets";
/// Longest page cursor accepted from the server.
pub const CURSOR_MAX_CHARS: usize = 256;
/// Longest messaging-origin query accepted for the `/messages?with=` deep link.
pub const DEEP_LINK_QUERY_MAX_CHARS: usize = 2_048;

/// Chat request failure. Every variant maps onto one visible outcome: lock,
/// error line or an empty section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ChatError {
    /// The rendered shell origin is not an absolute `http(s)` origin.
    #[error("chat shell origin is invalid")]
    InvalidOrigin,
    /// A conversation id is not a UUID and must not become a path segment.
    #[error("conversation id is not a uuid")]
    InvalidConversation,
    /// A page cursor is empty, too long or carries a control character.
    #[error("chat page cursor is malformed")]
    InvalidCursor,
    /// The bridge token or the session behind it is no longer accepted.
    #[error("chat access is not authorized")]
    Unauthorized,
    /// The session may not read this conversation.
    #[error("chat access is forbidden")]
    Forbidden,
    /// The conversation does not exist (or is not visible to this session).
    #[error("conversation not found")]
    NotFound,
    /// A media asset id is not a UUID and must not become a path segment.
    #[error("media asset id is not a uuid")]
    InvalidAsset,
    /// The upstream is unavailable; the bridge itself may still be alive.
    #[error("chat upstream is unavailable")]
    Unavailable,
    /// The response is outside the closed chat contract.
    #[error("chat response is outside the contract")]
    BadResponse,
    /// The shell event stream is not framed as `event`/`data`/`id` fields.
    #[error("chat event stream is malformed")]
    MalformedStream,
}

/// `GET /api/messaging/conversations?take=…` on the shell origin.
///
/// # Errors
///
/// [`ChatError::InvalidOrigin`] for a malformed shell origin.
pub fn conversations_url(shell_origin: &str) -> Result<String, ChatError> {
    conversations_url_with_cursor(shell_origin, None)
}

/// `GET /api/messaging/conversations?take=…&cursor=…` on the shell origin.
///
/// The cursor is opaque to this client and is percent-encoded as a query
/// value; only the server may produce one.
///
/// # Errors
///
/// [`ChatError::InvalidOrigin`] for a malformed shell origin and
/// [`ChatError::InvalidCursor`] for a cursor that must not be sent.
pub fn conversations_url_with_cursor(
    shell_origin: &str,
    cursor: Option<&str>,
) -> Result<String, ChatError> {
    let query = page_query(CONVERSATIONS_TAKE, cursor)?;
    Ok(format!(
        "{}{CONVERSATIONS_PATH}?{query}",
        base(shell_origin)?
    ))
}

/// `GET /api/messaging/conversations/{uuid}/messages?take=…` on the shell origin.
///
/// # Errors
///
/// [`ChatError::InvalidOrigin`] for a malformed shell origin and
/// [`ChatError::InvalidConversation`] for a non-UUID conversation id.
pub fn messages_url(shell_origin: &str, conversation_uuid: &str) -> Result<String, ChatError> {
    messages_url_with_cursor(shell_origin, conversation_uuid, None)
}

/// `GET /api/messaging/conversations/{uuid}/messages?take=…&cursor=…`.
///
/// # Errors
///
/// [`ChatError::InvalidOrigin`] for a malformed shell origin,
/// [`ChatError::InvalidConversation`] for a non-UUID conversation id and
/// [`ChatError::InvalidCursor`] for a cursor that must not be sent.
pub fn messages_url_with_cursor(
    shell_origin: &str,
    conversation_uuid: &str,
    cursor: Option<&str>,
) -> Result<String, ChatError> {
    messages_url_with_peer(shell_origin, conversation_uuid, None, cursor)
}

/// `GET /api/messaging/conversations/{uuid}/messages?take=…&cursor=…&otherUserUuid=…`.
///
/// A deep-linked 1:1 thread names its peer: a conversation with no messages yet
/// has no server-side peer row to resolve.
///
/// # Errors
///
/// [`ChatError::InvalidOrigin`] for a malformed shell origin,
/// [`ChatError::InvalidConversation`] for a non-UUID conversation or peer id and
/// [`ChatError::InvalidCursor`] for a cursor that must not be sent.
pub fn messages_url_with_peer(
    shell_origin: &str,
    conversation_uuid: &str,
    other_user_uuid: Option<&str>,
    cursor: Option<&str>,
) -> Result<String, ChatError> {
    let uuid = uuid_segment(conversation_uuid)?;
    let mut query = page_query(THREAD_TAKE, cursor)?;
    if let Some(other) = other_user_uuid {
        let other = uuid_segment(other)?;
        query.push_str("&otherUserUuid=");
        query.push_str(other);
    }
    Ok(format!(
        "{}{CONVERSATIONS_PATH}/{uuid}/messages?{query}",
        base(shell_origin)?
    ))
}

/// `POST /api/messaging/conversations/{uuid}/read` on the shell origin.
///
/// # Errors
///
/// [`ChatError::InvalidOrigin`] for a malformed shell origin and
/// [`ChatError::InvalidConversation`] for a non-UUID conversation id.
pub fn read_url(shell_origin: &str, conversation_uuid: &str) -> Result<String, ChatError> {
    read_url_with_peer(shell_origin, conversation_uuid, None)
}

/// `POST /api/messaging/conversations/{uuid}/read?otherUserUuid=…`.
///
/// # Errors
///
/// [`ChatError::InvalidOrigin`] for a malformed shell origin,
/// [`ChatError::InvalidConversation`] for a non-UUID conversation or peer id.
pub fn read_url_with_peer(
    shell_origin: &str,
    conversation_uuid: &str,
    other_user_uuid: Option<&str>,
) -> Result<String, ChatError> {
    let uuid = uuid_segment(conversation_uuid)?;
    let mut url = format!("{}{CONVERSATIONS_PATH}/{uuid}/read", base(shell_origin)?);
    if let Some(other) = other_user_uuid {
        let other = uuid_segment(other)?;
        url.push_str("?otherUserUuid=");
        url.push_str(other);
    }
    Ok(url)
}

/// `POST /api/messaging/conversations/{uuid}/messages` on the shell origin.
///
/// # Errors
///
/// [`ChatError::InvalidOrigin`] for a malformed shell origin and
/// [`ChatError::InvalidConversation`] for a non-UUID conversation id.
pub fn send_message_url(shell_origin: &str, conversation_uuid: &str) -> Result<String, ChatError> {
    let uuid = uuid_segment(conversation_uuid)?;
    Ok(format!(
        "{}{CONVERSATIONS_PATH}/{uuid}/messages",
        base(shell_origin)?
    ))
}

/// `POST /api/messaging/voice-assets` on the shell origin (multipart upload).
///
/// # Errors
///
/// [`ChatError::InvalidOrigin`] for a malformed shell origin.
pub fn voice_upload_url(shell_origin: &str) -> Result<String, ChatError> {
    Ok(format!("{}{VOICE_ASSETS_PATH}", base(shell_origin)?))
}

/// `GET /api/messaging/voice-assets/{uuid}` on the shell origin.
///
/// # Errors
///
/// [`ChatError::InvalidOrigin`] for a malformed shell origin and
/// [`ChatError::InvalidAsset`] for a non-UUID asset id.
pub fn voice_asset_url(shell_origin: &str, asset_uuid: &str) -> Result<String, ChatError> {
    let uuid = uuid_segment(asset_uuid).map_err(|_| ChatError::InvalidAsset)?;
    Ok(format!("{}{VOICE_ASSETS_PATH}/{uuid}", base(shell_origin)?))
}

/// `POST /api/messaging/image-assets` on the shell origin (multipart upload).
///
/// # Errors
///
/// [`ChatError::InvalidOrigin`] for a malformed shell origin.
pub fn image_upload_url(shell_origin: &str) -> Result<String, ChatError> {
    Ok(format!("{}{IMAGE_ASSETS_PATH}", base(shell_origin)?))
}

/// `GET /api/messaging/image-assets/{uuid}` on the shell origin.
///
/// # Errors
///
/// [`ChatError::InvalidOrigin`] for a malformed shell origin and
/// [`ChatError::InvalidAsset`] for a non-UUID asset id.
pub fn image_asset_url(shell_origin: &str, asset_uuid: &str) -> Result<String, ChatError> {
    let uuid = uuid_segment(asset_uuid).map_err(|_| ChatError::InvalidAsset)?;
    Ok(format!("{}{IMAGE_ASSETS_PATH}/{uuid}", base(shell_origin)?))
}

/// `POST /api/messaging/video-assets` on the shell origin (multipart upload).
///
/// # Errors
///
/// [`ChatError::InvalidOrigin`] for a malformed shell origin.
pub fn video_upload_url(shell_origin: &str) -> Result<String, ChatError> {
    Ok(format!("{}{VIDEO_ASSETS_PATH}", base(shell_origin)?))
}

/// `GET /api/messaging/video-assets/{uuid}` on the shell origin.
///
/// # Errors
///
/// [`ChatError::InvalidOrigin`] for a malformed shell origin and
/// [`ChatError::InvalidAsset`] for a non-UUID asset id.
pub fn video_asset_url(shell_origin: &str, asset_uuid: &str) -> Result<String, ChatError> {
    let uuid = uuid_segment(asset_uuid).map_err(|_| ChatError::InvalidAsset)?;
    Ok(format!("{}{VIDEO_ASSETS_PATH}/{uuid}", base(shell_origin)?))
}

/// Cursor of the next conversation page when the server says one exists.
///
/// A `hasMore` without a usable cursor is treated as the last page: there is
/// nothing this client could request next.
#[must_use]
pub fn conversations_next_cursor(page: &ConversationsPageDto) -> Option<&str> {
    next_cursor(page.has_more, page.next_cursor.as_deref())
}

/// Shell SSE edge path (`app/_shared/server/src/sse_edge.rs`).
pub const EVENTS_PATH: &str = "/api/events";

/// Largest incomplete SSE frame the client buffers before failing closed.
pub const SSE_MAX_FRAME_BYTES: usize = 128 * 1024;

/// First reconnect delay after a closed/failed event stream, milliseconds.
pub const REALTIME_RETRY_START_MS: u32 = 1_000;

/// Longest reconnect delay, milliseconds.
pub const REALTIME_RETRY_MAX_MS: u32 = 30_000;

/// `GET /api/events` on the shell origin.
///
/// # Errors
///
/// [`ChatError::InvalidOrigin`] for a malformed shell origin.
pub fn events_url(shell_origin: &str) -> Result<String, ChatError> {
    Ok(format!("{}{EVENTS_PATH}", base(shell_origin)?))
}

/// One decoded shell event frame.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct SseFrame {
    /// Event name; `message` when the frame carries none.
    pub event: String,
    /// `data` lines joined with `\n`.
    pub data: String,
    /// Shell cursor from the `id` field, when present.
    pub id: Option<u64>,
}

/// Incremental parser for the shell edge's SSE frames.
#[derive(Debug, Default)]
pub struct SseFrameParser {
    buffer: String,
    event: Option<String>,
    data: Vec<String>,
    id: Option<u64>,
}

impl SseFrameParser {
    /// Appends `chunk` and returns every frame that completed.
    ///
    /// # Errors
    ///
    /// [`ChatError::MalformedStream`] when a cursor is not a `u64` or one
    /// incomplete frame grows past [`SSE_MAX_FRAME_BYTES`].
    pub fn push(&mut self, chunk: &str) -> Result<Vec<SseFrame>, ChatError> {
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
                "id" => {
                    self.id = Some(
                        value
                            .parse::<u64>()
                            .map_err(|_| ChatError::MalformedStream)?,
                    );
                }
                _ => {}
            }
        }
        if self.buffer.len() > SSE_MAX_FRAME_BYTES {
            return Err(ChatError::MalformedStream);
        }
        Ok(frames)
    }

    fn flush(&mut self) -> Option<SseFrame> {
        let data = std::mem::take(&mut self.data);
        let event = self.event.take();
        let id = self.id.take();
        if data.is_empty() {
            return None;
        }
        Some(SseFrame {
            event: event.unwrap_or_else(|| "message".to_string()),
            data: data.join("\n"),
            id,
        })
    }
}

/// What one shell frame means for the chat surface.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum RealtimeSignal {
    /// A new message in one conversation.
    Message {
        /// Conversation the signal belongs to.
        conversation_uuid: String,
    },
    /// Replay history is gone; refetch the loaded state.
    Resync,
    /// A signal this surface does not use.
    Ignored,
}

/// Maps one frame onto the closed signal set the chat reacts to.
pub fn parse_realtime_frame(frame: &SseFrame) -> RealtimeSignal {
    if frame.event == "resync" {
        return RealtimeSignal::Resync;
    }
    if frame.event != "message" {
        return RealtimeSignal::Ignored;
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&frame.data) else {
        return RealtimeSignal::Ignored;
    };
    let Some(conversation_uuid) = value.get("conversationUuid").and_then(|v| v.as_str()) else {
        return RealtimeSignal::Ignored;
    };
    if !is_uuid(conversation_uuid) {
        return RealtimeSignal::Ignored;
    }
    RealtimeSignal::Message {
        conversation_uuid: conversation_uuid.to_string(),
    }
}

/// Reconnect delay after `attempt` consecutive failures, milliseconds.
///
/// `jitter` is the platform random value in `[0, 1)`; the result spans
/// `[0.5, 1.5]` of the capped exponential delay so reconnecting tabs spread out.
#[must_use]
pub fn realtime_retry_ms(attempt: u32, jitter: f64) -> i32 {
    let factor = 1_u32 << attempt.min(5);
    let base = REALTIME_RETRY_START_MS
        .saturating_mul(factor)
        .min(REALTIME_RETRY_MAX_MS) as f64;
    let jitter = if jitter.is_finite() {
        jitter.clamp(0.0, 1.0)
    } else {
        0.5
    };
    let delay = base * (0.5 + jitter);
    delay.min(f64::from(REALTIME_RETRY_MAX_MS)) as i32
}

/// Merges a fresh first thread page into already painted rows.
///
/// Rows already shown are kept in place unless the fresh page repeats them, so
/// older pages stay above a live refresh instead of collapsing back to page one.
#[must_use]
pub fn merge_thread_rows(fresh: Vec<MessageRow>, previous: &[MessageRow]) -> Vec<MessageRow> {
    let mut merged: Vec<MessageRow> = previous
        .iter()
        .filter(|row| {
            !fresh
                .iter()
                .any(|candidate| candidate.message_uuid == row.message_uuid)
        })
        .cloned()
        .collect();
    merged.extend(fresh);
    merged
}

/// Cursor of the next thread page when the server says one exists.
#[must_use]
pub fn messages_next_cursor(page: &MessagesPageDto) -> Option<&str> {
    next_cursor(page.has_more, page.next_cursor.as_deref())
}

/// Appends previously loaded conversation rows that a fresh first page did not
/// repeat, so a refresh keeps the pages the user already opened.
#[must_use]
pub fn merge_conversation_rows(
    fresh: Vec<ConversationRow>,
    previous: &[ConversationRow],
) -> Vec<ConversationRow> {
    let mut merged = fresh;
    for row in previous {
        if !merged
            .iter()
            .any(|candidate| candidate.conversation_uuid == row.conversation_uuid)
        {
            merged.push(row.clone());
        }
    }
    merged
}

fn next_cursor(has_more: bool, next_cursor: Option<&str>) -> Option<&str> {
    has_more
        .then_some(next_cursor)
        .flatten()
        .filter(|cursor| !cursor.is_empty())
}

fn page_query(take: u32, cursor: Option<&str>) -> Result<String, ChatError> {
    match cursor {
        None => Ok(format!("take={take}")),
        Some(cursor) => Ok(format!("take={take}&cursor={}", encode_cursor(cursor)?)),
    }
}

/// Percent-encodes a cursor as one RFC 3986 query value.
///
/// `take`/`cursor` are the only query parameters, so the cursor is kept opaque
/// and cannot add parameters or a fragment of its own.
fn encode_cursor(cursor: &str) -> Result<String, ChatError> {
    if cursor.is_empty() || cursor.len() > CURSOR_MAX_CHARS || cursor.chars().any(char::is_control)
    {
        return Err(ChatError::InvalidCursor);
    }
    let mut encoded = String::with_capacity(cursor.len());
    for byte in cursor.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                encoded.push(char::from(byte));
            }
            _ => {
                use std::fmt::Write;
                let _ = write!(encoded, "%{byte:02X}");
            }
        }
    }
    Ok(encoded)
}

/// Parses one conversation page.
///
/// # Errors
///
/// [`ChatError`] carries the status failure or [`ChatError::BadResponse`] when
/// the body is not the closed `ConversationsPageDto`.
pub fn parse_conversations(status: u16, body: &str) -> Result<ConversationsPageDto, ChatError> {
    if status != 200 {
        return Err(status_error(status));
    }
    // Messaging appends the additive `otherAccountBlocked` flag per row
    // (`ConversationListItemWithBlockDto`); the frozen contract DTO stays
    // closed, so drop exactly that key before strict validation.
    let mut value: serde_json::Value =
        serde_json::from_str(body).map_err(|_| ChatError::BadResponse)?;
    if let Some(items) = value
        .get_mut("items")
        .and_then(serde_json::Value::as_array_mut)
    {
        for item in items {
            if let Some(object) = item.as_object_mut() {
                object.remove("otherAccountBlocked");
            }
        }
    }
    serde_json::from_value(value).map_err(|_| ChatError::BadResponse)
}

/// Parses one thread page.
///
/// # Errors
///
/// [`ChatError`] carries the status failure or [`ChatError::BadResponse`] when
/// the body is not the closed `MessagesPageDto`.
pub fn parse_messages(status: u16, body: &str) -> Result<MessagesPageDto, ChatError> {
    if status != 200 {
        return Err(status_error(status));
    }
    serde_json::from_str(body).map_err(|_| ChatError::BadResponse)
}

/// One rendered conversation row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationRow {
    /// Conversation id used as the path segment of the next request.
    pub conversation_uuid: String,
    /// Peer user id, the target of a composed message.
    pub peer_uuid: String,
    /// Peer avatar uuid when the peer has one (SSR chat renders it as an `<img>`).
    pub avatar_uuid: Option<String>,
    /// Display name, falling back to the username when the name is blank.
    pub name: String,
    /// Peer username without the leading `@`, shown next to the display name.
    pub handle: String,
    /// Peer presence flag from the conversation list (`otherUserIsOnline`).
    pub online: bool,
    /// Last-message preview: plaintext when the wire carries it, the decrypted
    /// text when the viewer's keys are unlocked, the locked label for an FSCP
    /// envelope, empty when the conversation has neither.
    pub preview: String,
    /// Last-message time as sent by the server (`<time datetime>` value).
    pub at: String,
    /// Unread messages in this conversation.
    pub unread: u32,
}

/// One voice block of an opened message, ready to render and to fetch.
///
/// The asset bytes stay ciphertext until the user plays the message; only the
/// key material of the FSCP payload travels here, exactly as the TS client
/// stores it (`products/fscp/ts/src/envelope.ts`, `FscpVoiceBlock`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceMessage {
    /// Persisted asset id (`GET /api/messaging/voice-assets/{uuid}`).
    pub asset_uuid: String,
    /// Recorded duration, milliseconds.
    pub duration_ms: u64,
    /// Quantised bar levels (`0..=WAVEFORM_LEVEL_CLASSES`); empty when the
    /// sender sent no waveform.
    pub waveform: Vec<u8>,
    /// Container declared by the sender (`audio/webm`, `audio/mp4`, …).
    pub content_type: String,
    /// AES-256-GCM key, canonical unpadded base64url.
    pub key_base64_url: String,
    /// AES-GCM nonce, canonical unpadded base64url.
    pub nonce_base64_url: String,
}

/// One image block of an opened message, ready to render and to fetch.
///
/// Mirrors [`VoiceMessage`]: the asset bytes stay ciphertext until the user
/// opens the photo, and only the key material of the FSCP payload travels here
/// (`products/fscp/ts/src/envelope.ts`, `FscpImageBlock`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageMessage {
    /// Persisted asset id (`GET /api/messaging/image-assets/{uuid}`).
    pub asset_uuid: String,
    /// Container declared by the sender (`image/jpeg`, `image/png`, …).
    pub content_type: String,
    /// AES-256-GCM key, canonical unpadded base64url.
    pub key_base64_url: String,
    /// AES-GCM nonce, canonical unpadded base64url.
    pub nonce_base64_url: String,
}

/// One video block of an opened message, ready to render and to fetch.
///
/// Mirrors [`ImageMessage`]: the asset bytes stay ciphertext until the user
/// opens the clip, and only the key material of the FSCP payload travels here
/// (`products/fscp/ts/src/envelope.ts`, `FscpVideoBlock`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoMessage {
    /// Persisted asset id (`GET /api/messaging/video-assets/{uuid}`).
    pub asset_uuid: String,
    /// Container declared by the sender (`video/webm`, `video/mp4`, …).
    pub content_type: String,
    /// Probed duration, milliseconds (`0` when the sender could not read it).
    pub duration_ms: u64,
    /// Probed width, pixels (`0` when unknown).
    pub width: u32,
    /// Probed height, pixels (`0` when unknown).
    pub height: u32,
    /// AES-256-GCM key, canonical unpadded base64url.
    pub key_base64_url: String,
    /// AES-GCM nonce, canonical unpadded base64url.
    pub nonce_base64_url: String,
}

/// One opened FSCP message: the text blocks and, when present, the first voice
/// block, every image block and the first video block.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DecryptedMessage {
    /// Text blocks joined by `\n`; empty for a media-only message.
    pub text: String,
    /// First voice block of the message.
    pub voice: Option<VoiceMessage>,
    /// Image blocks in payload order (a TS client may send a collage).
    pub images: Vec<ImageMessage>,
    /// First video block of the message.
    pub video: Option<VideoMessage>,
    /// Whether the message carries a media block this slice renders as an
    /// attachment label (an unknown forward-compat block or an extra voice).
    pub has_media: bool,
}

/// Decrypts one `fscp1:` envelope into its renderable blocks, or `None` when
/// the viewer's keys cannot open it.
pub trait MessageDecryptor {
    /// Returns the opened text/media blocks of `wire`.
    fn decrypt(&self, wire: &str) -> Option<DecryptedMessage>;
}

/// One rendered thread row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRow {
    /// Message id (stable DOM key).
    pub message_uuid: String,
    /// Body text: plaintext, attachment label or the locked label; empty for a
    /// media-only message.
    pub text: String,
    /// Voice block of an opened message.
    pub voice: Option<VoiceMessage>,
    /// Image blocks of an opened message.
    pub images: Vec<ImageMessage>,
    /// Video block of an opened message.
    pub video: Option<VideoMessage>,
    /// Message time as sent by the server (`<time datetime>` value).
    pub at: String,
    /// Whether the viewer sent this message.
    pub from_me: bool,
}

/// Projects a contract page onto conversation rows.
#[must_use]
pub fn conversation_rows(
    page: &ConversationsPageDto,
    locked_preview: &str,
    attachment_label: &str,
    voice_preview: &str,
    photo_preview: &str,
    video_preview: &str,
    decryptor: Option<&dyn MessageDecryptor>,
) -> Vec<ConversationRow> {
    page.items
        .iter()
        .map(|item| ConversationRow {
            conversation_uuid: item.conversation_uuid.clone(),
            peer_uuid: item.other_user_uuid.clone(),
            avatar_uuid: item.other_avatar_uuid.clone(),
            name: display_name(item).to_string(),
            handle: item
                .other_username
                .trim()
                .trim_start_matches('@')
                .to_string(),
            online: item.other_user_is_online,
            preview: conversation_preview(
                item,
                locked_preview,
                attachment_label,
                voice_preview,
                photo_preview,
                video_preview,
                decryptor,
            ),
            at: item.last_message_at.clone(),
            unread: item.unread_count,
        })
        .collect()
}

/// Projects a contract page onto thread rows in chronological order.
///
/// The API returns newest-first; a thread is read top-down, so the page is
/// reversed here and the DOM adapter never has to know the wire order.
#[must_use]
pub fn message_rows(
    page: &MessagesPageDto,
    locked_preview: &str,
    attachment_label: &str,
    voice_preview: &str,
    photo_preview: &str,
    video_preview: &str,
    decryptor: Option<&dyn MessageDecryptor>,
) -> Vec<MessageRow> {
    page.items
        .iter()
        .rev()
        .map(|item| {
            let (text, voice, images, video) = message_content(
                item,
                locked_preview,
                attachment_label,
                voice_preview,
                photo_preview,
                video_preview,
                decryptor,
            );
            MessageRow {
                message_uuid: item.message_uuid.clone(),
                text,
                voice,
                images,
                video,
                at: item.created_at.clone(),
                from_me: item.is_from_me,
            }
        })
        .collect()
}

/// Body of `POST /api/messaging/conversations/{uuid}/messages` for one v1 wire.
///
/// FSCP v1 carries one recipient row per participant, so both ciphertext fields
/// are the same string (`try_validate_dual_wire`). A media message binds the
/// uploaded asset uuids in the server-side metadata arrays and in the FSCP
/// blocks; text messages stay empty in all media arrays. A collage binds every
/// uploaded photo in `image_asset_uuids` in the same order as its image blocks.
#[must_use]
pub fn send_message_request(
    wire: &str,
    image_asset_uuids: &[String],
    video_asset_uuid: Option<&str>,
    voice_asset_uuid: Option<&str>,
) -> PostConversationMessageRequest {
    PostConversationMessageRequest {
        encrypted_for_receiver: wire.to_string(),
        encrypted_for_sender: wire.to_string(),
        image_asset_uuids: image_asset_uuids.to_vec(),
        video_asset_uuids: video_asset_uuid.into_iter().map(str::to_string).collect(),
        voice_asset_uuids: voice_asset_uuid.into_iter().map(str::to_string).collect(),
    }
}

/// Replaces `{name}` placeholders in a pre-localised template.
///
/// The SSR page hands the entry plain templates (`"Send {count} photos"`); the
/// entry fills the numbers it knows without carrying a second catalog copy.
#[must_use]
pub fn fill_placeholders(template: &str, values: &[(&str, &str)]) -> String {
    let mut filled = template.to_string();
    for (name, value) in values {
        filled = filled.replace(&format!("{{{name}}}"), value);
    }
    filled
}

/// Parses the send response.
///
/// # Errors
///
/// [`ChatError`] carries the status failure or [`ChatError::BadResponse`] when
/// the body is not the closed `SendMessageResultDto`.
pub fn parse_send_result(status: u16, body: &str) -> Result<SendMessageResultDto, ChatError> {
    if status != 200 {
        return Err(status_error(status));
    }
    serde_json::from_str(body).map_err(|_| ChatError::BadResponse)
}

/// Groups the first twelve base64url characters of a device signing key.
///
/// The device panel shows this fingerprint next to an approve or recovery
/// confirmation; it is a local confirmation aid, not a trust anchor — the
/// kernel still verifies the registered key it acts on.
#[must_use]
pub fn device_fingerprint(signing_public_key: &str) -> String {
    let chars: Vec<char> = signing_public_key
        .chars()
        .filter(|value| value.is_ascii_alphanumeric() || *value == '-' || *value == '_')
        .take(12)
        .collect();
    let mut grouped = String::with_capacity(chars.len() + 3);
    for (index, chunk) in chars.chunks(4).enumerate() {
        if index > 0 {
            grouped.push('-');
        }
        grouped.extend(chunk);
    }
    if grouped.is_empty() {
        grouped.push('—');
    } else if signing_public_key.chars().count() > chars.len() {
        grouped.push('…');
    }
    grouped
}

/// DNS namespace of the Flora UUIDv5 derivations (`uuid.NAMESPACE_DNS` parity).
const FLORA_UUID_NAMESPACE_DNS: uuid::Uuid = uuid::uuid!("6ba7b810-9dad-11d1-80b4-00c04fd430c8");

/// `conversationUuid` of a 1:1 DM: `UUIDv5(namespace, "<min>|<max>|fscp-dm-v1")`.
///
/// Parity with `flora_shared::uuid_v5::dm_conversation_uuid` and TS
/// `dmConversationUuid`. Invalid ids return `None`.
#[must_use]
pub fn dm_conversation_uuid(owner_user_uuid: &str, peer_user_uuid: &str) -> Option<String> {
    let owner = uuid::Uuid::parse_str(owner_user_uuid.trim()).ok()?;
    let peer = uuid::Uuid::parse_str(peer_user_uuid.trim()).ok()?;
    let a = owner.to_string();
    let b = peer.to_string();
    let (low, high) = if a <= b { (a, b) } else { (b, a) };
    Some(
        uuid::Uuid::new_v5(
            &FLORA_UUID_NAMESPACE_DNS,
            format!("{low}|{high}|fscp-dm-v1").as_bytes(),
        )
        .to_string(),
    )
}

/// Deep-link target of the opener query (`?with=<uuid>&u=<username>&n=<name>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeepLinkTarget {
    /// Peer account UUID (canonical lowercase).
    pub peer_uuid: String,
    /// Peer username without `@`; empty when absent.
    pub username: String,
    /// Peer display name; empty when absent.
    pub display_name: String,
}

/// Parses the messaging-origin query for the `/messages?with=…` deep link.
///
/// Mirrors the Next page (`searchParams.get("with")` …): a missing or malformed
/// `with` uuid is ignored; `u` and `n` are sanitized one-line labels.
#[must_use]
pub fn parse_deep_link_query(search: &str) -> Option<DeepLinkTarget> {
    if search.len() > DEEP_LINK_QUERY_MAX_CHARS {
        return None;
    }
    let query = search.strip_prefix('?').unwrap_or(search);
    let mut peer_uuid = None;
    let mut username = String::new();
    let mut display_name = String::new();
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        match key {
            "with" => peer_uuid = Some(percent_decode_query(value)),
            "u" => username = percent_decode_query(value),
            "n" => display_name = percent_decode_query(value),
            _ => {}
        }
    }
    let peer_uuid = peer_uuid?.trim().to_ascii_lowercase();
    if !is_uuid(&peer_uuid) {
        return None;
    }
    Some(DeepLinkTarget {
        peer_uuid,
        username: sanitize_query_label(&username, 64)
            .trim_start_matches('@')
            .to_string(),
        display_name: sanitize_query_label(&display_name, 80),
    })
}

fn percent_decode_query(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (
                hex_value_query(bytes[index + 1]),
                hex_value_query(bytes[index + 2]),
            ) {
                out.push((high << 4) | low);
                index += 3;
                continue;
            }
        }
        if byte == b'+' {
            out.push(b' ');
        } else {
            out.push(byte);
        }
        index += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_string())
}

const fn hex_value_query(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn sanitize_query_label(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .filter(|ch| !ch.is_control())
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Canonical UUID shape (`8-4-4-4-12` hex) accepted as a path segment.
#[must_use]
pub fn is_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate() {
        let separator = matches!(index, 8 | 13 | 18 | 23);
        if separator {
            if *byte != b'-' {
                return false;
            }
        } else if !byte.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

fn base(shell_origin: &str) -> Result<String, ChatError> {
    bridge::origin_only(shell_origin).ok_or(ChatError::InvalidOrigin)
}

fn uuid_segment(conversation_uuid: &str) -> Result<&str, ChatError> {
    if is_uuid(conversation_uuid) {
        Ok(conversation_uuid)
    } else {
        Err(ChatError::InvalidConversation)
    }
}

fn status_error(status: u16) -> ChatError {
    match status {
        401 => ChatError::Unauthorized,
        403 => ChatError::Forbidden,
        404 => ChatError::NotFound,
        500..=599 => ChatError::Unavailable,
        _ => ChatError::BadResponse,
    }
}

fn display_name(item: &ConversationListItemDto) -> &str {
    if item.other_display_name.trim().is_empty() {
        item.other_username.as_str()
    } else {
        item.other_display_name.as_str()
    }
}

fn conversation_preview(
    item: &ConversationListItemDto,
    locked_preview: &str,
    attachment_label: &str,
    voice_preview: &str,
    photo_preview: &str,
    video_preview: &str,
    decryptor: Option<&dyn MessageDecryptor>,
) -> String {
    if let Some(text) = plaintext(&item.last_message_content) {
        return text.to_string();
    }
    if let Some(wire) = item.last_message_encrypted_for_me.as_deref() {
        if let Some(opened) = decryptor.and_then(|decryptor| decryptor.decrypt(wire)) {
            if !opened.text.trim().is_empty() {
                return opened.text.trim().to_string();
            }
            if opened.voice.is_some() {
                return voice_preview.to_string();
            }
            if !opened.images.is_empty() {
                return photo_preview.to_string();
            }
            if opened.video.is_some() {
                return video_preview.to_string();
            }
            if opened.has_media {
                return attachment_label.to_string();
            }
            return String::new();
        }
        return locked_preview.to_string();
    }
    String::new()
}

fn message_content(
    item: &MessageItemDto,
    locked_preview: &str,
    attachment_label: &str,
    voice_preview: &str,
    photo_preview: &str,
    video_preview: &str,
    decryptor: Option<&dyn MessageDecryptor>,
) -> (
    String,
    Option<VoiceMessage>,
    Vec<ImageMessage>,
    Option<VideoMessage>,
) {
    if let Some(text) = plaintext(&item.content) {
        return (text.to_string(), None, Vec::new(), None);
    }
    if let Some(wire) = item.encrypted_for_me.as_deref()
        && let Some(opened) = decryptor.and_then(|decryptor| decryptor.decrypt(wire))
    {
        if opened.voice.is_some() || !opened.images.is_empty() || opened.video.is_some() {
            return (opened.text, opened.voice, opened.images, opened.video);
        }
        if !opened.text.trim().is_empty() {
            return (opened.text, None, Vec::new(), None);
        }
        if opened.has_media {
            return (attachment_label.to_string(), None, Vec::new(), None);
        }
        return (String::new(), None, Vec::new(), None);
    }
    if !item.voice_asset_uuids.is_empty() {
        return (voice_preview.to_string(), None, Vec::new(), None);
    }
    if !item.image_asset_uuids.is_empty() {
        return (photo_preview.to_string(), None, Vec::new(), None);
    }
    if !item.video_asset_uuids.is_empty() {
        return (video_preview.to_string(), None, Vec::new(), None);
    }
    if item.encrypted_for_me.is_some() {
        return (locked_preview.to_string(), None, Vec::new(), None);
    }
    (String::new(), None, Vec::new(), None)
}

fn plaintext(value: &Option<String>) -> Option<&str> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

/// What one registry poll of the pending recovery identity means for the target panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingEnrollmentDecision {
    /// The trusted device approved the row; the password can finish the recovery.
    Approved,
    /// No approve yet; keep polling.
    Waiting,
    /// The row is revoked or gone; the user has to enroll again.
    Rejected,
}

/// Maps the registry state of the pending row onto the next panel step.
#[must_use]
pub fn pending_enrollment_decision(state: &FscpEnrollmentState) -> PendingEnrollmentDecision {
    match state {
        FscpEnrollmentState::Active => PendingEnrollmentDecision::Approved,
        FscpEnrollmentState::Pending => PendingEnrollmentDecision::Waiting,
        FscpEnrollmentState::Revoked
        | FscpEnrollmentState::Foreign
        | FscpEnrollmentState::Unknown(_) => PendingEnrollmentDecision::Rejected,
    }
}

/// Which visible line a failed recovery completion shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryCompletionFailure {
    /// The account password was blank.
    NoPassword,
    /// The D2D envelope is absent: the trusted device has not sent it yet.
    KeyMissing,
    /// The envelope failed verification.
    KeyRejected,
    /// Any other failure (transport, server state, backup build).
    Other,
}

/// Maps a completion error onto the panel line without leaking kernel text.
#[must_use]
pub fn recovery_completion_failure(error: &FscpRecoveryError) -> RecoveryCompletionFailure {
    match error {
        FscpRecoveryError::NoPassword => RecoveryCompletionFailure::NoPassword,
        FscpRecoveryError::Transport(TransportError::Status { status: 404 }) => {
            RecoveryCompletionFailure::KeyMissing
        }
        // An envelope without a relayed approval token is not usable for
        // `unlock-complete`; the trusted device must send a current one.
        FscpRecoveryError::MissingProof | FscpRecoveryError::Envelope { .. } => {
            RecoveryCompletionFailure::KeyRejected
        }
        _ => RecoveryCompletionFailure::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHELL: &str = "https://social.flora-s.net";
    const CONVERSATION: &str = "11111111-1111-4111-8111-111111111111";
    const MESSAGE: &str = "77777777-7777-4777-8777-777777777777";
    const PEER: &str = "22222222-2222-4222-8222-222222222222";

    #[test]
    fn a_pending_recovery_row_maps_onto_the_next_panel_step() {
        assert_eq!(
            pending_enrollment_decision(&FscpEnrollmentState::Active),
            PendingEnrollmentDecision::Approved
        );
        assert_eq!(
            pending_enrollment_decision(&FscpEnrollmentState::Pending),
            PendingEnrollmentDecision::Waiting
        );
        assert_eq!(
            pending_enrollment_decision(&FscpEnrollmentState::Revoked),
            PendingEnrollmentDecision::Rejected
        );
        assert_eq!(
            pending_enrollment_decision(&FscpEnrollmentState::Foreign),
            PendingEnrollmentDecision::Rejected
        );
        assert_eq!(
            pending_enrollment_decision(&FscpEnrollmentState::Unknown("Rotating".to_owned())),
            PendingEnrollmentDecision::Rejected
        );
    }

    #[test]
    fn a_failed_recovery_completion_maps_onto_one_line() {
        assert_eq!(
            recovery_completion_failure(&FscpRecoveryError::NoPassword),
            RecoveryCompletionFailure::NoPassword
        );
        assert_eq!(
            recovery_completion_failure(&FscpRecoveryError::MissingProof),
            RecoveryCompletionFailure::KeyRejected
        );
        assert_eq!(
            recovery_completion_failure(&FscpRecoveryError::Transport(TransportError::status(404))),
            RecoveryCompletionFailure::KeyMissing
        );
        assert_eq!(
            recovery_completion_failure(&FscpRecoveryError::Transport(TransportError::status(409))),
            RecoveryCompletionFailure::Other
        );
        assert_eq!(
            recovery_completion_failure(&FscpRecoveryError::Transport(TransportError::Network)),
            RecoveryCompletionFailure::Other
        );
        assert_eq!(
            recovery_completion_failure(&FscpRecoveryError::Protocol),
            RecoveryCompletionFailure::Other
        );
    }

    fn conversation(
        display_name: &str,
        username: &str,
        content: Option<&str>,
        encrypted: Option<&str>,
        unread: u32,
    ) -> ConversationListItemDto {
        ConversationListItemDto {
            conversation_uuid: CONVERSATION.to_string(),
            last_message_at: "2026-11-24T10:00:00Z".to_string(),
            last_message_content: content.map(str::to_string),
            last_message_encrypted_for_me: encrypted.map(str::to_string),
            last_message_is_from_me: false,
            last_message_is_read: false,
            other_avatar_uuid: None,
            other_display_name: display_name.to_string(),
            other_user_is_online: true,
            other_user_last_seen_at: None,
            other_user_uuid: PEER.to_string(),
            other_username: username.to_string(),
            unread_count: unread,
        }
    }

    fn message(
        uuid: &str,
        content: Option<&str>,
        encrypted: Option<&str>,
        media: bool,
        from_me: bool,
    ) -> MessageItemDto {
        MessageItemDto {
            content: content.map(str::to_string),
            created_at: "2026-11-24T10:00:00Z".to_string(),
            encrypted_for_me: encrypted.map(str::to_string),
            frank_tag_base64_url: None,
            image_asset_uuids: if media {
                vec!["aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa".to_string()]
            } else {
                Vec::new()
            },
            is_from_me: from_me,
            is_read: true,
            message_uuid: uuid.to_string(),
            sender_user_uuid: PEER.to_string(),
            server_frank_receipt: None,
            video_asset_uuids: Vec::new(),
            voice_asset_uuids: Vec::new(),
        }
    }

    #[test]
    fn urls_are_built_from_a_valid_origin_and_a_uuid_segment() {
        assert_eq!(
            conversations_url(SHELL).expect("list"),
            "https://social.flora-s.net/api/messaging/conversations?take=20"
        );
        assert_eq!(
            messages_url(SHELL, CONVERSATION).expect("thread"),
            format!(
                "https://social.flora-s.net/api/messaging/conversations/{CONVERSATION}/messages?take=50"
            )
        );
        assert_eq!(
            read_url(SHELL, CONVERSATION).expect("read"),
            format!("https://social.flora-s.net/api/messaging/conversations/{CONVERSATION}/read")
        );
        assert_eq!(
            send_message_url(SHELL, CONVERSATION).expect("send"),
            format!(
                "https://social.flora-s.net/api/messaging/conversations/{CONVERSATION}/messages"
            )
        );
        assert_eq!(
            voice_upload_url(SHELL).expect("voice upload"),
            "https://social.flora-s.net/api/messaging/voice-assets"
        );
        assert_eq!(
            voice_asset_url(SHELL, "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").expect("voice asset"),
            "https://social.flora-s.net/api/messaging/voice-assets/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
        );
        assert_eq!(
            voice_asset_url(SHELL, "../../api/auth/me"),
            Err(ChatError::InvalidAsset)
        );
        assert_eq!(
            image_upload_url(SHELL).expect("image upload"),
            "https://social.flora-s.net/api/messaging/image-assets"
        );
        assert_eq!(
            image_asset_url(SHELL, "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").expect("image asset"),
            "https://social.flora-s.net/api/messaging/image-assets/aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
        );
        assert_eq!(
            image_asset_url(SHELL, "../../api/auth/me"),
            Err(ChatError::InvalidAsset)
        );
        for bad in [
            "social.flora-s.net",
            "https://social.flora-s.net/api",
            "https://social.flora-s.net?x=1",
        ] {
            assert_eq!(
                conversations_url(bad),
                Err(ChatError::InvalidOrigin),
                "{bad}"
            );
        }
        for bad in [
            "../../api/auth/me",
            "11111111111141118111111111111111",
            "11111111-1111-4111-8111-11111111111z",
            "",
        ] {
            assert_eq!(
                messages_url(SHELL, bad),
                Err(ChatError::InvalidConversation),
                "{bad}"
            );
        }
    }

    #[test]
    fn cursors_are_opaque_single_query_values() {
        assert_eq!(
            conversations_url_with_cursor(SHELL, Some("a+b/c==")).expect("list cursor"),
            "https://social.flora-s.net/api/messaging/conversations?take=20&cursor=a%2Bb%2Fc%3D%3D"
        );
        assert_eq!(
            messages_url_with_cursor(SHELL, CONVERSATION, Some("page:2|next"))
                .expect("thread cursor"),
            format!(
                "https://social.flora-s.net/api/messaging/conversations/{CONVERSATION}/messages?take=50&cursor=page%3A2%7Cnext"
            )
        );
        assert_eq!(
            messages_url_with_peer(SHELL, CONVERSATION, Some(CONVERSATION), Some("page:2|next"))
                .expect("thread with peer"),
            format!(
                "https://social.flora-s.net/api/messaging/conversations/{CONVERSATION}/messages?take=50&cursor=page%3A2%7Cnext&otherUserUuid={CONVERSATION}"
            )
        );
        assert_eq!(
            read_url_with_peer(SHELL, CONVERSATION, Some(CONVERSATION)).expect("read with peer"),
            format!(
                "https://social.flora-s.net/api/messaging/conversations/{CONVERSATION}/read?otherUserUuid={CONVERSATION}"
            )
        );
        assert_eq!(
            messages_url_with_peer(SHELL, CONVERSATION, Some("../other"), None),
            Err(ChatError::InvalidConversation)
        );
        assert_eq!(
            conversations_url_with_cursor(SHELL, Some("safe-._~")).expect("unreserved"),
            "https://social.flora-s.net/api/messaging/conversations?take=20&cursor=safe-._~"
        );
    }

    #[test]
    fn deep_link_query_keeps_only_a_valid_peer_and_sanitized_labels() {
        assert_eq!(
            parse_deep_link_query(
                "?with=AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA&u=%40anna_moroz&n=Anna+Moroz&x=1"
            ),
            Some(DeepLinkTarget {
                peer_uuid: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa".to_string(),
                username: "anna_moroz".to_string(),
                display_name: "Anna Moroz".to_string(),
            })
        );
        assert!(parse_deep_link_query("?with=not-a-uuid").is_none());
        assert!(parse_deep_link_query("?u=anna").is_none());
        let long = parse_deep_link_query(&format!(
            "?with=aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa&n={}",
            "n".repeat(200)
        ))
        .expect("long label");
        assert_eq!(long.display_name.chars().count(), 80);
    }

    #[test]
    fn dm_conversation_uuid_matches_the_shared_golden_vectors() {
        assert_eq!(
            dm_conversation_uuid(
                "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
                "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"
            )
            .as_deref(),
            Some("17caed55-ccf4-5fd2-8dc6-286a38ddea14")
        );
        assert_eq!(
            dm_conversation_uuid(
                "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
                "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
            )
            .as_deref(),
            Some("17caed55-ccf4-5fd2-8dc6-286a38ddea14")
        );
        assert_eq!(
            dm_conversation_uuid(
                "0198c5b6-7e2d-7abc-9def-0123456789ab",
                "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"
            )
            .as_deref(),
            Some("39bd6963-f56c-5eb4-b91b-edcac10702b7")
        );
        assert!(dm_conversation_uuid("nope", "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb").is_none());
    }

    #[test]
    fn unusable_cursors_are_rejected_before_a_request() {
        let long = "a".repeat(CURSOR_MAX_CHARS + 1);
        for bad in ["", long.as_str(), "a\nb", "tab\tvalue"] {
            assert_eq!(
                conversations_url_with_cursor(SHELL, Some(bad)),
                Err(ChatError::InvalidCursor),
                "{bad:?}"
            );
            assert_eq!(
                messages_url_with_cursor(SHELL, CONVERSATION, Some(bad)),
                Err(ChatError::InvalidCursor),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn only_a_page_with_a_cursor_continues() {
        let page = |has_more: bool, cursor: Option<&str>| ConversationsPageDto {
            has_more,
            items: Vec::new(),
            next_cursor: cursor.map(str::to_string),
        };
        assert_eq!(
            conversations_next_cursor(&page(true, Some("next"))),
            Some("next")
        );
        assert_eq!(conversations_next_cursor(&page(true, None)), None);
        assert_eq!(conversations_next_cursor(&page(true, Some(""))), None);
        assert_eq!(conversations_next_cursor(&page(false, Some("stale"))), None);
        let thread = MessagesPageDto {
            has_more: true,
            items: Vec::new(),
            next_cursor: Some("older".to_string()),
        };
        assert_eq!(messages_next_cursor(&thread), Some("older"));
    }

    #[test]
    fn fresh_pages_keep_the_older_rows_they_did_not_repeat() {
        let row = |uuid: &str, name: &str| ConversationRow {
            conversation_uuid: uuid.to_string(),
            peer_uuid: PEER.to_string(),
            avatar_uuid: None,
            name: name.to_string(),
            handle: name.to_lowercase(),
            online: false,
            preview: String::new(),
            at: "2026-11-24T10:00:00Z".to_string(),
            unread: 0,
        };
        let fresh = vec![row(CONVERSATION, "Bob")];
        let previous = vec![
            row(CONVERSATION, "Bob"),
            row("33333333-3333-4333-8333-333333333333", "Carol"),
        ];
        let merged = merge_conversation_rows(fresh, &previous);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].name, "Bob");
        assert_eq!(merged[1].name, "Carol");
    }

    #[test]
    fn uuid_shape_is_strict() {
        assert!(is_uuid(CONVERSATION));
        assert!(is_uuid("AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA"));
        for value in [
            "11111111-1111-4111-8111-11111111111",
            "11111111-1111-4111-8111-1111111111111",
            "1111111-11111-4111-8111-111111111111",
            "11111111_1111-4111-8111-111111111111",
            "11111111-1111-4111-8111-11111111111g",
        ] {
            assert!(!is_uuid(value), "{value}");
        }
    }

    #[test]
    fn decrypted_wires_replace_the_locked_label() {
        struct Fake;
        impl MessageDecryptor for Fake {
            fn decrypt(&self, wire: &str) -> Option<DecryptedMessage> {
                (wire == "cipher").then(|| DecryptedMessage {
                    text: "Decrypted text".to_string(),
                    voice: None,
                    images: Vec::new(),
                    video: None,
                    has_media: false,
                })
            }
        }
        let conversations = ConversationsPageDto {
            has_more: false,
            items: vec![conversation("Bob", "bob", None, Some("cipher"), 1)],
            next_cursor: None,
        };
        let rows = conversation_rows(
            &conversations,
            "Encrypted message",
            "Attachment",
            "Voice message",
            "Photo",
            "Video message",
            Some(&Fake),
        );
        assert_eq!(rows[0].preview, "Decrypted text");

        let thread = MessagesPageDto {
            has_more: false,
            items: vec![message(MESSAGE, None, Some("cipher"), false, false)],
            next_cursor: None,
        };
        let rows = message_rows(
            &thread,
            "Encrypted message",
            "Attachment",
            "Voice message",
            "Photo",
            "Video message",
            Some(&Fake),
        );
        assert_eq!(rows[0].text, "Decrypted text");

        let unknown = MessagesPageDto {
            has_more: false,
            items: vec![message(MESSAGE, None, Some("other"), false, false)],
            next_cursor: None,
        };
        let rows = message_rows(
            &unknown,
            "Encrypted message",
            "Attachment",
            "Voice message",
            "Photo",
            "Video message",
            Some(&Fake),
        );
        assert_eq!(rows[0].text, "Encrypted message");
    }

    #[test]
    fn voice_blocks_become_voice_rows_and_previews() {
        struct Voice;
        impl MessageDecryptor for Voice {
            fn decrypt(&self, wire: &str) -> Option<DecryptedMessage> {
                (wire == "voice-wire").then(|| DecryptedMessage {
                    text: String::new(),
                    voice: Some(VoiceMessage {
                        asset_uuid: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa".to_string(),
                        duration_ms: 1_500,
                        waveform: vec![0, 11, 6],
                        content_type: "audio/webm".to_string(),
                        key_base64_url: "a2V5".to_string(),
                        nonce_base64_url: "bm9uY2U".to_string(),
                    }),
                    images: Vec::new(),
                    video: None,
                    has_media: false,
                })
            }
        }
        let conversations = ConversationsPageDto {
            has_more: false,
            items: vec![conversation("Bob", "bob", None, Some("voice-wire"), 0)],
            next_cursor: None,
        };
        let rows = conversation_rows(
            &conversations,
            "Encrypted",
            "Attachment",
            "Voice message",
            "Photo",
            "Video message",
            Some(&Voice),
        );
        assert_eq!(rows[0].preview, "Voice message");

        let thread = MessagesPageDto {
            has_more: false,
            items: vec![message(MESSAGE, None, Some("voice-wire"), false, false)],
            next_cursor: None,
        };
        let rows = message_rows(
            &thread,
            "Encrypted",
            "Attachment",
            "Voice message",
            "Photo",
            "Video message",
            Some(&Voice),
        );
        assert_eq!(rows[0].text, "");
        let voice = rows[0].voice.as_ref().expect("voice block");
        assert_eq!(voice.asset_uuid, "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa");
        assert_eq!(voice.duration_ms, 1_500);
        assert_eq!(voice.waveform, vec![0, 11, 6]);
        assert!(rows[0].images.is_empty());
    }

    #[test]
    fn image_blocks_become_photo_rows_and_previews() {
        struct Photo;
        impl MessageDecryptor for Photo {
            fn decrypt(&self, wire: &str) -> Option<DecryptedMessage> {
                (wire == "photo-wire").then(|| DecryptedMessage {
                    text: String::new(),
                    voice: None,
                    images: vec![ImageMessage {
                        asset_uuid: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa".to_string(),
                        content_type: "image/jpeg".to_string(),
                        key_base64_url: "a2V5".to_string(),
                        nonce_base64_url: "bm9uY2U".to_string(),
                    }],
                    video: None,
                    has_media: false,
                })
            }
        }
        let conversations = ConversationsPageDto {
            has_more: false,
            items: vec![conversation("Bob", "bob", None, Some("photo-wire"), 0)],
            next_cursor: None,
        };
        let rows = conversation_rows(
            &conversations,
            "Encrypted",
            "Attachment",
            "Voice message",
            "Photo",
            "Video message",
            Some(&Photo),
        );
        assert_eq!(rows[0].preview, "Photo");

        let thread = MessagesPageDto {
            has_more: false,
            items: vec![message(MESSAGE, None, Some("photo-wire"), false, false)],
            next_cursor: None,
        };
        let rows = message_rows(
            &thread,
            "Encrypted",
            "Attachment",
            "Voice message",
            "Photo",
            "Video message",
            Some(&Photo),
        );
        assert_eq!(rows[0].text, "");
        assert!(rows[0].voice.is_none());
        assert_eq!(rows[0].images.len(), 1);
        assert_eq!(rows[0].images[0].content_type, "image/jpeg");
        assert_eq!(rows[0].images[0].key_base64_url, "a2V5");
    }

    #[test]
    fn video_blocks_become_video_rows_and_previews() {
        struct Video;
        impl MessageDecryptor for Video {
            fn decrypt(&self, wire: &str) -> Option<DecryptedMessage> {
                (wire == "video-wire").then(|| DecryptedMessage {
                    text: String::new(),
                    voice: None,
                    images: Vec::new(),
                    video: Some(VideoMessage {
                        asset_uuid: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa".to_string(),
                        content_type: "video/webm".to_string(),
                        duration_ms: 4_000,
                        width: 640,
                        height: 480,
                        key_base64_url: "a2V5".to_string(),
                        nonce_base64_url: "bm9uY2U".to_string(),
                    }),
                    has_media: false,
                })
            }
        }
        let conversations = ConversationsPageDto {
            has_more: false,
            items: vec![conversation("Bob", "bob", None, Some("video-wire"), 0)],
            next_cursor: None,
        };
        let rows = conversation_rows(
            &conversations,
            "Encrypted",
            "Attachment",
            "Voice message",
            "Photo",
            "Video message",
            Some(&Video),
        );
        assert_eq!(rows[0].preview, "Video message");

        let thread = MessagesPageDto {
            has_more: false,
            items: vec![message(MESSAGE, None, Some("video-wire"), false, false)],
            next_cursor: None,
        };
        let rows = message_rows(
            &thread,
            "Encrypted",
            "Attachment",
            "Voice message",
            "Photo",
            "Video message",
            Some(&Video),
        );
        assert_eq!(rows[0].text, "");
        assert!(rows[0].voice.is_none());
        assert!(rows[0].images.is_empty());
        let video = rows[0].video.as_ref().expect("video block");
        assert_eq!(video.asset_uuid, "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa");
        assert_eq!(video.content_type, "video/webm");
        assert_eq!(video.duration_ms, 4_000);
        assert_eq!((video.width, video.height), (640, 480));
        assert_eq!(video.key_base64_url, "a2V5");
    }

    #[test]
    fn media_arrays_fall_back_to_localized_labels() {
        let mut voice = message(MESSAGE, None, None, false, false);
        voice.voice_asset_uuids = vec!["aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa".to_string()];
        let page = MessagesPageDto {
            has_more: false,
            items: vec![voice],
            next_cursor: None,
        };
        let rows = message_rows(
            &page,
            "Encrypted",
            "Attachment",
            "Voice message",
            "Photo",
            "Video message",
            None,
        );
        assert_eq!(rows[0].text, "Voice message");
        assert!(rows[0].voice.is_none());

        let photo = message(MESSAGE, None, None, true, false);
        let page = MessagesPageDto {
            has_more: false,
            items: vec![photo],
            next_cursor: None,
        };
        let rows = message_rows(
            &page,
            "Encrypted",
            "Attachment",
            "Voice message",
            "Photo",
            "Video message",
            None,
        );
        assert_eq!(rows[0].text, "Photo");
        assert!(rows[0].images.is_empty());

        let mut video = message(MESSAGE, None, None, false, false);
        video.video_asset_uuids = vec!["cccccccc-cccc-4ccc-8ccc-cccccccccccc".to_string()];
        let page = MessagesPageDto {
            has_more: false,
            items: vec![video],
            next_cursor: None,
        };
        let rows = message_rows(
            &page,
            "Encrypted",
            "Attachment",
            "Voice message",
            "Photo",
            "Video message",
            None,
        );
        assert_eq!(rows[0].text, "Video message");
        assert!(rows[0].video.is_none());
    }

    #[test]
    fn send_request_uses_one_wire_for_both_ciphertexts() {
        let wire = "fscp1:example";
        let request = send_message_request(wire, &[], None, None);
        assert_eq!(request.encrypted_for_receiver, wire);
        assert_eq!(request.encrypted_for_sender, wire);
        assert!(request.image_asset_uuids.is_empty());
        assert!(request.video_asset_uuids.is_empty());
        assert!(request.voice_asset_uuids.is_empty());
        assert_eq!(
            serde_json::to_value(&request).expect("json"),
            serde_json::json!({
                "encryptedForReceiver": wire,
                "encryptedForSender": wire,
                "voiceAssetUuids": [],
                "imageAssetUuids": [],
                "videoAssetUuids": [],
            })
        );

        let voice = send_message_request(
            wire,
            &[],
            None,
            Some("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"),
        );
        assert_eq!(
            voice.voice_asset_uuids,
            vec!["aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa".to_string()]
        );
        assert!(voice.image_asset_uuids.is_empty());

        let photo = send_message_request(
            wire,
            &[String::from("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb")],
            None,
            None,
        );
        assert_eq!(
            photo.image_asset_uuids,
            vec!["bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".to_string()]
        );
        assert!(photo.voice_asset_uuids.is_empty());

        let collage = send_message_request(
            wire,
            &[
                String::from("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"),
                String::from("dddddddd-dddd-4ddd-8ddd-dddddddddddd"),
            ],
            None,
            None,
        );
        assert_eq!(
            collage.image_asset_uuids,
            vec![
                "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".to_string(),
                "dddddddd-dddd-4ddd-8ddd-dddddddddddd".to_string()
            ]
        );

        let video = send_message_request(
            wire,
            &[],
            Some("cccccccc-cccc-4ccc-8ccc-cccccccccccc"),
            None,
        );
        assert_eq!(
            video.video_asset_uuids,
            vec!["cccccccc-cccc-4ccc-8ccc-cccccccccccc".to_string()]
        );
        assert!(video.image_asset_uuids.is_empty());
        assert!(video.voice_asset_uuids.is_empty());
    }

    #[test]
    fn placeholders_fill_from_the_ssr_template() {
        assert_eq!(
            fill_placeholders("Send {count} photos", &[("count", "3"), ("index", "1")]),
            "Send 3 photos"
        );
        assert_eq!(
            fill_placeholders(
                "Open photo {index} of {count}",
                &[("index", "2"), ("count", "4")]
            ),
            "Open photo 2 of 4"
        );
        assert_eq!(
            fill_placeholders("no braces", &[("count", "1")]),
            "no braces"
        );
    }

    #[test]
    fn a_device_fingerprint_groups_the_first_twelve_characters() {
        assert_eq!(
            device_fingerprint("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdef"),
            "ABCD-EFGH-IJKL…"
        );
        assert_eq!(device_fingerprint("abc"), "abc");
        assert_eq!(device_fingerprint(""), "—");
        assert_eq!(device_fingerprint("!!!!"), "—");
    }

    #[test]
    fn send_result_is_closed() {
        let body = serde_json::json!({
            "messageUuid": MESSAGE,
            "createdAt": "2026-11-24T10:00:00Z",
            "encryptedForMe": "fscp1:example",
        })
        .to_string();
        let result = parse_send_result(200, &body).expect("result");
        assert_eq!(result.message_uuid, MESSAGE);
        assert!(matches!(
            parse_send_result(401, &body),
            Err(ChatError::Unauthorized)
        ));
        assert!(matches!(
            parse_send_result(200, "{}"),
            Err(ChatError::BadResponse)
        ));
    }

    #[test]
    fn statuses_map_onto_visible_outcomes() {
        let body = r#"{"items":[],"nextCursor":null,"hasMore":false}"#;
        assert!(parse_conversations(200, body).is_ok());
        // `matches!` keeps the generated types out of `Debug` bounds they do not have.
        assert!(matches!(
            parse_conversations(401, body),
            Err(ChatError::Unauthorized)
        ));
        assert!(matches!(
            parse_conversations(403, body),
            Err(ChatError::Forbidden)
        ));
        assert!(matches!(
            parse_conversations(404, body),
            Err(ChatError::NotFound)
        ));
        assert!(matches!(
            parse_conversations(503, body),
            Err(ChatError::Unavailable)
        ));
        assert!(matches!(
            parse_conversations(418, body),
            Err(ChatError::BadResponse)
        ));
        assert!(matches!(
            parse_conversations(200, "{}"),
            Err(ChatError::BadResponse)
        ));
        assert!(
            matches!(
                parse_messages(200, r#"{"items":[],"nextCursor":null}"#),
                Err(ChatError::BadResponse)
            ),
            "hasMore is required"
        );
    }

    #[test]
    fn conversations_accept_the_additive_account_block_flag_only() {
        let with_block = r#"{"items":[{"conversationUuid":"0191a000-0000-7000-8000-0000000000c1","lastMessageAt":"2026-11-24T10:00:00Z","lastMessageContent":"hi","lastMessageEncryptedForMe":null,"lastMessageIsFromMe":false,"lastMessageIsRead":false,"otherAvatarUuid":null,"otherDisplayName":"Bob","otherUserIsOnline":false,"otherUserLastSeenAt":null,"otherUserUuid":"0191a000-0000-7000-8000-0000000000b1","otherUsername":"bob","unreadCount":0,"otherAccountBlocked":true}],"hasMore":false,"nextCursor":null}"#;
        assert!(parse_conversations(200, with_block).is_ok());
        let unknown = with_block.replace("otherAccountBlocked", "someOtherUnknown");
        assert!(matches!(
            parse_conversations(200, &unknown),
            Err(ChatError::BadResponse)
        ));
    }

    #[test]
    fn conversation_rows_fall_back_to_the_username_and_the_locked_preview() {
        let page = ConversationsPageDto {
            has_more: false,
            items: vec![
                conversation("  ", "bob", None, Some("cipher"), 3),
                conversation("Carol", "carol", Some("  See you soon "), None, 0),
            ],
            next_cursor: None,
        };
        let rows = conversation_rows(
            &page,
            "Encrypted message",
            "Attachment",
            "Voice message",
            "Photo",
            "Video message",
            None,
        );
        assert_eq!(rows[0].name, "bob");
        assert_eq!(rows[0].preview, "Encrypted message");
        assert_eq!(rows[0].unread, 3);
        assert_eq!(rows[0].peer_uuid, PEER);
        assert!(rows[0].online);
        assert!(rows[1].online);
        assert_eq!(rows[1].name, "Carol");
        assert_eq!(rows[1].preview, "See you soon");
        assert_eq!(rows[1].unread, 0);
        assert_eq!(rows[1].at, "2026-11-24T10:00:00Z");
    }

    #[test]
    fn thread_rows_are_chronological_and_classified() {
        let page = MessagesPageDto {
            has_more: false,
            items: vec![
                message(MESSAGE, None, Some("cipher"), false, false),
                message(
                    "88888888-8888-4888-8888-888888888888",
                    None,
                    None,
                    true,
                    true,
                ),
                message(
                    "99999999-9999-4999-8999-999999999999",
                    Some("Hello Bob"),
                    None,
                    false,
                    true,
                ),
            ],
            next_cursor: None,
        };
        let rows = message_rows(
            &page,
            "Encrypted message",
            "Attachment",
            "Voice message",
            "Photo",
            "Video message",
            None,
        );
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].text, "Hello Bob");
        assert!(rows[0].from_me);
        assert_eq!(rows[1].text, "Photo");
        assert_eq!(rows[2].text, "Encrypted message");
        assert!(!rows[2].from_me);
        assert!(rows[1].voice.is_none());
        assert!(rows[1].images.is_empty());
    }

    #[test]
    fn events_url_uses_the_shell_origin_and_the_edge_path() {
        assert_eq!(
            events_url(SHELL).expect("url"),
            format!("{SHELL}{EVENTS_PATH}")
        );
        assert_eq!(
            events_url("https://social.flora-s.net/").expect("trailing slash"),
            format!("{SHELL}{EVENTS_PATH}")
        );
        assert_eq!(
            events_url("social.flora-s.net"),
            Err(ChatError::InvalidOrigin)
        );
    }

    #[test]
    fn sse_frames_carry_the_cursor_and_survive_splits() {
        let mut parser = SseFrameParser::default();
        assert!(
            parser
                .push(": ping\n\nid: 7\nevent: message\nda")
                .expect("part")
                .is_empty()
        );
        let frames = parser
            .push("ta: {\"conversationUuid\":\"u\"}\n\n")
            .expect("frames");
        assert_eq!(
            frames,
            vec![SseFrame {
                event: "message".to_string(),
                data: "{\"conversationUuid\":\"u\"}".to_string(),
                id: Some(7),
            }]
        );
    }

    #[test]
    fn a_frame_without_an_id_is_a_valid_resync() {
        let mut parser = SseFrameParser::default();
        let frames = parser.push("event: resync\ndata: {}\n\n").expect("frame");
        assert_eq!(frames[0].id, None);
        assert_eq!(parse_realtime_frame(&frames[0]), RealtimeSignal::Resync);
    }

    #[test]
    fn signals_are_a_closed_set() {
        let frame = |event: &str, data: &str| SseFrame {
            event: event.to_string(),
            data: data.to_string(),
            id: None,
        };
        assert_eq!(
            parse_realtime_frame(&frame(
                "message",
                &format!("{{\"conversationUuid\":\"{CONVERSATION}\"}}")
            )),
            RealtimeSignal::Message {
                conversation_uuid: CONVERSATION.to_string()
            }
        );
        assert_eq!(
            parse_realtime_frame(&frame("message", "not json")),
            RealtimeSignal::Ignored
        );
        assert_eq!(
            parse_realtime_frame(&frame("message", "{\"conversationUuid\":\"x\"}")),
            RealtimeSignal::Ignored
        );
        assert_eq!(
            parse_realtime_frame(&frame("typing", "{}")),
            RealtimeSignal::Ignored
        );
        assert_eq!(
            parse_realtime_frame(&frame("connected", "{}")),
            RealtimeSignal::Ignored
        );
    }

    #[test]
    fn malformed_cursors_and_oversize_frames_fail_closed() {
        let mut parser = SseFrameParser::default();
        assert_eq!(
            parser.push("id: nope\ndata: {}\n\n"),
            Err(ChatError::MalformedStream)
        );
        let mut parser = SseFrameParser::default();
        assert_eq!(
            parser.push(&"x".repeat(SSE_MAX_FRAME_BYTES + 1)),
            Err(ChatError::MalformedStream)
        );
    }

    #[test]
    fn reconnect_delays_grow_jitter_and_stay_inside_the_cap() {
        assert_eq!(realtime_retry_ms(0, 0.0), 500);
        assert_eq!(realtime_retry_ms(0, 0.5), 1_000);
        assert_eq!(realtime_retry_ms(1, 0.5), 2_000);
        assert_eq!(realtime_retry_ms(2, 0.5), 4_000);
        assert_eq!(realtime_retry_ms(6, 0.5), 30_000);
        assert_eq!(realtime_retry_ms(0, 1.0), 1_500);
        assert_eq!(realtime_retry_ms(0, -5.0), 500);
        assert_eq!(realtime_retry_ms(0, f64::NAN), 1_000);
    }

    #[test]
    fn a_live_refresh_keeps_older_pages_above_the_new_rows() {
        let row = |uuid: &str, text: &str| MessageRow {
            message_uuid: uuid.to_string(),
            text: text.to_string(),
            voice: None,
            images: Vec::new(),
            video: None,
            at: "2026-11-24T10:00:00Z".to_string(),
            from_me: false,
        };
        let older = row("11111111-1111-4111-8111-111111111111", "older");
        let repeated = row(MESSAGE, "repeated");
        let live = row("22222222-2222-4222-8222-222222222222", "live");
        let rows = merge_thread_rows(vec![repeated.clone(), live], &[older, repeated]);
        assert_eq!(
            rows.iter().map(|row| row.text.as_str()).collect::<Vec<_>>(),
            vec!["older", "repeated", "live"]
        );
    }
}
