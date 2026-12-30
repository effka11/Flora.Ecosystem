#![forbid(unsafe_code)]
// `_CHAT` slots hold `Closure<dyn FnMut(…)>` keep-alives by design: spelling each
// slot type once at the declaration is clearer than a one-off alias per event.
#![allow(clippy::type_complexity)]
//! DOM/fetch adapter for the `chat` route group's origin bridge and data plane.
//!
//! The page is SSR-only; this entry never hydrates a view. It installs one
//! `message` listener, validates the sender through [`crate::bridge`], exchanges
//! the ticket for a bridge token at the shell, probes the proxy with
//! `/api/messaging/unread-count`, loads the conversation list and threads through
//! `/api/messaging/conversations*` (P6-2f) and schedules renewal. The list and
//! the thread follow the server's opaque page cursors (P6-2j): one request per
//! surface at a time, a later list refresh merges instead of dropping loaded
//! pages, and an older thread page is prepended without moving the viewport.
//! Any bridge failure leaves the page readable and tells the user to reopen chat
//! from Flora.
//!
//! Renewal follows the **token** lifetime, not the ticket grant: the ticket
//! expires in a minute, the token in five. A renewal that produces no new token
//! is retried once; when the token expires with no renewal the chat locks and
//! drops the token (`origin_bridge.md` §3) instead of keeping a dead session.
//!
//! The composer stays locked until the FSCP unlock reaches `ready`; the unlock
//! and the logout wipe are serialized across tabs, and a session that ended in
//! one tab locks the others (`origin_bridge.md` §3). Every rendered string
//! except server data comes from the SSR page's `data-flora-label-*` attributes;
//! server data is written with `textContent` and `createElement` only, never HTML.
//!
//! # Multi-tab
//!
//! Every messaging document holds its own bridge token and idle lease, but the
//! sealed FSCP profile and the shell session are shared by the origin. The
//! profile resolve and the logout wipe run under [`WebLocksExecutor`], so two
//! tabs never interleave the read/decide/write window, and a completed wipe or
//! a definitive rejection announces itself on [`crate::lifecycle`]: peer tabs
//! drop keys, plaintext and the token, then acknowledge the lock to their own
//! shell (`origin_bridge.md` §3/§5).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use flora_client_api_contracts::{
    BridgeExchangeRequest, ConversationsPageDto, MessagesPageDto, UploadImageAssetResultDto,
    UploadVideoAssetResultDto, UploadVoiceAssetResultDto,
};
use flora_client_web::fscp_profile::{FscpLocalMaterial, KeyStorage, OwnerSerializer};
use flora_client_web::web::{WebFscpKeyStorage, WebLocksExecutor, WebSecureRandom};
use uuid::Uuid;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AbortController, AbortSignal, AnalyserNode, AudioBuffer, AudioContext, AudioNode, Blob,
    BlobEvent, BlobPropertyBag, BroadcastChannel, CanvasRenderingContext2d, Document, Element,
    Event, File, FormData, Headers, HtmlAudioElement, HtmlCanvasElement, HtmlInputElement,
    HtmlTextAreaElement, HtmlVideoElement, ImageBitmap, MediaRecorder, MediaRecorderOptions,
    MediaStream, MediaStreamAudioSourceNode, MediaStreamAudioSourceOptions, MediaStreamConstraints,
    MediaStreamTrack, MessageEvent, ReadableStreamDefaultReader, ReadableStreamReadResult,
    RecordingState, Request, RequestInit, Response, TextDecodeOptions, TextDecoder, Url, Window,
};
use zeroize::Zeroize;

use social_web_view::hydration::MAIN_ELEMENT_ID;
use social_web_view::messaging as view;

use crate::bridge;
use crate::chat::{self, ChatError, MessageDecryptor};
use crate::chat_api;
use crate::chat_crypto;
use crate::chat_media;
use crate::chat_v2;
use crate::lifecycle;

thread_local! {
    /// Shell origin and the exact window that may post tickets.
    static SHELL: RefCell<Option<ShellPeer>> = const { RefCell::new(None) };
    /// Live token; never persisted, never leaves this document.
    static TOKEN: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Bridge-session revision: bumped on every exchange and every lock, so a
    /// late response from an old session can never paint the current one.
    static REVISION: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// Selected conversation uuid, kept across list reloads.
    static SELECTED: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Delegated click listener of the conversation list.
    static LIST_CLICK: RefCell<Option<Closure<dyn FnMut(Event)>>> = const { RefCell::new(None) };
    /// Retry button listener.
    static RETRY_CLICK: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
    /// Pending renewal timer.
    static RENEW: RefCell<Option<i32>> = const { RefCell::new(None) };
    /// Renewal closure kept alive for the page lifetime.
    static RENEW_CALLBACK: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
    /// Renewal retry timer.
    static RETRY: RefCell<Option<i32>> = const { RefCell::new(None) };
    /// Retry closure kept alive for the page lifetime.
    static RETRY_CALLBACK: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
    /// Hard token-expiry timer.
    static EXPIRY: RefCell<Option<i32>> = const { RefCell::new(None) };
    /// Expiry closure kept alive for the page lifetime.
    static EXPIRY_CALLBACK: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
    /// Message listener kept alive for the page lifetime.
    static LISTENER: RefCell<Option<Closure<dyn FnMut(MessageEvent)>>> = const { RefCell::new(None) };
    /// One-shot `bridge:ready` retry until the shell answers with a ticket.
    static READY_RETRY: RefCell<Option<i32>> = const { RefCell::new(None) };
    /// Ready retry closure kept alive for the page lifetime.
    static READY_CALLBACK: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
    /// Signed-in account id from the shell opener (local key namespace hint).
    static IDENTITY: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Open FSCP material; never persisted in plaintext and dropped on lock.
    static FSCP: RefCell<Option<FscpLocalMaterial>> = const { RefCell::new(None) };
    /// Peer of the selected conversation, the target of a composed message.
    static SELECTED_PEER: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The selected conversation came from a deep link and has no list row yet;
    /// a list refresh must keep its thread open until the row appears.
    static SELECTED_UNLISTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Deep-link target from the opener query (`?with=…`); opened on the first token.
    static DEEP_LINK: RefCell<Option<chat::DeepLinkTarget>> = const { RefCell::new(None) };
    /// Unlock form listener.
    static UNLOCK_SUBMIT: RefCell<Option<Closure<dyn FnMut(Event)>>> = const { RefCell::new(None) };
    /// Composer form listener.
    static COMPOSER_SUBMIT: RefCell<Option<Closure<dyn FnMut(Event)>>> =
        const { RefCell::new(None) };
    /// One resolve or restore at a time.
    static UNLOCK_INFLIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// One send at a time.
    static SEND_INFLIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Pending idle-lease timer.
    static IDLE: RefCell<Option<i32>> = const { RefCell::new(None) };
    /// Idle-lease closure kept alive for the page lifetime.
    static IDLE_CALLBACK: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
    /// Activity listener that restarts the idle lease.
    static IDLE_ACTIVITY: RefCell<Option<Closure<dyn FnMut(Event)>>> = const { RefCell::new(None) };
    /// The idle lease closed the keys; do not auto-resolve on a renewal ticket.
    static IDLE_LOCKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Same-origin lifecycle channel shared with peer messaging documents.
    static CHANNEL: RefCell<Option<BroadcastChannel>> = const { RefCell::new(None) };
    /// Peer-event listener kept alive for the page lifetime.
    static CHANNEL_LISTENER: PeerListener = const { RefCell::new(None) };
    /// Conversation rows painted now; a refresh merges into them instead of
    /// dropping pages the user already opened.
    static CONVERSATIONS_ROWS: RefCell<Vec<chat::ConversationRow>> =
        const { RefCell::new(Vec::new()) };
    /// Thread rows painted now, oldest first; an older page prepends to them.
    static THREAD_ROWS: RefCell<Vec<chat::MessageRow>> = const { RefCell::new(Vec::new()) };
    /// Opaque next-page cursor; `Some` only while another page exists.
    static CONVERSATIONS_CURSOR: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Opaque older-page cursor of the open thread.
    static THREAD_CURSOR: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The list has loaded a second page; refreshes must merge, not replace.
    static CONVERSATIONS_PAGED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// One page request per surface at a time.
    static LIST_MORE_INFLIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// One older-page request per thread at a time.
    static THREAD_MORE_INFLIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Conversation-list page control listener.
    static LIST_MORE_CLICK: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
    /// Conversation search input listener.
    static SEARCH_INPUT: RefCell<Option<Closure<dyn FnMut(Event)>>> = const { RefCell::new(None) };
    /// Current client-side search query (lowercased on apply).
    static SEARCH_QUERY: RefCell<String> = const { RefCell::new(String::new()) };
    /// Thread older-page control listener.
    static THREAD_MORE_CLICK: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
    /// Thread back-to-list control listener.
    static THREAD_BACK_CLICK: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
    /// Delegated share-button listener of the thread.
    static SHARE_CLICK: RefCell<Option<Closure<dyn FnMut(Event)>>> = const { RefCell::new(None) };
    /// The thread has loaded a second (older) page; refreshes must keep its cursor.
    static THREAD_PAGED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Abort handle of the current shell event stream.
    static REALTIME_ABORT: RefCell<Option<AbortController>> = const { RefCell::new(None) };
    /// Stream generation: a cancelled or replaced stream never repaints.
    static REALTIME_GENERATION: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// Last delivered shell cursor for `Last-Event-ID` on reconnect.
    static REALTIME_LAST_ID: RefCell<Option<u64>> = const { RefCell::new(None) };
    /// Pending debounce timer of the realtime refresh.
    static REALTIME_REFRESH: RefCell<Option<i32>> = const { RefCell::new(None) };
    /// Debounce closure kept alive for the page lifetime.
    static REALTIME_CALLBACK: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
    /// A live refresh is running; further signals wait for the next round.
    static REALTIME_INFLIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A signal arrived while a refresh was running.
    static REALTIME_PENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The refresh must repaint the open thread, not only the list.
    static REALTIME_THREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Active voice recording; the closures keep the JS callbacks alive.
    static RECORDING: RefCell<Option<Recording>> = const { RefCell::new(None) };
    /// Live level meter of the active take: analyser graph and its timer.
    static RECORD_METER: RefCell<Option<RecordingMeter>> = const { RefCell::new(None) };
    /// Decrypted voice assets of the open thread, bounded; object URLs are
    /// revoked when the thread is dropped or locked.
    static VOICE_MEDIA: RefCell<Vec<VoiceMedia>> = const { RefCell::new(Vec::new()) };
    /// Delegated voice-play listener of the thread (survives row repaints).
    static VOICE_CLICK: RefCell<Option<Closure<dyn FnMut(Event)>>> = const { RefCell::new(None) };
    /// Composer voice-record button listener.
    static VOICE_RECORD_CLICK: RefCell<Option<Closure<dyn FnMut(Event)>>> =
        const { RefCell::new(None) };
    /// Recording stop-and-send listener.
    static VOICE_STOP_CLICK: RefCell<Option<Closure<dyn FnMut(Event)>>> =
        const { RefCell::new(None) };
    /// Recording discard listener.
    static VOICE_CANCEL_CLICK: RefCell<Option<Closure<dyn FnMut(Event)>>> =
        const { RefCell::new(None) };
    /// Recording timer handle and its keep-alive closure.
    static RECORD_TIMER: Cell<Option<i32>> = const { Cell::new(None) };
    static RECORD_TIMER_CALLBACK: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
    /// Start of the active take, milliseconds since the epoch.
    static RECORD_STARTED: Cell<f64> = const { Cell::new(0.0) };
    /// Composer photo-picker button listener.
    static PHOTO_PICK_CLICK: RefCell<Option<Closure<dyn FnMut(Event)>>> = const { RefCell::new(None) };
    /// Hidden file-input change listener.
    static PHOTO_INPUT_CHANGE: RefCell<Option<Closure<dyn FnMut(Event)>>> =
        const { RefCell::new(None) };
    /// Delegated photo-open listener of the thread (survives row repaints).
    static PHOTO_CLICK: RefCell<Option<Closure<dyn FnMut(Event)>>> = const { RefCell::new(None) };
    /// A photo is being encoded, encrypted and sent; the picker stays disabled.
    static PHOTO_SEND_INFLIGHT: Cell<bool> = const { Cell::new(false) };
    /// Decrypted photo assets of the open thread, bounded; object URLs are
    /// revoked when the thread is dropped or locked.
    static PHOTO_MEDIA: RefCell<Vec<PhotoMedia>> = const { RefCell::new(Vec::new()) };
    /// Photos staged in the composer, encoded and previewed; cleared on send,
    /// lock and conversation switch.
    static STAGED_PHOTOS: RefCell<Vec<StagedPhoto>> = const { RefCell::new(Vec::new()) };
    /// Picked files are being decoded into staged previews.
    static PHOTO_STAGE_INFLIGHT: Cell<bool> = const { Cell::new(false) };
    /// Delegated remove listener of the staged photo list.
    static PHOTO_STAGE_CLICK: RefCell<Option<Closure<dyn FnMut(Event)>>> =
        const { RefCell::new(None) };
    /// Send-staged-photos listener.
    static PHOTO_STAGE_SEND: RefCell<Option<Closure<dyn FnMut(Event)>>> =
        const { RefCell::new(None) };
    /// Clear-staged-photos listener.
    static PHOTO_STAGE_CLEAR: RefCell<Option<Closure<dyn FnMut(Event)>>> =
        const { RefCell::new(None) };
    /// Composer video-picker button listener.
    static VIDEO_PICK_CLICK: RefCell<Option<Closure<dyn FnMut(Event)>>> = const { RefCell::new(None) };
    /// Hidden video file-input change listener.
    static VIDEO_INPUT_CHANGE: RefCell<Option<Closure<dyn FnMut(Event)>>> =
        const { RefCell::new(None) };
    /// Delegated video-open listener of the thread (survives row repaints).
    static VIDEO_CLICK: RefCell<Option<Closure<dyn FnMut(Event)>>> = const { RefCell::new(None) };
    /// A video is being probed, re-encoded, encrypted and sent; the picker
    /// stays disabled.
    static VIDEO_SEND_INFLIGHT: Cell<bool> = const { Cell::new(false) };
    /// Decrypted video assets of the open thread, bounded; object URLs are
    /// revoked when the thread is dropped or locked.
    static VIDEO_MEDIA: RefCell<Vec<VideoMedia>> = const { RefCell::new(Vec::new()) };
}

type PeerListener = RefCell<Option<Closure<dyn FnMut(MessageEvent)>>>;

/// One in-flight recording. The recorder callbacks capture their own clones;
/// this struct only keeps them alive and exposes the handles the stop/cancel
/// controls need.
struct Recording {
    recorder: MediaRecorder,
    _data_callback: Option<Closure<dyn FnMut(BlobEvent)>>,
    _stop_callback: Option<Closure<dyn FnMut(Event)>>,
    cancel: Rc<Cell<bool>>,
}

/// Audio graph of the live recording meter; the bars are painted by the
/// interval closure this struct keeps alive.
struct RecordingMeter {
    context: AudioContext,
    _source: MediaStreamAudioSourceNode,
    _analyser: AnalyserNode,
    _callback: Closure<dyn FnMut()>,
    timer: i32,
}

/// One decrypted voice asset of the open thread.
struct VoiceMedia {
    asset_uuid: String,
    object_url: String,
    audio: HtmlAudioElement,
    _ended: Option<Closure<dyn FnMut(Event)>>,
    _playing: Option<Closure<dyn FnMut(Event)>>,
    _paused: Option<Closure<dyn FnMut(Event)>>,
}

/// Bound of the decrypted voice cache; the oldest asset is revoked first.
const VOICE_MEDIA_CACHE: usize = 8;

/// One decrypted photo asset of the open thread.
struct PhotoMedia {
    asset_uuid: String,
    object_url: String,
}

/// One photo staged in the composer before its collage is sent.
///
/// The blob is the re-encoded JPEG (metadata stripped, bounded edge); the
/// object URL paints the preview and is revoked when the photo leaves the
/// stage.
struct StagedPhoto {
    blob: Blob,
    object_url: String,
}

/// One uploaded photo of a collage, ready for the wire.
struct UploadedPhoto {
    asset_uuid: String,
    key_base64_url: String,
    nonce_base64_url: String,
}

/// Bound of the decrypted photo cache; the oldest asset is revoked first and
/// its bubble returns to the “open photo” state.
const PHOTO_MEDIA_CACHE: usize = 8;

/// One decrypted video asset of the open thread.
struct VideoMedia {
    asset_uuid: String,
    object_url: String,
}

/// Bound of the decrypted video cache; the oldest asset is revoked first and
/// its bubble returns to the "open video" state.
const VIDEO_MEDIA_CACHE: usize = 4;

#[derive(Clone)]
pub(crate) struct ShellPeer {
    pub(crate) origin: String,
    window: Window,
    exchange_url: String,
    unread_url: String,
}

/// One live bridge session as other surfaces of this entry see it: the shell
/// origin, the bridge token and the account id. A surface that outlives a single
/// resolve (the device registry panel) reads it on every request instead of
/// keeping its own copy of the token.
pub(crate) struct BridgeSnapshot {
    pub(crate) origin: String,
    pub(crate) token: String,
    pub(crate) owner: String,
}

pub(crate) fn bridge_snapshot() -> Option<BridgeSnapshot> {
    let origin = SHELL.with(|slot| slot.borrow().as_ref().map(|peer| peer.origin.clone()))?;
    let token = TOKEN.with(|slot| slot.borrow().clone())?;
    let owner = IDENTITY.with(|slot| slot.borrow().clone())?;
    Some(BridgeSnapshot {
        origin,
        token,
        owner,
    })
}

/// Short-lived duplicate of the open material for one device-registry request.
///
/// The panel must not keep a second long-lived copy of the keys, so it asks for
/// this duplicate per approve and drops it with the request.
pub(crate) fn device_panel_material() -> Option<FscpLocalMaterial> {
    FSCP.with(|slot| {
        slot.borrow().as_ref().map(|material| {
            material
                .with_device_uuid_from_server(material.device_uuid_from_server().map(str::to_owned))
        })
    })
}

/// Whether the open material carries the server device id the approve signature needs.
pub(crate) fn device_panel_can_approve() -> bool {
    FSCP.with(|slot| {
        slot.borrow().as_ref().is_some_and(|material| {
            material
                .device_uuid_from_server()
                .is_some_and(|id| !id.trim().is_empty())
        })
    })
}

/// Swaps the open material after a profile rewrite (device-identity conversion).
///
/// A lock or logout that raced the write cleared the slot first; the converted profile is then
/// already on disk and the next resolve opens it, so a closed slot stays closed here.
pub(crate) fn replace_open_material(material: FscpLocalMaterial) {
    FSCP.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_some() {
            *slot = Some(material);
        }
    });
}

/// Localized labels the SSR page hands to the entry as `data-flora-label-*`.
struct ChatLabels {
    locked_preview: String,
    attachment: String,
    sender_me: String,
    sender_them: String,
    unlocking: String,
    unlock_ready: String,
    unlock_needs: String,
    unlock_backup_unreadable: String,
    unlock_no_backup: String,
    unlock_idle: String,
    unlock_unavailable: String,
    unlock_error: String,
    composer_empty: String,
    composer_error: String,
    composer_peer_no_keys: String,
    voice_preview: String,
    voice_recording: String,
    voice_play: String,
    voice_pause: String,
    voice_sending: String,
    voice_denied: String,
    voice_unsupported: String,
    voice_too_long: String,
    voice_unavailable: String,
    photo_preview: String,
    photo_load: String,
    photo_too_large: String,
    photo_unsupported: String,
    photo_unavailable: String,
    photo_send: String,
    photo_send_many: String,
    photo_remove: String,
    photo_limit: String,
    photo_load_item: String,
    photo_preview_item: String,
    video_preview: String,
    video_load: String,
    video_too_large: String,
    video_too_long: String,
    video_unsupported: String,
    video_unavailable: String,
    share: String,
    share_title: String,
    share_working: String,
    share_saved: String,
    share_error: String,
    status_online: String,
    status_offline: String,
}

impl ChatLabels {
    fn from_main(document: &Document) -> Self {
        Self {
            locked_preview: config_attr(document, view::LABEL_LOCKED_PREVIEW_ATTR),
            attachment: config_attr(document, view::LABEL_ATTACHMENT_ATTR),
            sender_me: config_attr(document, view::LABEL_SENDER_ME_ATTR),
            sender_them: config_attr(document, view::LABEL_SENDER_THEM_ATTR),
            unlocking: config_attr(document, view::LABEL_UNLOCKING_ATTR),
            unlock_ready: config_attr(document, view::LABEL_UNLOCK_READY_ATTR),
            unlock_needs: config_attr(document, view::LABEL_UNLOCK_NEEDS_ATTR),
            unlock_backup_unreadable: config_attr(
                document,
                view::LABEL_UNLOCK_BACKUP_UNREADABLE_ATTR,
            ),
            unlock_no_backup: config_attr(document, view::LABEL_UNLOCK_NO_BACKUP_ATTR),
            unlock_idle: config_attr(document, view::LABEL_UNLOCK_IDLE_ATTR),
            unlock_unavailable: config_attr(document, view::LABEL_UNLOCK_UNAVAILABLE_ATTR),
            unlock_error: config_attr(document, view::LABEL_UNLOCK_ERROR_ATTR),
            composer_empty: config_attr(document, view::LABEL_COMPOSER_EMPTY_ATTR),
            composer_error: config_attr(document, view::LABEL_COMPOSER_ERROR_ATTR),
            composer_peer_no_keys: config_attr(document, view::LABEL_COMPOSER_PEER_NO_KEYS_ATTR),
            voice_preview: config_attr(document, view::LABEL_VOICE_PREVIEW_ATTR),
            voice_recording: config_attr(document, view::LABEL_VOICE_RECORDING_ATTR),
            voice_play: config_attr(document, view::LABEL_VOICE_PLAY_ATTR),
            voice_pause: config_attr(document, view::LABEL_VOICE_PAUSE_ATTR),
            voice_sending: config_attr(document, view::LABEL_VOICE_SENDING_ATTR),
            voice_denied: config_attr(document, view::LABEL_VOICE_DENIED_ATTR),
            voice_unsupported: config_attr(document, view::LABEL_VOICE_UNSUPPORTED_ATTR),
            voice_too_long: config_attr(document, view::LABEL_VOICE_TOO_LONG_ATTR),
            voice_unavailable: config_attr(document, view::LABEL_VOICE_UNAVAILABLE_ATTR),
            photo_preview: config_attr(document, view::LABEL_PHOTO_PREVIEW_ATTR),
            photo_load: config_attr(document, view::LABEL_PHOTO_LOAD_ATTR),
            photo_too_large: config_attr(document, view::LABEL_PHOTO_TOO_LARGE_ATTR),
            photo_unsupported: config_attr(document, view::LABEL_PHOTO_UNSUPPORTED_ATTR),
            photo_unavailable: config_attr(document, view::LABEL_PHOTO_UNAVAILABLE_ATTR),
            photo_send: config_attr(document, view::LABEL_PHOTO_SEND_ATTR),
            photo_send_many: config_attr(document, view::LABEL_PHOTO_SEND_MANY_ATTR),
            photo_remove: config_attr(document, view::LABEL_PHOTO_REMOVE_ATTR),
            photo_limit: config_attr(document, view::LABEL_PHOTO_LIMIT_ATTR),
            photo_load_item: config_attr(document, view::LABEL_PHOTO_LOAD_ITEM_ATTR),
            photo_preview_item: config_attr(document, view::LABEL_PHOTO_PREVIEW_ITEM_ATTR),
            video_preview: config_attr(document, view::LABEL_VIDEO_PREVIEW_ATTR),
            video_load: config_attr(document, view::LABEL_VIDEO_LOAD_ATTR),
            video_too_large: config_attr(document, view::LABEL_VIDEO_TOO_LARGE_ATTR),
            video_too_long: config_attr(document, view::LABEL_VIDEO_TOO_LONG_ATTR),
            video_unsupported: config_attr(document, view::LABEL_VIDEO_UNSUPPORTED_ATTR),
            video_unavailable: config_attr(document, view::LABEL_VIDEO_UNAVAILABLE_ATTR),
            share: config_attr(document, view::LABEL_SHARE_ATTR),
            share_title: config_attr(document, view::LABEL_SHARE_TITLE_ATTR),
            share_working: config_attr(document, view::LABEL_SHARE_WORKING_ATTR),
            share_saved: config_attr(document, view::LABEL_SHARE_SAVED_ATTR),
            share_error: config_attr(document, view::LABEL_SHARE_ERROR_ATTR),
            status_online: config_attr(document, view::LABEL_STATUS_ONLINE_ATTR),
            status_offline: config_attr(document, view::LABEL_STATUS_OFFLINE_ATTR),
        }
    }

    /// Labels the share card reuses from the thread and unlock chrome.
    fn share_labels(&self) -> crate::web_share::ShareLabels {
        crate::web_share::ShareLabels {
            working: self.share_working.clone(),
            saved: self.share_saved.clone(),
            error: self.share_error.clone(),
            photo: self.photo_preview.clone(),
            voice: self.voice_preview.clone(),
            video: self.video_preview.clone(),
            you: self.sender_me.clone(),
        }
    }
}

/// Debounce of a realtime repaint, milliseconds.
const REALTIME_REFRESH_DEBOUNCE_MS: i32 = 250;

fn install_panic_hook() {
    crate::web_common::install_panic_hook();
}

fn js_error(text: impl Into<JsValue>) -> JsValue {
    text.into()
}

#[wasm_bindgen]
pub fn entry_abi_version() -> u32 {
    crate::entry::ENTRY_ABI_VERSION
}

/// Boots the chat entry: installs the origin-bridge handshake.
#[wasm_bindgen]
pub fn start() -> Result<(), JsValue> {
    install_panic_hook();
    let window = web_sys::window().ok_or_else(|| js_error("no window"))?;
    let document = window.document().ok_or_else(|| js_error("no document"))?;
    let Some(main) = document.get_element_by_id(MAIN_ELEMENT_ID) else {
        return Err(js_error("flora-chat: no messaging root"));
    };
    let Some(shell_origin) = main.get_attribute(view::SHELL_ORIGIN_ATTR) else {
        set_state(&document, view::BRIDGE_ERROR);
        return Err(js_error("flora-chat: the page carries no shell origin"));
    };
    let exchange_url = bridge::exchange_url(&shell_origin).map_err(|e| js_error(e.to_string()))?;
    let unread_url = bridge::unread_url(&shell_origin).map_err(|e| js_error(e.to_string()))?;
    let Some(shell_window) = shell_window(&window) else {
        // A top-level chat tab has no shell to talk to; the status line already
        // says so and the page stays readable.
        set_state(&document, view::BRIDGE_ERROR);
        return Ok(());
    };
    let peer = ShellPeer {
        origin: shell_origin,
        window: shell_window,
        exchange_url,
        unread_url,
    };
    let listener = message_listener(peer.clone(), document.clone());
    window
        .add_event_listener_with_callback("message", listener.as_ref().unchecked_ref())
        .map_err(js_error)?;
    LISTENER.with(|slot| *slot.borrow_mut() = Some(listener));
    install_chat_listeners(&peer, &document);
    install_idle_listener(&document);
    set_chat_view(&document, view::CHAT_VIEW_LIST);
    SHELL.with(|slot| *slot.borrow_mut() = Some(peer.clone()));
    DEEP_LINK.with(|slot| {
        *slot.borrow_mut() = chat::parse_deep_link_query(&location_search(&document));
    });
    install_lifecycle_listener(&document);
    report(&peer, bridge::MESSAGE_READY);
    // The frame may start (and post `bridge:ready`) before the shell page has
    // installed its listener; one re-announcement closes that window.
    schedule(
        &peer,
        now().saturating_add(bridge::READY_RETRY_SECONDS),
        bridge::MESSAGE_READY,
        &READY_RETRY,
        &READY_CALLBACK,
    );
    Ok(())
}

/// Chat is SSR-only: there is no hydratable root.
#[wasm_bindgen]
pub fn hydrate() -> Result<(), JsValue> {
    Ok(())
}

/// Handles one Service Worker message (validated against the entry ABI).
#[wasm_bindgen]
pub fn on_sw_message(message: &str) -> Result<(), JsValue> {
    crate::entry::parse_sw_message(message)
        .map(|_| ())
        .map_err(|error| JsValue::from_str(&error.to_string()))
}

/// Handles one forwarded browser event name.
#[wasm_bindgen]
pub fn on_browser_event(event: &str) -> Result<(), JsValue> {
    crate::entry::parse_browser_event(event)
        .map(|_| ())
        .map_err(|error| JsValue::from_str(&error.to_string()))
}

/// The page may run in an iframe (primary topology) or a popup.
fn shell_window(window: &Window) -> Option<Window> {
    if let Ok(Some(parent)) = window.parent()
        && !same_window(&parent, window)
    {
        return Some(parent);
    }
    // `window.opener` is a cross-origin `WindowProxy`: `instanceof Window` is
    // false for it in Chromium, Firefox and WebKit, so the typed getter cannot
    // be used here. The value is a window by the HTML contract once it is an
    // object; it is only ever a message target (behind the shell-origin and
    // `event.source` checks), never a source of properties.
    if let Ok(opener) = window.opener()
        && opener.is_object()
    {
        let opener: Window = opener.unchecked_into();
        if !same_window(&opener, window) {
            return Some(opener);
        }
    }
    None
}

fn same_window(left: &Window, right: &Window) -> bool {
    js_sys::Object::is(left.as_ref(), right.as_ref())
}

fn message_listener(peer: ShellPeer, document: Document) -> Closure<dyn FnMut(MessageEvent)> {
    Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        let trusted = event
            .source()
            .is_some_and(|source| js_sys::Object::is(&source, peer.window.as_ref()));
        let Some(data) = event.data().as_string() else {
            return;
        };
        let Some(message) =
            bridge::accept_message(&event.origin(), trusted, &peer.origin, &data, now())
        else {
            return;
        };
        match message {
            bridge::RemoteMessage::Ticket {
                request, user_uuid, ..
            } => {
                adopt_identity(&document, user_uuid);
                spawn_exchange(peer.clone(), document.clone(), request);
            }
            bridge::RemoteMessage::Lock => {
                lock(&document, &peer);
            }
            bridge::RemoteMessage::Logout => {
                logout(&document, &peer);
            }
            // Renewal is chat → shell; a shell-originated renew carries no ticket.
            bridge::RemoteMessage::Renew => {}
        }
    })
}

/// Joins the same-origin lifecycle channel (`origin_bridge.md` §3).
///
/// A peer message can only shorten this surface: `profile-wiped` and
/// `session-ended` both drop keys, plaintext and the token, and acknowledge the
/// lock to this document's shell. The channel is a notification, not an
/// authority: every payload is validated against the closed shape and scoped to
/// the account before anything is dropped.
fn install_lifecycle_listener(document: &Document) {
    let Ok(channel) = BroadcastChannel::new(lifecycle::CHANNEL_NAME) else {
        return;
    };
    let document = document.clone();
    let closure = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        let Some(data) = event.data().as_string() else {
            return;
        };
        let Some(event) = lifecycle::accept(&data) else {
            return;
        };
        let owner = IDENTITY.with(|slot| slot.borrow().clone());
        if !lifecycle::applies(owner.as_deref(), &event) {
            return;
        }
        let Some(peer) = SHELL.with(|slot| slot.borrow().clone()) else {
            return;
        };
        lock_from_peer(&document, &peer, event.kind);
    });
    let _ = channel.add_event_listener_with_callback("message", closure.as_ref().unchecked_ref());
    CHANNEL.with(|slot| *slot.borrow_mut() = Some(channel));
    CHANNEL_LISTENER.with(|slot| *slot.borrow_mut() = Some(closure));
}

/// Announces one lifecycle event for the current account.
fn announce(kind: &str) {
    let owner = IDENTITY.with(|slot| slot.borrow().clone());
    announce_with(kind, owner.as_deref());
}

/// Announces one lifecycle event for an explicit owner (the logout clears the
/// account hint before the wipe completes).
fn announce_with(kind: &str, owner: Option<&str>) {
    let Some(payload) = lifecycle::encode(kind, owner) else {
        return;
    };
    CHANNEL.with(|slot| {
        if let Some(channel) = slot.borrow().as_ref() {
            let _ = channel.post_message(&JsValue::from_str(&payload));
        }
    });
}

fn spawn_exchange(peer: ShellPeer, document: Document, request: BridgeExchangeRequest) {
    spawn_local(async move {
        // A ticket may be the answer to a renewal; a definite rejection then
        // means the session is gone, not that one handshake failed.
        let renewal = TOKEN.with(|slot| slot.borrow().is_some());
        let exchange_revision = revision();
        let body = match bridge::exchange_body(&request) {
            Ok(body) => body,
            Err(_) => {
                fail(&peer, &document);
                return;
            }
        };
        let status_and_body = match exchange(&peer, &body).await {
            Ok(value) => value,
            Err(_) => {
                fail(&peer, &document);
                return;
            }
        };
        if renewal && matches!(status_and_body.0, 401 | 403) {
            end_session(&document, &peer);
            return;
        }
        let token = match bridge::parse_exchange(status_and_body.0, &status_and_body.1, now()) {
            Ok(token) => token,
            Err(_) => {
                fail(&peer, &document);
                return;
            }
        };
        // A lock or a peer event while the exchange was in flight ends this
        // session; a late token must not repaint the closed surface.
        if !same_revision(exchange_revision) {
            return;
        }
        TOKEN.with(|slot| *slot.borrow_mut() = Some(token.token.as_str().to_string()));
        bump_revision();
        let session_revision = revision();
        set_state(&document, view::BRIDGE_CONNECTED);
        set_status(&document, peer_label(&document, view::LABEL_CONNECTED_ATTR));
        // The token lifetime, not the ticket grant, drives renewal and expiry.
        schedule_renewal(&peer, token.exp);
        schedule_expiry(peer.clone(), document.clone(), token.exp);
        report(&peer, bridge::MESSAGE_CONNECTED);
        start_realtime(peer.clone(), document.clone());
        probe_unread(&peer, &document).await;
        // The data plane is readable without keys; the unlock then repaints the
        // already-loaded rows with decrypted text and enables the composer. An
        // idle-closed key lease stays closed until the user unlocks again.
        if !IDLE_LOCKED.get() {
            // A fresh bridge session asks the shell for the password proven at
            // sign-in, so a new browser restores the account key backup without
            // a second prompt (Android keeps the same short-lived handoff). A
            // renewal re-resolves the open material and needs no password.
            let password = if renewal {
                None
            } else {
                fetch_account_password(&peer, &token.token).await
            };
            if !same_revision(session_revision) {
                return;
            }
            spawn_unlock(peer.clone(), document.clone(), password);
        }
        load_conversations(&peer, &document, false).await;
        open_deep_link(&peer, &document);
    });
}

async fn exchange(peer: &ShellPeer, body: &str) -> Result<(u16, String), JsValue> {
    let window = web_sys::window().ok_or_else(|| js_error("no window"))?;
    let headers = Headers::new().map_err(js_error)?;
    headers
        .set("content-type", "application/json")
        .map_err(js_error)?;
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_mode(web_sys::RequestMode::Cors);
    init.set_credentials(web_sys::RequestCredentials::Omit);
    init.set_headers_headers(&headers);
    init.set_body(&JsValue::from_str(body));
    let request = Request::new_with_str_and_init(&peer.exchange_url, &init).map_err(js_error)?;
    let response = JsFuture::from(window.fetch_with_request(&request))
        .await
        .map_err(js_error)?
        .dyn_into::<Response>()
        .map_err(js_error)?;
    let status = response.status();
    let text = JsFuture::from(response.text().map_err(js_error)?)
        .await
        .map_err(js_error)?;
    Ok((status, text.as_string().unwrap_or_default()))
}

async fn probe_unread(peer: &ShellPeer, document: &Document) {
    let Some(token) = TOKEN.with(|slot| slot.borrow().clone()) else {
        return;
    };
    let revision = revision();
    match request("GET", &peer.unread_url, &token, None).await {
        Ok((status, body)) => {
            if status == 200 {
                if same_revision(revision)
                    && let Some(count) = bridge::parse_unread_count(&body)
                {
                    show_unread(document, count);
                }
            } else if same_revision(revision) {
                if matches!(status, 401 | 403) {
                    end_session(document, peer);
                } else {
                    fail(peer, document);
                }
            }
        }
        _ => {
            if same_revision(revision) {
                fail(peer, document);
            }
        }
    }
}

/// One fetch with the bridge token; status and text body, or a transport error.
pub(crate) async fn request(
    method: &str,
    url: &str,
    token: &str,
    body: Option<&str>,
) -> Result<(u16, String), ()> {
    let window = web_sys::window().ok_or(())?;
    let headers = Headers::new().map_err(|_| ())?;
    headers
        .set("authorization", &format!("Bearer {token}"))
        .map_err(|_| ())?;
    if body.is_some() {
        headers
            .set("content-type", "application/json")
            .map_err(|_| ())?;
    }
    let init = RequestInit::new();
    init.set_method(method);
    init.set_mode(web_sys::RequestMode::Cors);
    init.set_credentials(web_sys::RequestCredentials::Omit);
    init.set_headers_headers(&headers);
    if let Some(body) = body {
        init.set_body(&JsValue::from_str(body));
    }
    let request = Request::new_with_str_and_init(url, &init).map_err(|_| ())?;
    let response = JsFuture::from(window.fetch_with_request(&request))
        .await
        .map_err(|_| ())?
        .dyn_into::<Response>()
        .map_err(|_| ())?;
    let status = response.status();
    let text = JsFuture::from(response.text().map_err(|_| ())?)
        .await
        .map_err(|_| ())?;
    Ok((status, text.as_string().unwrap_or_default()))
}

/// Decryptor backed by the v2 wires already opened for the current page.
struct MapDecryptor<'a> {
    messages: &'a HashMap<String, chat::DecryptedMessage>,
}

impl MessageDecryptor for MapDecryptor<'_> {
    fn decrypt(&self, wire: &str) -> Option<chat::DecryptedMessage> {
        self.messages.get(wire).cloned()
    }
}

/// Decrypts the last-message wires of a conversation page with the v2 store.
async fn decrypt_conversations(
    peer: &ShellPeer,
    token: &str,
    page: &ConversationsPageDto,
) -> HashMap<String, chat::DecryptedMessage> {
    let wires: Vec<String> = page
        .items
        .iter()
        .filter_map(|item| item.last_message_encrypted_for_me.clone())
        .collect();
    if wires.is_empty() {
        return HashMap::new();
    }
    chat_v2::decrypt_preview(&peer.origin, token, wires).await
}

/// Decrypts the message wires of one thread page with the v2 store; the
/// expected sender of a row is the viewer for own messages and the peer
/// of the open conversation for incoming ones.
async fn decrypt_thread_page(
    peer: &ShellPeer,
    token: &str,
    page: &MessagesPageDto,
    other_peer: Option<&str>,
) -> HashMap<String, chat::DecryptedMessage> {
    let viewer = IDENTITY.with(|slot| slot.borrow().clone());
    let mut items = Vec::new();
    for item in &page.items {
        let Some(wire) = item.encrypted_for_me.clone() else {
            continue;
        };
        let expected = if item.is_from_me {
            viewer.clone()
        } else {
            other_peer.map(str::to_owned)
        };
        let Some(expected) = expected else {
            continue;
        };
        items.push((wire, expected));
    }
    if items.is_empty() {
        return HashMap::new();
    }
    chat_v2::decrypt_thread(&peer.origin, token, items).await
}

/// Takes the shell-provided account hint from a ticket message.
///
/// A changed account drops the open material: keys of the previous account must
/// never leak into the next session. The sealed slot itself is not wiped here
/// (it stays fail-closed on a cross-account read); `bridge:logout` clears it.
fn adopt_identity(document: &Document, user_uuid: Option<String>) {
    let Some(user_uuid) = user_uuid else {
        return;
    };
    let changed = IDENTITY.with(|slot| {
        let mut current = slot.borrow_mut();
        if current.as_deref() == Some(user_uuid.as_str()) {
            return false;
        }
        let changed = current.is_some();
        *current = Some(user_uuid);
        changed
    });
    if changed {
        // A different account never inherits the previous one's open keys,
        // decrypted media or an in-flight take.
        stop_voice_recording(true);
        clear_voice_media();
        clear_photos();
        clear_videos();
        clear_staged_photos();
        crate::chat_recovery::clear(document);
        chat_v2::forget_runtime();
    }
}

/// Origin namespace of the sealed FSCP profile (`messaging.<host>.v1`).
pub(crate) fn messaging_profile_id(shell_origin: &str) -> String {
    let host = shell_origin
        .split_once("://")
        .map_or(shell_origin, |(_, rest)| rest);
    format!(
        "messaging.{}.v1",
        host.trim_end_matches('/').to_ascii_lowercase()
    )
}

/// Asks the shell for the account password proven at sign-in.
///
/// The shell keeps it in process memory for a short TTL and returns it only to
/// this messaging origin behind a live bridge token. `None` covers "nothing
/// waiting" (expired, logged out or a session restored from a cookie) and the
/// resolve then stays quiet instead of opening a dialog.
async fn fetch_account_password(peer: &ShellPeer, token: &str) -> Option<String> {
    let url = chat_api::account_password_url(&peer.origin).ok()?;
    let (status, body) = request("POST", &url, token, None).await.ok()?;
    if status != 200 {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(&body).ok()?;
    let password = value.get("password")?.as_str()?;
    (!password.is_empty()).then(|| password.to_string())
}

/// Resolves the account's FSCP material, restoring it from the password backup
/// when the resolve asks for one.
///
/// A missing or rejected password opens the unlock dialog in every case: the
/// user asked to read the chat and the form is the only way to restore the
/// backup on this browser (Android opens the same password prompt).
fn spawn_unlock(peer: ShellPeer, document: Document, password: Option<String>) {
    if UNLOCK_INFLIGHT.replace(true) {
        return;
    }
    // A manual unlock (or the automatic resolve of a fresh bridge session) ends
    // the idle-closed lease; a renewal ticket never reaches this path while the
    // lease holds.
    IDLE_LOCKED.set(false);
    let labels = ChatLabels::from_main(&document);
    let Some(owner) = IDENTITY.with(|slot| slot.borrow().clone()) else {
        UNLOCK_INFLIGHT.set(false);
        set_unlock_state(
            &document,
            view::UNLOCK_UNAVAILABLE,
            &labels.unlock_unavailable,
            false,
            None,
            false,
        );
        return;
    };
    let Some(token) = TOKEN.with(|slot| slot.borrow().clone()) else {
        UNLOCK_INFLIGHT.set(false);
        return;
    };
    set_unlock_state(
        &document,
        view::UNLOCK_WORKING,
        &labels.unlocking,
        false,
        None,
        false,
    );
    let revision = revision();
    spawn_local(async move {
        let mut password = password;
        let outcome = chat_v2::unlock(&peer.origin, &token, &owner, password.as_deref()).await;
        if let Some(secret) = password.as_mut() {
            secret.zeroize();
        }
        UNLOCK_INFLIGHT.set(false);
        if !same_revision(revision) {
            return;
        }
        apply_unlock_outcome(&document, &labels, outcome);
    });
}

fn apply_unlock_outcome(document: &Document, labels: &ChatLabels, outcome: chat_v2::V2Unlock) {
    // Renewal re-resolves the same material; it must not restart the idle clock,
    // otherwise a bridge that renews every few minutes would never idle-lock.
    let keys_were_open = chat_v2::has_session();
    match outcome {
        chat_v2::V2Unlock::Ready(_session) => {
            crate::chat_recovery::clear(document);
            set_unlock_state(
                document,
                view::UNLOCK_READY,
                &labels.unlock_ready,
                false,
                None,
                true,
            );
            if !keys_were_open {
                schedule_idle(document);
            }
            reload_open_conversation(document);
        }
        chat_v2::V2Unlock::NeedsPassword => {
            // No usable password came with the sign-in (the handoff expired,
            // the session was restored from a cookie, or it was registered
            // without one): ask for the account password once.
            show_password_unlock(document);
        }
        chat_v2::V2Unlock::BackupUnreadable => {
            // A v2 backup that does not open is not a wrong account password
            // (Android `backup_unreadable`): the record may be sealed with an
            // older passphrase or the password changed since. Keep the form
            // retryable so the previous passphrase can be typed.
            set_unlock_state(
                document,
                view::UNLOCK_BACKUP_UNREADABLE,
                &labels.unlock_needs,
                true,
                Some(&labels.unlock_backup_unreadable),
                false,
            );
        }
        chat_v2::V2Unlock::NoBackup => {
            crate::chat_recovery::clear(document);
            set_unlock_state(
                document,
                view::UNLOCK_NO_BACKUP,
                &labels.unlock_no_backup,
                false,
                None,
                false,
            );
        }
        chat_v2::V2Unlock::Pending => {
            crate::chat_recovery::clear(document);
            set_unlock_state(
                document,
                view::UNLOCK_PENDING,
                &labels.unlock_needs,
                false,
                None,
                false,
            );
        }
        chat_v2::V2Unlock::RecoveryRequired
        | chat_v2::V2Unlock::Wait
        | chat_v2::V2Unlock::Frozen
        | chat_v2::V2Unlock::Unavailable => quiet_unavailable(document, labels),
        chat_v2::V2Unlock::Failed => {
            crate::chat_recovery::clear(document);
            set_unlock_state(
                document,
                view::UNLOCK_ERROR,
                &labels.unlock_error,
                false,
                None,
                false,
            );
        }
    }
}

/// Leaves the chat readable without a modal: undecrypted rows keep the locked
/// label instead of covering the surface.
fn quiet_unavailable(document: &Document, labels: &ChatLabels) {
    crate::chat_recovery::clear(document);
    set_unlock_state(
        document,
        view::UNLOCK_UNAVAILABLE,
        &labels.unlock_unavailable,
        false,
        None,
        false,
    );
}

/// The v2 profile does not offer the v1 trusted-device recovery; the module is
/// kept for the pending-approval panel contract and this hook only resets it.
pub(crate) fn open_recovered_material(document: &Document, _material: FscpLocalMaterial) {
    crate::chat_recovery::clear(document);
}

/// Applies one unlock phase to the document and the unlock panel.
pub(crate) fn set_unlock_state(
    document: &Document,
    state: &str,
    status: &str,
    form: bool,
    error: Option<&str>,
    composer: bool,
) {
    if let Some(root) = document.document_element() {
        let _ = root.set_attribute(view::UNLOCK_STATE_ATTR, state);
    }
    // Mirrors the overlay display list in `render.rs`: only the manual unlock
    // form and trusted-device recovery cover the chat.
    let modal_open = matches!(
        state,
        view::UNLOCK_NEEDS_PASSWORD
            | view::UNLOCK_BACKUP_UNREADABLE
            | view::UNLOCK_RECOVERY
            | view::UNLOCK_RECOVERING
            | view::UNLOCK_PENDING
            | view::UNLOCK_IDLE
    );
    report_modal(modal_open);
    set_text(document, view::UNLOCK_STATUS_ID, status);
    toggle_hidden(document, view::UNLOCK_FORM_ID, !form);
    toggle_hidden(document, view::UNLOCK_ERROR_ID, error.is_none());
    if let Some(error) = error {
        set_text(document, view::UNLOCK_ERROR_ID, error);
    }
    toggle_hidden(document, view::LOCKED_ID, composer);
    toggle_hidden(document, view::COMPOSER_ID, !composer);
    if composer {
        reveal_voice_control(document);
        reveal_photo_control(document);
        reveal_video_control(document);
    } else {
        cancel_voice_recording(document);
    }
    if !composer {
        set_text(document, view::COMPOSER_ERROR_ID, "");
        toggle_hidden(document, view::COMPOSER_ERROR_ID, true);
    }
}

/// Re-renders the list and the selected thread with the current decryptor.
///
/// Called right after an unlock: the data is already loaded, only the row text
/// changes (decrypted previews/messages).
fn reload_open_conversation(document: &Document) {
    let Some(peer) = SHELL.with(|slot| slot.borrow().clone()) else {
        return;
    };
    let document = document.clone();
    spawn_local(async move {
        load_conversations(&peer, &document, false).await;
        if let Some(conversation) = SELECTED.with(|slot| slot.borrow().clone()) {
            let labels = ChatLabels::from_main(&document);
            load_thread(&peer, &document, &conversation, &labels, false).await;
        }
    });
}

/// Loads the conversation list and paints it; a data failure keeps the bridge
/// alive and offers a retry, while a rejected token locks the surface.
///
/// `idle_guard` marks the repaint started by the idle lease: it must not paint
/// once the user has started a new unlock (`IDLE_LOCKED` cleared).
async fn load_conversations(peer: &ShellPeer, document: &Document, idle_guard: bool) {
    let Some(token) = TOKEN.with(|slot| slot.borrow().clone()) else {
        return;
    };
    let revision = revision();
    match fetch_conversations_page(peer, &token, None).await {
        Ok(page) => {
            if !same_revision(revision) {
                return;
            }
            if idle_guard && !IDLE_LOCKED.get() {
                return;
            }
            let opened = decrypt_conversations(peer, &token, &page).await;
            if !same_revision(revision) {
                return;
            }
            if idle_guard && !IDLE_LOCKED.get() {
                return;
            }
            let labels = ChatLabels::from_main(document);
            let decryptor = MapDecryptor { messages: &opened };
            let fresh = chat::conversation_rows(
                &page,
                &labels.locked_preview,
                &labels.attachment,
                &labels.voice_preview,
                &labels.photo_preview,
                &labels.video_preview,
                Some(&decryptor),
            );
            // A refresh after a second page was opened must keep the older rows:
            // otherwise the read marker or a renewal would collapse the list.
            let rows = if CONVERSATIONS_PAGED.get() {
                let previous = CONVERSATIONS_ROWS.with(|slot| slot.borrow().clone());
                chat::merge_conversation_rows(fresh, &previous)
            } else {
                fresh
            };
            let cursor = chat::conversations_next_cursor(&page).map(str::to_owned);
            CONVERSATIONS_ROWS.with(|slot| *slot.borrow_mut() = rows.clone());
            CONVERSATIONS_CURSOR.with(|slot| *slot.borrow_mut() = cursor.clone());
            render_conversations(document, &rows, &labels);
            set_more_visible(document, view::CONVERSATIONS_MORE_ID, cursor.is_some());
            if let Some(selected) = SELECTED.with(|slot| slot.borrow().clone()) {
                refresh_peer_header_from_rows(document, &selected);
            }
            hide_chat_error(document);
        }
        Err(error) => {
            if !same_revision(revision) {
                return;
            }
            if idle_guard && !IDLE_LOCKED.get() {
                return;
            }
            if error == ChatError::Unauthorized {
                end_session(document, peer);
            } else {
                show_chat_error(document);
            }
        }
    }
}

async fn fetch_conversations_page(
    peer: &ShellPeer,
    token: &str,
    cursor: Option<&str>,
) -> Result<ConversationsPageDto, ChatError> {
    let url = chat::conversations_url_with_cursor(&peer.origin, cursor)?;
    match request("GET", &url, token, None).await {
        Ok((status, body)) => chat::parse_conversations(status, &body),
        Err(()) => Err(ChatError::Unavailable),
    }
}

async fn fetch_messages_page(
    peer: &ShellPeer,
    token: &str,
    conversation_uuid: &str,
    other_user_uuid: Option<&str>,
    cursor: Option<&str>,
) -> Result<MessagesPageDto, ChatError> {
    let url =
        chat::messages_url_with_peer(&peer.origin, conversation_uuid, other_user_uuid, cursor)?;
    match request("GET", &url, token, None).await {
        Ok((status, body)) => chat::parse_messages(status, &body),
        Err(()) => Err(ChatError::Unavailable),
    }
}

/// Appends the next conversation page. One request at a time; a row the server
/// repeats is not painted twice.
fn request_more_conversations(peer: ShellPeer, document: Document) {
    if LIST_MORE_INFLIGHT.replace(true) {
        return;
    }
    let Some(token) = TOKEN.with(|slot| slot.borrow().clone()) else {
        LIST_MORE_INFLIGHT.set(false);
        return;
    };
    let Some(cursor) = CONVERSATIONS_CURSOR.with(|slot| slot.borrow().clone()) else {
        LIST_MORE_INFLIGHT.set(false);
        return;
    };
    let revision = revision();
    set_more_busy(&document, view::CONVERSATIONS_MORE_ID, true);
    spawn_local(async move {
        let outcome = fetch_conversations_page(&peer, &token, Some(&cursor)).await;
        LIST_MORE_INFLIGHT.set(false);
        if !same_revision(revision) {
            set_more_busy(&document, view::CONVERSATIONS_MORE_ID, false);
            return;
        }
        set_more_busy(&document, view::CONVERSATIONS_MORE_ID, false);
        match outcome {
            Ok(page) => {
                let opened = decrypt_conversations(&peer, &token, &page).await;
                if !same_revision(revision) {
                    return;
                }
                let labels = ChatLabels::from_main(&document);
                let decryptor = MapDecryptor { messages: &opened };
                let fresh = chat::conversation_rows(
                    &page,
                    &labels.locked_preview,
                    &labels.attachment,
                    &labels.voice_preview,
                    &labels.photo_preview,
                    &labels.video_preview,
                    Some(&decryptor),
                );
                let rows = CONVERSATIONS_ROWS.with(|slot| {
                    let mut rows = slot.borrow_mut();
                    for row in fresh {
                        if !rows
                            .iter()
                            .any(|candidate| candidate.conversation_uuid == row.conversation_uuid)
                        {
                            rows.push(row);
                        }
                    }
                    rows.clone()
                });
                let cursor = chat::conversations_next_cursor(&page).map(str::to_owned);
                CONVERSATIONS_PAGED.set(true);
                CONVERSATIONS_CURSOR.with(|slot| *slot.borrow_mut() = cursor.clone());
                render_conversations(&document, &rows, &labels);
                set_more_visible(&document, view::CONVERSATIONS_MORE_ID, cursor.is_some());
                if let Some(selected) = SELECTED.with(|slot| slot.borrow().clone()) {
                    refresh_peer_header_from_rows(&document, &selected);
                }
                hide_chat_error(&document);
            }
            Err(ChatError::Unauthorized) => end_session(&document, &peer),
            Err(_) => show_chat_error(&document),
        }
    });
}

/// Prepends the next older page of the open thread; one request at a time.
fn request_older_messages(peer: ShellPeer, document: Document) {
    if THREAD_MORE_INFLIGHT.replace(true) {
        return;
    }
    let Some(conversation) = SELECTED.with(|slot| slot.borrow().clone()) else {
        THREAD_MORE_INFLIGHT.set(false);
        return;
    };
    let Some(cursor) = THREAD_CURSOR.with(|slot| slot.borrow().clone()) else {
        THREAD_MORE_INFLIGHT.set(false);
        return;
    };
    let Some(token) = TOKEN.with(|slot| slot.borrow().clone()) else {
        THREAD_MORE_INFLIGHT.set(false);
        return;
    };
    let revision = revision();
    let labels = ChatLabels::from_main(&document);
    set_more_busy(&document, view::THREAD_MORE_ID, true);
    spawn_local(async move {
        let other_peer = SELECTED_PEER.with(|slot| slot.borrow().clone());
        let outcome = fetch_messages_page(
            &peer,
            &token,
            &conversation,
            other_peer.as_deref(),
            Some(&cursor),
        )
        .await;
        THREAD_MORE_INFLIGHT.set(false);
        if !same_revision(revision) || !selection_is(&conversation) {
            set_more_busy(&document, view::THREAD_MORE_ID, false);
            return;
        }
        set_more_busy(&document, view::THREAD_MORE_ID, false);
        match outcome {
            Ok(page) => {
                let opened = decrypt_thread_page(&peer, &token, &page, other_peer.as_deref()).await;
                if !same_revision(revision) || !selection_is(&conversation) {
                    return;
                }
                let decryptor = MapDecryptor { messages: &opened };
                let older = chat::message_rows(
                    &page,
                    &labels.locked_preview,
                    &labels.attachment,
                    &labels.voice_preview,
                    &labels.photo_preview,
                    &labels.video_preview,
                    Some(&decryptor),
                );
                let rows = THREAD_ROWS.with(|slot| {
                    let mut rows = slot.borrow_mut();
                    let mut merged = older;
                    merged.append(&mut rows);
                    *rows = merged;
                    rows.clone()
                });
                let cursor = chat::messages_next_cursor(&page).map(str::to_owned);
                THREAD_CURSOR.with(|slot| *slot.borrow_mut() = cursor.clone());
                THREAD_PAGED.set(true);
                render_thread(&document, &rows, &labels, true);
                set_more_visible(&document, view::THREAD_MORE_ID, cursor.is_some());
                hide_chat_error(&document);
            }
            Err(ChatError::Unauthorized) => end_session(&document, &peer),
            Err(_) => show_chat_error(&document),
        }
    });
}

/// Opens one conversation: thread first, then the read marker and a fresh list.
async fn load_thread(
    peer: &ShellPeer,
    document: &Document,
    conversation_uuid: &str,
    labels: &ChatLabels,
    idle_guard: bool,
) {
    let Some(token) = TOKEN.with(|slot| slot.borrow().clone()) else {
        return;
    };
    let revision = revision();
    let other_peer = SELECTED_PEER.with(|slot| slot.borrow().clone());
    let page =
        match fetch_messages_page(peer, &token, conversation_uuid, other_peer.as_deref(), None)
            .await
        {
            Ok(page) => {
                if !same_revision(revision) || !selection_is(conversation_uuid) {
                    return;
                }
                if idle_guard && !IDLE_LOCKED.get() {
                    return;
                }
                page
            }
            Err(error) => {
                if !same_revision(revision) || !selection_is(conversation_uuid) {
                    return;
                }
                if idle_guard && !IDLE_LOCKED.get() {
                    return;
                }
                if error == ChatError::Unauthorized {
                    end_session(document, peer);
                } else {
                    show_chat_error(document);
                }
                return;
            }
        };
    let opened = decrypt_thread_page(peer, &token, &page, other_peer.as_deref()).await;
    if !same_revision(revision) || !selection_is(conversation_uuid) {
        return;
    }
    if idle_guard && !IDLE_LOCKED.get() {
        return;
    }
    let decryptor = MapDecryptor { messages: &opened };
    let fresh = chat::message_rows(
        &page,
        &labels.locked_preview,
        &labels.attachment,
        &labels.voice_preview,
        &labels.photo_preview,
        &labels.video_preview,
        Some(&decryptor),
    );
    // A live refresh (or a send) must not drop the older pages the user already
    // opened: the first page is merged into the painted rows.
    let rows = THREAD_ROWS.with(|slot| chat::merge_thread_rows(fresh, &slot.borrow().clone()));
    let next = chat::messages_next_cursor(&page).map(str::to_owned);
    // Once an older page is loaded, its cursor is the one that continues the
    // thread; page one must not reset it and repeat the same page.
    let cursor = if THREAD_PAGED.get() {
        THREAD_CURSOR.with(|slot| slot.borrow().clone())
    } else {
        next
    };
    THREAD_ROWS.with(|slot| *slot.borrow_mut() = rows.clone());
    THREAD_CURSOR.with(|slot| *slot.borrow_mut() = cursor.clone());
    render_thread(document, &rows, labels, false);
    set_more_visible(document, view::THREAD_MORE_ID, cursor.is_some());
    hide_chat_error(document);

    if !selection_is(conversation_uuid) {
        return;
    }
    let other_peer = SELECTED_PEER.with(|slot| slot.borrow().clone());
    if let Ok(url) =
        chat::read_url_with_peer(&peer.origin, conversation_uuid, other_peer.as_deref())
    {
        match request("POST", &url, &token, None).await {
            Ok((status, _)) if status == 200 || status == 204 => {}
            Ok((401, _)) | Ok((403, _)) => {
                end_session(document, peer);
                return;
            }
            // The marker is best effort: a read failure must not hide the thread.
            _ => {}
        }
    }
    if !same_revision(revision) {
        return;
    }
    if idle_guard && !IDLE_LOCKED.get() {
        return;
    }
    load_conversations(peer, document, idle_guard).await;
    probe_unread(peer, document).await;
}

fn install_chat_listeners(peer: &ShellPeer, document: &Document) {
    if let Some(list) = document.get_element_by_id(view::CONVERSATIONS_ID) {
        let peer = peer.clone();
        let document = document.clone();
        let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            let Some(target) = event.target() else {
                return;
            };
            let Ok(target) = target.dyn_into::<Element>() else {
                return;
            };
            let Ok(Some(button)) = target.closest("[data-conversation]") else {
                return;
            };
            let Some(uuid) = button.get_attribute("data-conversation") else {
                return;
            };
            if !chat::is_uuid(&uuid) {
                return;
            }
            let name = button
                .get_attribute("data-conversation-name")
                .unwrap_or_default();
            let handle = button
                .get_attribute("data-conversation-handle")
                .unwrap_or_default();
            let peer_uuid = button
                .get_attribute("data-conversation-peer")
                .unwrap_or_default();
            select_conversation(
                peer.clone(),
                document.clone(),
                uuid,
                name,
                handle,
                peer_uuid,
            );
        });
        let _ = list.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        LIST_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    if let Some(retry) = document.get_element_by_id(view::CHAT_RETRY_ID) {
        let peer = peer.clone();
        let document = document.clone();
        let closure = Closure::<dyn FnMut()>::new(move || {
            hide_chat_error(&document);
            let peer = peer.clone();
            let document = document.clone();
            spawn_local(async move {
                load_conversations(&peer, &document, false).await;
            });
        });
        let _ = retry.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        RETRY_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    if let Some(more) = document.get_element_by_id(view::CONVERSATIONS_MORE_ID) {
        let peer = peer.clone();
        let document = document.clone();
        let closure = Closure::<dyn FnMut()>::new(move || {
            request_more_conversations(peer.clone(), document.clone());
        });
        let _ = more.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        LIST_MORE_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    if let Some(more) = document.get_element_by_id(view::THREAD_MORE_ID) {
        let peer = peer.clone();
        let document = document.clone();
        let closure = Closure::<dyn FnMut()>::new(move || {
            request_older_messages(peer.clone(), document.clone());
        });
        let _ = more.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        THREAD_MORE_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    if let Some(back) = document.get_element_by_id(view::THREAD_BACK_ID) {
        let document = document.clone();
        let closure = Closure::<dyn FnMut()>::new(move || {
            reset_thread(&document);
            mark_selected(&document, "");
            hide_chat_error(&document);
        });
        let _ = back.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        THREAD_BACK_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    if let Some(thread) = document.get_element_by_id(view::THREAD_ID) {
        let peer = peer.clone();
        let document = document.clone();
        let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            let Some(target) = event.target() else {
                return;
            };
            let Ok(target) = target.dyn_into::<web_sys::Element>() else {
                return;
            };
            let Ok(Some(button)) = target.closest("[data-share]") else {
                return;
            };
            let Some(message_uuid) = button.get_attribute("data-share") else {
                return;
            };
            let Some(row) = THREAD_ROWS.with(|slot| {
                slot.borrow()
                    .iter()
                    .find(|row| row.message_uuid == message_uuid)
                    .cloned()
            }) else {
                return;
            };
            let Some(token) = TOKEN.with(|slot| slot.borrow().clone()) else {
                return;
            };
            let labels = ChatLabels::from_main(&document);
            crate::web_share::start_share(&peer, &document, &row, &token, &labels.share_labels());
        });
        let _ = thread.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        SHARE_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    install_unlock_listener(peer, document);
    install_search_listener(document);
    install_composer_listener(peer, document);
    install_voice_listeners(peer, document);
    install_photo_listeners(peer, document);
    install_video_listeners(peer, document);
    crate::chat_devices::install(document);
    crate::chat_recovery::install(document);
}

fn install_unlock_listener(peer: &ShellPeer, document: &Document) {
    let Some(form) = document.get_element_by_id(view::UNLOCK_FORM_ID) else {
        return;
    };
    let peer = peer.clone();
    let document = document.clone();
    let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        event.prevent_default();
        let password = input_value(&document, view::UNLOCK_PASSWORD_ID).unwrap_or_default();
        let password = password.trim().to_string();
        // The password goes straight into the KDF input and is never stored,
        // logged or posted; clearing the field keeps it out of the DOM. An empty
        // field is a valid unlock after the idle lease: the sealed local profile
        // opens without a password, and a password-required account simply asks
        // again.
        clear_value(&document, view::UNLOCK_PASSWORD_ID);
        let password = if password.is_empty() {
            None
        } else {
            Some(password)
        };
        // The trusted-device recovery owns the form while it waits for the
        // password that finishes `unlock-complete`; every other submit is a
        // normal resolve/restore.
        if crate::chat_recovery::submit_password(&document, password.as_deref()) {
            return;
        }
        spawn_unlock(peer.clone(), document.clone(), password);
    });
    let _ = form.add_event_listener_with_callback("submit", closure.as_ref().unchecked_ref());
    UNLOCK_SUBMIT.with(|slot| *slot.borrow_mut() = Some(closure));
}

/// Reveals the password-restore form of a manual unlock attempt.
fn show_password_unlock(document: &Document) {
    let labels = ChatLabels::from_main(document);
    set_unlock_state(
        document,
        view::UNLOCK_NEEDS_PASSWORD,
        &labels.unlock_needs,
        true,
        None,
        false,
    );
    crate::chat_recovery::clear(document);
    if let Some(input) = document
        .get_element_by_id(view::UNLOCK_PASSWORD_ID)
        .and_then(|node| node.dyn_into::<web_sys::HtmlInputElement>().ok())
    {
        let _ = input.focus();
    }
}

/// Filters the rendered conversation rows by the search query (client-side).
fn install_search_listener(document: &Document) {
    let Some(search) = document.get_element_by_id(view::SEARCH_ID) else {
        return;
    };
    let document = document.clone();
    let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        let value = event
            .target()
            .and_then(|target| target.dyn_into::<web_sys::HtmlInputElement>().ok())
            .map(|input| input.value())
            .unwrap_or_default();
        SEARCH_QUERY.with(|slot| *slot.borrow_mut() = value);
        apply_search_filter(&document);
    });
    let _ = search.add_event_listener_with_callback("input", closure.as_ref().unchecked_ref());
    SEARCH_INPUT.with(|slot| *slot.borrow_mut() = Some(closure));
}

fn apply_search_filter(document: &Document) {
    let query = SEARCH_QUERY.with(|slot| slot.borrow().to_lowercase());
    let Some(list) = document.get_element_by_id(view::CONVERSATIONS_ID) else {
        return;
    };
    let Ok(items) = list.query_selector_all("li") else {
        return;
    };
    for index in 0..items.length() {
        let Some(node) = items.item(index) else {
            continue;
        };
        let Ok(item) = node.dyn_into::<Element>() else {
            continue;
        };
        let matches = query.is_empty()
            || item
                .text_content()
                .unwrap_or_default()
                .to_lowercase()
                .contains(&query);
        if matches {
            let _ = item.remove_attribute("hidden");
        } else {
            let _ = item.set_attribute("hidden", "");
        }
    }
}

fn set_chat_view(document: &Document, view_name: &str) {
    if let Some(root) = document.document_element() {
        let _ = root.set_attribute(view::CHAT_VIEW_ATTR, view_name);
    }
}

fn install_composer_listener(peer: &ShellPeer, document: &Document) {
    let Some(form) = document.get_element_by_id(view::COMPOSER_ID) else {
        return;
    };
    let peer = peer.clone();
    let document = document.clone();
    let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        event.prevent_default();
        if SEND_INFLIGHT.get() {
            return;
        }
        let labels = ChatLabels::from_main(&document);
        let Some(text) = input_value(&document, view::COMPOSER_TEXT_ID) else {
            return;
        };
        let text = text.trim().to_string();
        if text.is_empty() {
            show_composer_error(&document, &labels.composer_empty);
            return;
        }
        let Some(conversation) = SELECTED.with(|slot| slot.borrow().clone()) else {
            show_composer_error(&document, &labels.composer_error);
            return;
        };
        let Some(peer_uuid) = SELECTED_PEER.with(|slot| slot.borrow().clone()) else {
            show_composer_error(&document, &labels.composer_error);
            return;
        };
        let Some(token) = TOKEN.with(|slot| slot.borrow().clone()) else {
            show_composer_error(&document, &labels.composer_error);
            return;
        };
        if !chat_v2::has_session() {
            show_composer_error(&document, &labels.composer_error);
            return;
        }
        SEND_INFLIGHT.set(true);
        set_send_enabled(&document, false);
        hide_composer_error(&document);
        let revision = revision();
        let peer = peer.clone();
        let document = document.clone();
        spawn_local(async move {
            let result = send_message(&peer, &token, &conversation, &peer_uuid, &text).await;
            SEND_INFLIGHT.set(false);
            if !same_revision(revision) {
                return;
            }
            set_send_enabled(&document, true);
            match result {
                Ok(()) => {
                    clear_value(&document, view::COMPOSER_TEXT_ID);
                    hide_composer_error(&document);
                    let labels = ChatLabels::from_main(&document);
                    load_thread(&peer, &document, &conversation, &labels, false).await;
                    load_conversations(&peer, &document, false).await;
                    probe_unread(&peer, &document).await;
                }
                Err(SendFailure::Unauthorized) => end_session(&document, &peer),
                Err(SendFailure::PeerNoKeys) => {
                    let labels = ChatLabels::from_main(&document);
                    show_composer_error(&document, &labels.composer_peer_no_keys);
                }
                Err(SendFailure::Failed) => {
                    let labels = ChatLabels::from_main(&document);
                    show_composer_error(&document, &labels.composer_error);
                }
            }
        });
    });
    let _ = form.add_event_listener_with_callback("submit", closure.as_ref().unchecked_ref());
    COMPOSER_SUBMIT.with(|slot| *slot.borrow_mut() = Some(closure));
}

enum SendFailure {
    Unauthorized,
    PeerNoKeys,
    Failed,
}

async fn send_message(
    peer: &ShellPeer,
    token: &str,
    conversation_uuid: &str,
    peer_uuid: &str,
    text: &str,
) -> Result<(), SendFailure> {
    match chat_v2::send_text(&peer.origin, token, conversation_uuid, peer_uuid, text).await {
        chat_v2::SendOutcome::Sent => Ok(()),
        chat_v2::SendOutcome::Unauthorized => Err(SendFailure::Unauthorized),
        chat_v2::SendOutcome::PeerNoKeys => Err(SendFailure::PeerNoKeys),
        chat_v2::SendOutcome::Failed => Err(SendFailure::Failed),
    }
}

fn input_value(document: &Document, id: &str) -> Option<String> {
    let element = document.get_element_by_id(id)?;
    if let Some(input) = element.dyn_ref::<HtmlInputElement>() {
        return Some(input.value());
    }
    element
        .dyn_ref::<HtmlTextAreaElement>()
        .map(HtmlTextAreaElement::value)
}

fn clear_value(document: &Document, id: &str) {
    if let Some(element) = document.get_element_by_id(id) {
        if let Some(input) = element.dyn_ref::<HtmlInputElement>() {
            input.set_value("");
        } else if let Some(textarea) = element.dyn_ref::<HtmlTextAreaElement>() {
            textarea.set_value("");
        }
    }
}

fn set_send_enabled(document: &Document, enabled: bool) {
    if let Some(button) = document.get_element_by_id(view::COMPOSER_SEND_ID) {
        if enabled {
            let _ = button.remove_attribute("disabled");
        } else {
            let _ = button.set_attribute("disabled", "");
        }
    }
}

fn show_composer_error(document: &Document, text: &str) {
    set_text(document, view::COMPOSER_ERROR_ID, text);
    toggle_hidden(document, view::COMPOSER_ERROR_ID, false);
}

fn hide_composer_error(document: &Document) {
    set_text(document, view::COMPOSER_ERROR_ID, "");
    toggle_hidden(document, view::COMPOSER_ERROR_ID, true);
}

// ── Voice messages (`P6-2n`) ───────────────────────────────────────────────────

/// Candidate `MediaRecorder` containers, best first (opus in a browser-native
/// container; the declared type travels in the FSCP voice block).
const VOICE_MIME_CANDIDATES: [&str; 4] = [
    "audio/webm;codecs=opus",
    "audio/webm",
    "audio/ogg;codecs=opus",
    "audio/mp4",
];

/// Capture bitrate; the server accepts up to 14 MiB and the API limit is 30 min.
const VOICE_RECORD_BITS_PER_SECOND: u32 = 128_000;

/// Timer tick of the recording status.
const VOICE_TIMER_MS: i32 = 250;

/// Whether this browser can record voice at all.
fn voice_supported() -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    window.navigator().media_devices().is_ok()
        && js_sys::Reflect::has(window.as_ref(), &JsValue::from_str("MediaRecorder"))
            .unwrap_or(false)
}

/// First `MediaRecorder` container this browser accepts, or an empty string
/// (the recorder then picks its own default).
fn pick_voice_mime() -> String {
    VOICE_MIME_CANDIDATES
        .iter()
        .find(|mime| MediaRecorder::is_type_supported(mime))
        .map(|mime| (*mime).to_string())
        .unwrap_or_default()
}

/// Reveals the record control once the composer is usable; an unsupported
/// browser keeps it hidden instead of offering a dead button.
fn reveal_voice_control(document: &Document) {
    toggle_hidden(document, view::COMPOSER_VOICE_ID, !voice_supported());
}

/// Reveals the photo control once the composer is usable; a browser without
/// `createImageBitmap`/`canvas.toBlob` keeps it hidden instead of offering a
/// dead button.
fn reveal_photo_control(document: &Document) {
    toggle_hidden(document, view::COMPOSER_PHOTO_ID, !photo_supported());
}

/// Restores the text composer after a take ends (sent or discarded).
fn restore_composer(document: &Document) {
    stop_voice_meter();
    hide_voice_meter(document);
    toggle_hidden(document, view::VOICE_PANEL_ID, true);
    toggle_hidden(document, view::COMPOSER_TEXT_ID, false);
    toggle_hidden(document, view::COMPOSER_SEND_ID, false);
    reveal_voice_control(document);
    reveal_photo_control(document);
    reveal_video_control(document);
    if let Some(stop) = document.get_element_by_id(view::VOICE_STOP_ID) {
        let _ = stop.remove_attribute("disabled");
    }
    if let Some(cancel) = document.get_element_by_id(view::VOICE_CANCEL_ID) {
        let _ = cancel.remove_attribute("disabled");
    }
}

/// Switches the composer into the recording state and paints the timer.
fn enter_recording_ui(document: &Document, labels: &ChatLabels) {
    toggle_hidden(document, view::COMPOSER_TEXT_ID, true);
    toggle_hidden(document, view::COMPOSER_SEND_ID, true);
    toggle_hidden(document, view::COMPOSER_VOICE_ID, true);
    toggle_hidden(document, view::COMPOSER_PHOTO_ID, true);
    toggle_hidden(document, view::COMPOSER_VIDEO_ID, true);
    toggle_hidden(document, view::VOICE_PANEL_ID, false);
    hide_composer_error(document);
    set_recording_status(document, labels, 0);
}

fn set_recording_status(document: &Document, labels: &ChatLabels, elapsed_ms: u64) {
    let status = labels
        .voice_recording
        .replace("{duration}", &chat_media::format_duration(elapsed_ms));
    set_text(document, view::VOICE_STATUS_ID, &status);
}

fn stop_voice_tracks(stream: &MediaStream) {
    for track in stream.get_tracks() {
        if let Ok(track) = track.dyn_into::<MediaStreamTrack>() {
            track.stop();
        }
    }
}

/// FFT window of the live meter: short enough to follow speech at the 60 ms
/// tick without a second buffer copy.
const VOICE_METER_FFT_SIZE: u32 = 1024;

/// Mounts the analyser graph of one take and paints the scrolling bars.
///
/// The analyser taps the capture stream and is connected to nothing else, so the
/// meter adds no path to the speakers (no echo) and records nothing. A browser
/// without `AudioContext`, a context that failed to start, or a missing meter
/// node leaves the take running without the meter instead of failing it.
fn start_voice_meter(document: &Document, stream: &MediaStream, context: Option<AudioContext>) {
    stop_voice_meter();
    let Some(window) = web_sys::window() else {
        return;
    };
    let context = match context {
        Some(context) => context,
        None => match AudioContext::new() {
            Ok(context) => context,
            Err(_) => return,
        },
    };
    let Ok(source) =
        MediaStreamAudioSourceNode::new(&context, &MediaStreamAudioSourceOptions::new(stream))
    else {
        let _ = context.close();
        return;
    };
    let Ok(analyser) = context.create_analyser() else {
        let _ = context.close();
        return;
    };
    analyser.set_fft_size(VOICE_METER_FFT_SIZE);
    if source.connect_with_audio_node(&analyser).is_err() {
        let _ = context.close();
        return;
    }
    let _ = context.resume();
    let Some(meter) = document.get_element_by_id(view::VOICE_METER_ID) else {
        let _ = context.close();
        return;
    };
    meter.set_text_content(Some(""));
    let mut bars = Vec::with_capacity(chat_media::VOICE_LIVE_METER_BARS);
    for _ in 0..chat_media::VOICE_LIVE_METER_BARS {
        let Some(bar) = create(document, "span", "flora-chat__wave-bar") else {
            continue;
        };
        let _ = bar.set_attribute("data-level", "0");
        let _ = meter.append_child(&bar);
        bars.push(bar);
    }
    let bars: Rc<RefCell<Vec<Element>>> = Rc::new(RefCell::new(bars));
    let levels: Rc<RefCell<Vec<f64>>> = Rc::new(RefCell::new(Vec::new()));
    let analyser_loop = analyser.clone();
    let mut float_samples = vec![0.0_f32; VOICE_METER_FFT_SIZE as usize];
    let mut byte_samples = vec![0_u8; VOICE_METER_FFT_SIZE as usize];
    let callback = Closure::<dyn FnMut()>::new(move || {
        analyser_loop.get_float_time_domain_data(&mut float_samples);
        let mut peak = chat_media::peak_from_float(&float_samples);
        // Some engines return an all-zero float buffer for a live graph; the
        // byte view is the TS fallback for exactly that case.
        if peak <= 0.0001 {
            analyser_loop.get_byte_time_domain_data(&mut byte_samples);
            peak = chat_media::peak_from_bytes(&byte_samples);
        }
        let level = chat_media::wave_level_from_peak(peak * chat_media::VOICE_LIVE_METER_GAIN);
        let window_levels = {
            let mut levels = levels.borrow_mut();
            levels.push(level);
            let keep = chat_media::VOICE_LIVE_METER_BARS * 2;
            if levels.len() > keep {
                let excess = levels.len() - keep;
                levels.drain(..excess);
            }
            chat_media::scrolling_levels(&levels, chat_media::VOICE_LIVE_METER_BARS)
        };
        for (bar, level) in bars.borrow().iter().zip(window_levels.iter()) {
            let class = chat_media::quantize_level(*level);
            let _ = bar.set_attribute("data-level", &class.to_string());
        }
    });
    let Ok(timer) = window.set_interval_with_callback_and_timeout_and_arguments_0(
        callback.as_ref().unchecked_ref(),
        chat_media::VOICE_LIVE_METER_INTERVAL_MS as i32,
    ) else {
        let _ = context.close();
        return;
    };
    toggle_hidden(document, view::VOICE_METER_ID, false);
    RECORD_METER.with(|slot| {
        *slot.borrow_mut() = Some(RecordingMeter {
            context,
            _source: source,
            _analyser: analyser,
            _callback: callback,
            timer,
        });
    });
}

/// Stops the meter graph of the current take; safe to call when none is open.
fn stop_voice_meter() {
    let Some(meter) = RECORD_METER.with(|slot| slot.borrow_mut().take()) else {
        return;
    };
    if let Some(window) = web_sys::window() {
        window.clear_interval_with_handle(meter.timer);
    }
    let _ = meter.context.close();
}

/// Removes the bars and collapses the meter between takes.
fn hide_voice_meter(document: &Document) {
    if let Some(meter) = document.get_element_by_id(view::VOICE_METER_ID) {
        meter.set_text_content(Some(""));
        let _ = meter.set_attribute("hidden", "");
    }
}

fn close_meter_context(context: &Option<AudioContext>) {
    if let Some(context) = context {
        let _ = context.close();
    }
}

fn clear_recording_timer(window: &Window) {
    if let Some(handle) = RECORD_TIMER.get() {
        window.clear_interval_with_handle(handle);
    }
    RECORD_TIMER.set(None);
    RECORD_TIMER_CALLBACK.with(|slot| *slot.borrow_mut() = None);
}

/// Installs the record/stop/cancel controls and the delegated play listener.
///
/// One delegated listener on the thread serves every voice bubble, so a row
/// repaint (pagination, live refresh, read marker) never leaves a dead button
/// behind.
fn install_voice_listeners(peer: &ShellPeer, document: &Document) {
    if let Some(button) = document.get_element_by_id(view::COMPOSER_VOICE_ID) {
        let peer = peer.clone();
        let document = document.clone();
        let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            event.prevent_default();
            start_voice_recording(&peer, &document);
        });
        let _ = button.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        VOICE_RECORD_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    if let Some(button) = document.get_element_by_id(view::VOICE_STOP_ID) {
        let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            event.prevent_default();
            stop_voice_recording(false);
        });
        let _ = button.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        VOICE_STOP_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    if let Some(button) = document.get_element_by_id(view::VOICE_CANCEL_ID) {
        let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            event.prevent_default();
            stop_voice_recording(true);
        });
        let _ = button.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        VOICE_CANCEL_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    if let Some(thread) = document.get_element_by_id(view::THREAD_ID) {
        let peer = peer.clone();
        let document = document.clone();
        let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            let Some(target) = event
                .target()
                .and_then(|value| value.dyn_into::<Element>().ok())
            else {
                return;
            };
            let Ok(Some(button)) = target.closest("[data-voice-play]") else {
                return;
            };
            let asset = button.get_attribute("data-asset").unwrap_or_default();
            if !chat::is_uuid(&asset) {
                return;
            }
            event.prevent_default();
            toggle_voice_playback(&peer, &document, &asset);
        });
        let _ = thread.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        VOICE_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
}

/// Starts one take: microphone permission, recorder and the recording UI.
fn start_voice_recording(peer: &ShellPeer, document: &Document) {
    if RECORDING.with(|slot| slot.borrow().is_some()) || SEND_INFLIGHT.get() {
        return;
    }
    let labels = ChatLabels::from_main(document);
    if !voice_supported() {
        show_composer_error(document, &labels.voice_unsupported);
        return;
    }
    if FSCP.with(|slot| slot.borrow().is_none()) {
        show_composer_error(document, &labels.composer_error);
        return;
    }
    if SELECTED.with(|slot| slot.borrow().is_none())
        || SELECTED_PEER.with(|slot| slot.borrow().is_none())
    {
        show_composer_error(document, &labels.composer_error);
        return;
    }
    let Some(window) = web_sys::window() else {
        return;
    };
    let Ok(devices) = window.navigator().media_devices() else {
        show_composer_error(document, &labels.voice_unsupported);
        return;
    };

    // Capture constraints mirror the TS client: mono, no echo cancellation or
    // AGC in the recording path (they cause dropouts on Windows).
    let audio = js_sys::Object::new();
    set_ideal(&audio, "channelCount", &JsValue::from_f64(1.0));
    set_ideal(&audio, "echoCancellation", &JsValue::FALSE);
    set_ideal(&audio, "noiseSuppression", &JsValue::FALSE);
    set_ideal(&audio, "autoGainControl", &JsValue::FALSE);
    let constraints = MediaStreamConstraints::new();
    constraints.set_audio(audio.as_ref());

    // The meter context is created and resumed inside the click gesture: a
    // context created after the permission prompt may stay suspended by the
    // browser's autoplay policy. A failed take closes it again.
    let meter_context = AudioContext::new().ok();
    if let Some(context) = &meter_context {
        let _ = context.resume();
    }

    let peer = peer.clone();
    let document = document.clone();
    spawn_local(async move {
        let Ok(promise) = devices.get_user_media_with_constraints(&constraints) else {
            close_meter_context(&meter_context);
            let labels = ChatLabels::from_main(&document);
            show_composer_error(&document, &labels.voice_unsupported);
            return;
        };
        let stream = match JsFuture::from(promise).await {
            Ok(stream) => stream,
            Err(_) => {
                close_meter_context(&meter_context);
                let labels = ChatLabels::from_main(&document);
                show_composer_error(&document, &labels.voice_denied);
                return;
            }
        };
        let Ok(stream) = stream.dyn_into::<MediaStream>() else {
            close_meter_context(&meter_context);
            let labels = ChatLabels::from_main(&document);
            show_composer_error(&document, &labels.voice_unsupported);
            return;
        };
        begin_voice_recording(&peer, &document, stream, meter_context);
    });
}

fn set_ideal(object: &js_sys::Object, name: &str, value: &JsValue) {
    let ideal = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&ideal, &JsValue::from_str("ideal"), value);
    let _ = js_sys::Reflect::set(object, &JsValue::from_str(name), ideal.as_ref());
}

fn begin_voice_recording(
    peer: &ShellPeer,
    document: &Document,
    stream: MediaStream,
    meter_context: Option<AudioContext>,
) {
    let labels = ChatLabels::from_main(document);
    let mime = pick_voice_mime();
    let options = MediaRecorderOptions::new();
    if !mime.is_empty() {
        options.set_mime_type(&mime);
    }
    options.set_audio_bits_per_second(VOICE_RECORD_BITS_PER_SECOND);
    let Ok(recorder) =
        MediaRecorder::new_with_media_stream_and_media_recorder_options(&stream, &options)
    else {
        stop_voice_tracks(&stream);
        close_meter_context(&meter_context);
        show_composer_error(document, &labels.voice_unsupported);
        return;
    };

    let chunks: Rc<RefCell<Vec<Blob>>> = Rc::new(RefCell::new(Vec::new()));
    let chunks_for_data = Rc::clone(&chunks);
    let data_callback = Closure::<dyn FnMut(BlobEvent)>::new(move |event: BlobEvent| {
        if let Some(blob) = event.data()
            && blob.size() > 0.0
        {
            chunks_for_data.borrow_mut().push(blob);
        }
    });
    recorder.set_ondataavailable(Some(data_callback.as_ref().unchecked_ref()));

    let cancel: Rc<Cell<bool>> = Rc::new(Cell::new(false));
    let cancel_for_stop = Rc::clone(&cancel);
    let chunks_for_stop = Rc::clone(&chunks);
    let stop_peer = peer.clone();
    let stop_document = document.clone();
    let stop_stream = stream.clone();
    let stop_recorder = recorder.clone();
    let stop_callback = Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
        stop_voice_meter();
        if let Some(window) = web_sys::window() {
            clear_recording_timer(&window);
        }
        stop_voice_tracks(&stop_stream);
        let cancelled = cancel_for_stop.get();
        let elapsed_ms = (js_sys::Date::now() - RECORD_STARTED.get()).max(0.0) as u64;
        let mime = stop_recorder.mime_type();
        let chunks = chunks_for_stop.borrow().clone();
        let peer = stop_peer.clone();
        let document = stop_document.clone();
        spawn_local(async move {
            if cancelled {
                restore_composer(&document);
                RECORDING.with(|slot| *slot.borrow_mut() = None);
                return;
            }
            let labels = ChatLabels::from_main(&document);
            set_text(&document, view::VOICE_STATUS_ID, &labels.voice_sending);
            if let Some(stop) = document.get_element_by_id(view::VOICE_STOP_ID) {
                let _ = stop.set_attribute("disabled", "");
            }
            if let Some(cancel) = document.get_element_by_id(view::VOICE_CANCEL_ID) {
                let _ = cancel.set_attribute("disabled", "");
            }
            send_voice_take(&peer, &document, &chunks, &mime, elapsed_ms).await;
            restore_composer(&document);
            RECORDING.with(|slot| *slot.borrow_mut() = None);
        });
    });
    recorder.set_onstop(Some(stop_callback.as_ref().unchecked_ref()));

    if recorder.start().is_err() {
        stop_voice_tracks(&stream);
        close_meter_context(&meter_context);
        show_composer_error(document, &labels.voice_unsupported);
        return;
    }
    RECORD_STARTED.set(js_sys::Date::now());
    enter_recording_ui(document, &labels);
    begin_recording_timer(document);
    start_voice_meter(document, &stream, meter_context);

    RECORDING.with(|slot| {
        *slot.borrow_mut() = Some(Recording {
            recorder,
            _data_callback: Some(data_callback),
            _stop_callback: Some(stop_callback),
            cancel,
        });
    });
}

/// Paints the take timer and stops the recorder at the server duration limit.
fn begin_recording_timer(document: &Document) {
    let Some(window) = web_sys::window() else {
        return;
    };
    clear_recording_timer(&window);
    let document = document.clone();
    let callback = Closure::<dyn FnMut()>::new(move || {
        let labels = ChatLabels::from_main(&document);
        let elapsed = (js_sys::Date::now() - RECORD_STARTED.get()).max(0.0) as u64;
        set_recording_status(&document, &labels, elapsed);
        if elapsed >= chat_media::MAX_VOICE_DURATION_MS {
            stop_voice_recording(false);
        }
    });
    if let Ok(handle) = window.set_interval_with_callback_and_timeout_and_arguments_0(
        callback.as_ref().unchecked_ref(),
        VOICE_TIMER_MS,
    ) {
        RECORD_TIMER.set(Some(handle));
        RECORD_TIMER_CALLBACK.with(|slot| *slot.borrow_mut() = Some(callback));
    }
}

/// Reads the recorder state without the typed accessor (web-sys 0.3.103 does
/// not expose `MediaRecorder.state()`).
fn recorder_state(recorder: &MediaRecorder) -> String {
    js_sys::Reflect::get(recorder.as_ref(), &JsValue::from_str("state"))
        .ok()
        .and_then(|value| value.as_string())
        .unwrap_or_default()
}

/// Stops the active take; `discard` drops the chunks instead of sending them.
fn stop_voice_recording(discard: bool) {
    let Some(window) = web_sys::window() else {
        return;
    };
    stop_voice_meter();
    clear_recording_timer(&window);
    RECORDING.with(|slot| {
        let guard = slot.borrow();
        let Some(recording) = guard.as_ref() else {
            return;
        };
        recording.cancel.set(discard);
        if recorder_state(&recording.recorder) == "recording" {
            let _ = recording.recorder.stop();
        }
    });
}

/// Encrypts and sends one finished take, then refreshes list/thread/unread.
async fn send_voice_take(
    peer: &ShellPeer,
    document: &Document,
    chunks: &[Blob],
    recorder_mime: &str,
    duration_ms: u64,
) {
    let labels = ChatLabels::from_main(document);
    let Some(token) = TOKEN.with(|slot| slot.borrow().clone()) else {
        show_composer_error(document, &labels.composer_error);
        return;
    };
    let Some(conversation) = SELECTED.with(|slot| slot.borrow().clone()) else {
        show_composer_error(document, &labels.composer_error);
        return;
    };
    let Some(peer_uuid) = SELECTED_PEER.with(|slot| slot.borrow().clone()) else {
        show_composer_error(document, &labels.composer_error);
        return;
    };
    let Some(viewer) = IDENTITY.with(|slot| slot.borrow().clone()) else {
        show_composer_error(document, &labels.composer_error);
        return;
    };
    if chunks.is_empty() {
        show_composer_error(document, &labels.composer_error);
        return;
    }
    let mime = if recorder_mime.trim().is_empty() {
        "audio/webm"
    } else {
        recorder_mime
    };
    let Ok(blob) = blob_from_chunks(chunks, mime) else {
        show_composer_error(document, &labels.composer_error);
        return;
    };
    let bytes = match blob_bytes(&blob).await {
        Ok(bytes) => bytes,
        Err(()) => {
            show_composer_error(document, &labels.composer_error);
            return;
        }
    };
    if bytes.is_empty() || bytes.len() > chat_media::MAX_VOICE_ASSET_BYTES {
        show_composer_error(document, &labels.voice_too_long);
        return;
    }
    let duration_ms = duration_ms.clamp(1, chat_media::MAX_VOICE_DURATION_MS);

    // The waveform is a render hint, never a send blocker: a container the
    // browser cannot decode still uploads and plays on the receiving side.
    let waveform = extract_waveform(&blob).await;

    let key = match chat_media::AssetKey::random(&mut WebSecureRandom) {
        Ok(key) => key,
        Err(_) => {
            show_composer_error(document, &labels.composer_error);
            return;
        }
    };
    let Ok(ciphertext) = key.encrypt(&bytes) else {
        show_composer_error(document, &labels.composer_error);
        return;
    };
    let Ok(cipher_blob) = blob_from_bytes(&ciphertext, "application/octet-stream") else {
        show_composer_error(document, &labels.composer_error);
        return;
    };
    let uploaded =
        match upload_voice_asset(peer, &token, &peer_uuid, &cipher_blob, duration_ms).await {
            Ok(uploaded) => uploaded,
            Err(SendFailure::Unauthorized) => {
                end_session(document, peer);
                return;
            }
            Err(SendFailure::Failed) | Err(SendFailure::PeerNoKeys) => {
                show_composer_error(document, &labels.composer_error);
                return;
            }
        };
    let asset_uuid = uploaded.voice_asset_uuid.clone();
    // The stored type describes the opaque ciphertext; the FSCP block names the
    // container the recorder produced, exactly as the TS client sends it.
    let content_type = mime
        .split(';')
        .next()
        .unwrap_or("audio/webm")
        .trim()
        .to_string();
    let content_type = if content_type.is_empty() {
        "audio/webm".to_string()
    } else {
        content_type
    };

    let receiver_key = match peer_agreement_key(peer, &token, &peer_uuid).await {
        Ok(key) => key,
        Err(SendFailure::Unauthorized) => {
            end_session(document, peer);
            return;
        }
        Err(SendFailure::Failed) | Err(SendFailure::PeerNoKeys) => {
            show_composer_error(document, &labels.composer_error);
            return;
        }
    };
    let created_at = js_sys::Date::new_0()
        .to_iso_string()
        .as_string()
        .unwrap_or_default();
    let key_base64_url = key.key_base64_url();
    let nonce_base64_url = key.nonce_base64_url();
    let wire = FSCP.with(|slot| {
        let guard = slot.borrow();
        let material = guard.as_ref().ok_or(SendFailure::Failed)?;
        chat_crypto::build_voice_wire(
            &mut WebSecureRandom,
            material,
            Uuid::now_v7(),
            Uuid::now_v7(),
            &viewer,
            &peer_uuid,
            &receiver_key,
            &created_at,
            &chat_crypto::VoiceAssetInput {
                asset_uuid: &asset_uuid,
                duration_ms,
                waveform: &waveform,
                content_type: &content_type,
                key_base64_url: &key_base64_url,
                nonce_base64_url: &nonce_base64_url,
            },
        )
        .map_err(|_| SendFailure::Failed)
    });
    let wire = match wire {
        Ok(wire) => wire,
        Err(SendFailure::Unauthorized) => {
            end_session(document, peer);
            return;
        }
        Err(SendFailure::Failed) | Err(SendFailure::PeerNoKeys) => {
            show_composer_error(document, &labels.composer_error);
            return;
        }
    };

    let url = match chat::send_message_url(&peer.origin, &conversation) {
        Ok(url) => url,
        Err(_) => {
            show_composer_error(document, &labels.composer_error);
            return;
        }
    };
    let request_body = chat::send_message_request(&wire, &[], None, Some(&asset_uuid));
    let Ok(body) = serde_json::to_string(&request_body) else {
        show_composer_error(document, &labels.composer_error);
        return;
    };
    match request("POST", &url, &token, Some(&body)).await {
        Ok((200, response)) if chat::parse_send_result(200, &response).is_ok() => {
            hide_composer_error(document);
            let labels = ChatLabels::from_main(document);
            load_thread(peer, document, &conversation, &labels, false).await;
            load_conversations(peer, document, false).await;
            probe_unread(peer, document).await;
        }
        Ok((401, _)) => end_session(document, peer),
        _ => show_composer_error(document, &labels.composer_error),
    }
}

/// Uploads the AES-GCM ciphertext as one multipart field.
async fn upload_voice_asset(
    peer: &ShellPeer,
    token: &str,
    peer_uuid: &str,
    ciphertext: &Blob,
    duration_ms: u64,
) -> Result<UploadVoiceAssetResultDto, SendFailure> {
    let url = chat::voice_upload_url(&peer.origin).map_err(|_| SendFailure::Failed)?;
    let window = web_sys::window().ok_or(SendFailure::Failed)?;
    let form = FormData::new().map_err(|_| SendFailure::Failed)?;
    form.append_with_str("toUserUuid", peer_uuid)
        .map_err(|_| SendFailure::Failed)?;
    form.append_with_str("durationMs", &duration_ms.to_string())
        .map_err(|_| SendFailure::Failed)?;
    form.append_with_blob_and_filename("file", ciphertext, "voice")
        .map_err(|_| SendFailure::Failed)?;
    let headers = Headers::new().map_err(|_| SendFailure::Failed)?;
    headers
        .set("authorization", &format!("Bearer {token}"))
        .map_err(|_| SendFailure::Failed)?;
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_mode(web_sys::RequestMode::Cors);
    init.set_credentials(web_sys::RequestCredentials::Omit);
    init.set_headers_headers(&headers);
    init.set_body(form.as_ref());
    let request = Request::new_with_str_and_init(&url, &init).map_err(|_| SendFailure::Failed)?;
    let response = JsFuture::from(window.fetch_with_request(&request))
        .await
        .map_err(|_| SendFailure::Failed)?
        .dyn_into::<Response>()
        .map_err(|_| SendFailure::Failed)?;
    let status = response.status();
    let text = JsFuture::from(response.text().map_err(|_| SendFailure::Failed)?)
        .await
        .map_err(|_| SendFailure::Failed)?
        .as_string()
        .unwrap_or_default();
    match status {
        200 => serde_json::from_str::<UploadVoiceAssetResultDto>(&text)
            .map_err(|_| SendFailure::Failed),
        401 => Err(SendFailure::Unauthorized),
        _ => Err(SendFailure::Failed),
    }
}

/// Reads the peer agreement key once for a voice send.
async fn peer_agreement_key(
    peer: &ShellPeer,
    token: &str,
    peer_uuid: &str,
) -> Result<[u8; 32], SendFailure> {
    let key_url =
        chat_api::user_public_key_url(&peer.origin, peer_uuid).map_err(|_| SendFailure::Failed)?;
    let (status, body) = request("GET", &key_url, token, None)
        .await
        .map_err(|()| SendFailure::Failed)?;
    match status {
        200 => {}
        401 => return Err(SendFailure::Unauthorized),
        _ => return Err(SendFailure::Failed),
    }
    let key_value: serde_json::Value =
        serde_json::from_str(&body).map_err(|_| SendFailure::Failed)?;
    chat_crypto::peer_key_from_value(&key_value).map_err(|_| SendFailure::Failed)
}

fn blob_from_chunks(chunks: &[Blob], mime: &str) -> Result<Blob, ()> {
    let parts = js_sys::Array::new();
    for chunk in chunks {
        parts.push(chunk);
    }
    let options = BlobPropertyBag::new();
    options.set_type(mime);
    Blob::new_with_blob_sequence_and_options(&parts, &options).map_err(|_| ())
}

pub(crate) fn blob_from_bytes(bytes: &[u8], mime: &str) -> Result<Blob, ()> {
    let parts = js_sys::Array::new();
    parts.push(&js_sys::Uint8Array::from(bytes));
    let options = BlobPropertyBag::new();
    options.set_type(mime);
    Blob::new_with_u8_array_sequence_and_options(&parts, &options).map_err(|_| ())
}

async fn blob_bytes(blob: &Blob) -> Result<Vec<u8>, ()> {
    let buffer = JsFuture::from(blob.array_buffer()).await.map_err(|_| ())?;
    Ok(js_sys::Uint8Array::new(&buffer).to_vec())
}

/// Extracts 84 peak levels (`0.05..=1.0`) from the recorded container.
///
/// An undecodable container yields an empty waveform instead of failing the
/// send; the bubble then renders without bars.
async fn extract_waveform(blob: &Blob) -> Vec<f64> {
    let Ok(context) = AudioContext::new() else {
        return Vec::new();
    };
    let waveform = extract_waveform_with(&context, blob).await;
    let _ = context.close();
    waveform
}

async fn extract_waveform_with(context: &AudioContext, blob: &Blob) -> Vec<f64> {
    let buffer = match JsFuture::from(blob.array_buffer()).await {
        Ok(buffer) => buffer,
        Err(_) => return Vec::new(),
    };
    let Ok(buffer) = buffer.dyn_into::<js_sys::ArrayBuffer>() else {
        return Vec::new();
    };
    let Ok(decode) = context.decode_audio_data(&buffer) else {
        return Vec::new();
    };
    let Ok(audio) = JsFuture::from(decode).await else {
        return Vec::new();
    };
    let Ok(audio) = audio.dyn_into::<AudioBuffer>() else {
        return Vec::new();
    };
    let length = audio.length() as usize;
    let channels = audio.number_of_channels();
    if length == 0 || channels == 0 {
        return Vec::new();
    }
    let mut levels = Vec::with_capacity(chat_media::WAVEFORM_BARS);
    for index in 0..chat_media::WAVEFORM_BARS {
        let start = index * length / chat_media::WAVEFORM_BARS;
        let end = (((index + 1) * length / chat_media::WAVEFORM_BARS).max(start + 1)).min(length);
        let count = end - start;
        let mut peak: f32 = 0.0;
        for channel in 0..channels {
            let mut scratch = vec![0.0_f32; count];
            if audio
                .copy_from_channel_with_start_in_channel(
                    &mut scratch,
                    i32::try_from(channel).unwrap_or(i32::MAX),
                    u32::try_from(start).unwrap_or(u32::MAX),
                )
                .is_ok()
            {
                for sample in scratch {
                    peak = peak.max(sample.abs());
                }
            }
        }
        levels.push(f64::from(peak).clamp(0.05, 1.0));
    }
    levels
}

/// Fetches, decrypts and caches one voice asset for playback.
async fn fetch_voice_bytes(
    peer: &ShellPeer,
    token: &str,
    asset_uuid: &str,
) -> Result<Vec<u8>, VoiceFailure> {
    let url = chat::voice_asset_url(&peer.origin, asset_uuid).map_err(|_| VoiceFailure::Failed)?;
    fetch_asset_bytes(&url, token).await
}

/// Fetches one opaque asset (voice or photo) through the bridge.
pub(crate) async fn fetch_asset_bytes(url: &str, token: &str) -> Result<Vec<u8>, VoiceFailure> {
    let window = web_sys::window().ok_or(VoiceFailure::Failed)?;
    let headers = Headers::new().map_err(|_| VoiceFailure::Failed)?;
    headers
        .set("authorization", &format!("Bearer {token}"))
        .map_err(|_| VoiceFailure::Failed)?;
    let init = RequestInit::new();
    init.set_method("GET");
    init.set_mode(web_sys::RequestMode::Cors);
    init.set_credentials(web_sys::RequestCredentials::Omit);
    init.set_headers_headers(&headers);
    let request = Request::new_with_str_and_init(url, &init).map_err(|_| VoiceFailure::Failed)?;
    let response = JsFuture::from(window.fetch_with_request(&request))
        .await
        .map_err(|_| VoiceFailure::Failed)?
        .dyn_into::<Response>()
        .map_err(|_| VoiceFailure::Failed)?;
    match response.status() {
        200 => {}
        401 => return Err(VoiceFailure::Unauthorized),
        _ => return Err(VoiceFailure::Failed),
    }
    let buffer = JsFuture::from(response.array_buffer().map_err(|_| VoiceFailure::Failed)?)
        .await
        .map_err(|_| VoiceFailure::Failed)?;
    Ok(js_sys::Uint8Array::new(&buffer).to_vec())
}

pub(crate) enum VoiceFailure {
    Unauthorized,
    Failed,
}

/// Finds the voice metadata of an asset in the painted thread rows.
fn voice_row(asset_uuid: &str) -> Option<chat::VoiceMessage> {
    THREAD_ROWS.with(|slot| {
        slot.borrow()
            .iter()
            .find_map(|row| {
                row.voice
                    .as_ref()
                    .filter(|voice| voice.asset_uuid == asset_uuid)
            })
            .cloned()
    })
}

fn voice_button(document: &Document, asset_uuid: &str) -> Option<Element> {
    let thread = document.get_element_by_id(view::THREAD_ID)?;
    let buttons = thread.query_selector_all("[data-voice-play]").ok()?;
    for index in 0..buttons.length() {
        let button = buttons.item(index)?.dyn_into::<Element>().ok()?;
        if button.get_attribute("data-asset").as_deref() == Some(asset_uuid) {
            return Some(button);
        }
    }
    None
}

fn set_voice_button(button: &Element, labels: &ChatLabels, playing: bool) {
    let node: &web_sys::Node = button.as_ref();
    node.set_text_content(Some(if playing {
        labels.voice_pause.as_str()
    } else {
        labels.voice_play.as_str()
    }));
    let _ = button.set_attribute("data-state", if playing { "play" } else { "paused" });
}

fn show_voice_error(document: &Document, asset_uuid: &str, labels: &ChatLabels) {
    let Some(card) = document
        .query_selector(&format!("[data-voice-card][data-asset=\"{asset_uuid}\"]"))
        .ok()
        .flatten()
    else {
        return;
    };
    let _ = card.set_attribute("data-state", "error");
    if let Ok(Some(status)) = card.query_selector("[data-voice-status]") {
        let node: &web_sys::Node = status.as_ref();
        node.set_text_content(Some(&labels.voice_unavailable));
        let _ = status.remove_attribute("hidden");
    }
    if let Ok(Some(button)) = card.query_selector("[data-voice-play]") {
        let _ = button.set_attribute("disabled", "");
        set_voice_button(&button, labels, false);
    }
}

/// Toggles playback of one cached voice asset, fetching it on first use.
fn toggle_voice_playback(peer: &ShellPeer, document: &Document, asset_uuid: &str) {
    let labels = ChatLabels::from_main(document);
    if let Some(index) = VOICE_MEDIA.with(|slot| {
        slot.borrow()
            .iter()
            .position(|entry| entry.asset_uuid == asset_uuid)
    }) {
        let playing = VOICE_MEDIA.with(|slot| {
            let guard = slot.borrow();
            let entry = &guard[index];
            if entry.audio.paused() {
                let _ = entry.audio.play();
                true
            } else {
                let _ = entry.audio.pause();
                false
            }
        });
        if let Some(button) = voice_button(document, asset_uuid) {
            set_voice_button(&button, &labels, playing);
        }
        return;
    }
    let Some(voice) = voice_row(asset_uuid) else {
        return;
    };
    let Some(token) = TOKEN.with(|slot| slot.borrow().clone()) else {
        return;
    };
    if let Some(button) = voice_button(document, asset_uuid) {
        let _ = button.set_attribute("disabled", "");
        let _ = button.set_attribute("data-state", "loading");
    }
    let peer = peer.clone();
    let document = document.clone();
    let asset = asset_uuid.to_string();
    spawn_local(async move {
        let bytes = match fetch_voice_bytes(&peer, &token, &asset).await {
            Ok(bytes) => bytes,
            Err(VoiceFailure::Unauthorized) => {
                end_session(&document, &peer);
                return;
            }
            Err(VoiceFailure::Failed) => {
                let labels = ChatLabels::from_main(&document);
                show_voice_error(&document, &asset, &labels);
                return;
            }
        };
        let plaintext =
            match chat_media::AssetKey::from_base64(&voice.key_base64_url, &voice.nonce_base64_url)
                .and_then(|key| key.decrypt(&bytes))
            {
                Ok(plaintext) => plaintext,
                Err(_) => {
                    let labels = ChatLabels::from_main(&document);
                    show_voice_error(&document, &asset, &labels);
                    return;
                }
            };
        let mime = chat_media::playback_mime(&voice.content_type);
        let Ok(blob) = blob_from_bytes(&plaintext, mime) else {
            let labels = ChatLabels::from_main(&document);
            show_voice_error(&document, &asset, &labels);
            return;
        };
        let Ok(url) = Url::create_object_url_with_blob(&blob) else {
            let labels = ChatLabels::from_main(&document);
            show_voice_error(&document, &asset, &labels);
            return;
        };
        let Some(audio) = document
            .create_element("audio")
            .ok()
            .and_then(|element| element.dyn_into::<HtmlAudioElement>().ok())
        else {
            let _ = Url::revoke_object_url(&url);
            let labels = ChatLabels::from_main(&document);
            show_voice_error(&document, &asset, &labels);
            return;
        };
        audio.set_src(&url);
        let _ = audio.set_attribute("preload", "metadata");
        let _ = audio.set_attribute("hidden", "");
        let _ = audio.set_attribute("data-asset", &asset);

        let ended = {
            let document = document.clone();
            let asset = asset.clone();
            Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
                let labels = ChatLabels::from_main(&document);
                if let Some(button) = voice_button(&document, &asset) {
                    set_voice_button(&button, &labels, false);
                }
            })
        };
        let playing = {
            let document = document.clone();
            let asset = asset.clone();
            Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
                let labels = ChatLabels::from_main(&document);
                if let Some(button) = voice_button(&document, &asset) {
                    set_voice_button(&button, &labels, true);
                }
            })
        };
        let paused = {
            let document = document.clone();
            let asset = asset.clone();
            Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
                let labels = ChatLabels::from_main(&document);
                if let Some(button) = voice_button(&document, &asset) {
                    set_voice_button(&button, &labels, false);
                }
            })
        };
        audio.set_onended(Some(ended.as_ref().unchecked_ref()));
        audio.set_onplay(Some(playing.as_ref().unchecked_ref()));
        audio.set_onpause(Some(paused.as_ref().unchecked_ref()));

        if let Ok(Some(card)) =
            document.query_selector(&format!("[data-voice-card][data-asset=\"{asset}\"]"))
        {
            let _ = card.append_child(audio.as_ref());
        }
        let _ = audio.play();
        VOICE_MEDIA.with(|slot| {
            let mut guard = slot.borrow_mut();
            guard.push(VoiceMedia {
                asset_uuid: asset.clone(),
                object_url: url,
                audio,
                _ended: Some(ended),
                _playing: Some(playing),
                _paused: Some(paused),
            });
            while guard.len() > VOICE_MEDIA_CACHE {
                let evicted = guard.remove(0);
                let _ = evicted.audio.pause();
                let _ = Url::revoke_object_url(&evicted.object_url);
            }
        });
        let labels = ChatLabels::from_main(&document);
        if let Some(button) = voice_button(&document, &asset) {
            let _ = button.remove_attribute("disabled");
            set_voice_button(&button, &labels, true);
        }
    });
}

fn clear_voice_media() {
    VOICE_MEDIA.with(|slot| {
        let mut guard = slot.borrow_mut();
        for entry in guard.drain(..) {
            let _ = entry.audio.pause();
            entry.audio.set_onended(None);
            entry.audio.set_onplay(None);
            entry.audio.set_onpause(None);
            let _ = Url::revoke_object_url(&entry.object_url);
        }
    });
}

// ── Photo messages (`P6-2o`) ──────────────────────────────────────────────────

/// Why a photo could not be encoded, encrypted or sent.
enum PhotoFailure {
    Unauthorized,
    TooLarge,
    Unsupported,
    Failed,
}

/// Whether this browser can decode, re-encode and paint photos.
///
/// Both APIs the path needs are checked: `createImageBitmap` decodes the picked
/// file and `canvas.toBlob` produces the bounded JPEG that is uploaded.
fn photo_supported() -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    if !js_sys::Reflect::has(window.as_ref(), &JsValue::from_str("createImageBitmap"))
        .unwrap_or(false)
    {
        return false;
    }
    let Some(document) = window.document() else {
        return false;
    };
    let canvas = document
        .create_element("canvas")
        .ok()
        .and_then(|element| element.dyn_into::<HtmlCanvasElement>().ok());
    let Some(canvas) = canvas else {
        return false;
    };
    js_sys::Reflect::get(canvas.as_ref(), &JsValue::from_str("toBlob"))
        .map(|value| value.is_function())
        .unwrap_or(false)
}

/// Installs the photo picker, its hidden multi-file input, the staged-preview
/// controls and the delegated open listener of the thread.
///
/// One delegated listener on the thread serves every photo bubble, so a row
/// repaint (pagination, live refresh, read marker) never leaves a dead button
/// behind.
fn install_photo_listeners(peer: &ShellPeer, document: &Document) {
    if let Some(button) = document.get_element_by_id(view::COMPOSER_PHOTO_ID) {
        let document = document.clone();
        let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            event.prevent_default();
            if PHOTO_SEND_INFLIGHT.get() || PHOTO_STAGE_INFLIGHT.get() {
                return;
            }
            let Some(input) = document.get_element_by_id(view::COMPOSER_PHOTO_INPUT_ID) else {
                return;
            };
            let Some(input) = input.dyn_ref::<HtmlInputElement>() else {
                return;
            };
            input.click();
        });
        let _ = button.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        PHOTO_PICK_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    if let Some(input) = document.get_element_by_id(view::COMPOSER_PHOTO_INPUT_ID) {
        let document = document.clone();
        let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            event.prevent_default();
            let Some(input) = document.get_element_by_id(view::COMPOSER_PHOTO_INPUT_ID) else {
                return;
            };
            let Some(input) = input.dyn_ref::<HtmlInputElement>() else {
                return;
            };
            let files: Vec<File> = match input.files() {
                Some(list) => (0..list.length())
                    .filter_map(|index| list.item(index))
                    .collect(),
                None => Vec::new(),
            };
            // Clearing the value lets the user pick the same files again.
            input.set_value("");
            if files.is_empty() {
                return;
            }
            stage_picked_photos(&document, files);
        });
        let _ = input.add_event_listener_with_callback("change", closure.as_ref().unchecked_ref());
        PHOTO_INPUT_CHANGE.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    if let Some(list) = document.get_element_by_id(view::PHOTO_STAGE_LIST_ID) {
        let document = document.clone();
        let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            let Some(target) = event
                .target()
                .and_then(|value| value.dyn_into::<Element>().ok())
            else {
                return;
            };
            let Ok(Some(button)) = target.closest("[data-stage-remove]") else {
                return;
            };
            let Some(index) = button
                .get_attribute("data-stage-remove")
                .and_then(|raw| raw.parse::<usize>().ok())
            else {
                return;
            };
            event.prevent_default();
            remove_staged_photo(&document, index);
        });
        let _ = list.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        PHOTO_STAGE_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    if let Some(button) = document.get_element_by_id(view::PHOTO_STAGE_SEND_ID) {
        let peer = peer.clone();
        let document = document.clone();
        let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            event.prevent_default();
            start_collage_send(&peer, &document);
        });
        let _ = button.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        PHOTO_STAGE_SEND.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    if let Some(button) = document.get_element_by_id(view::PHOTO_STAGE_CLEAR_ID) {
        let document = document.clone();
        let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            event.prevent_default();
            if PHOTO_SEND_INFLIGHT.get() {
                return;
            }
            clear_photo_stage(&document);
            hide_composer_error(&document);
        });
        let _ = button.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        PHOTO_STAGE_CLEAR.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    if let Some(thread) = document.get_element_by_id(view::THREAD_ID) {
        let peer = peer.clone();
        let document = document.clone();
        let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            let Some(target) = event
                .target()
                .and_then(|value| value.dyn_into::<Element>().ok())
            else {
                return;
            };
            let Ok(Some(button)) = target.closest("[data-photo-load]") else {
                return;
            };
            let asset = button.get_attribute("data-asset").unwrap_or_default();
            if !chat::is_uuid(&asset) {
                return;
            }
            event.prevent_default();
            load_photo(&peer, &document, &asset);
        });
        let _ = thread.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        PHOTO_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
}

/// Enables or disables the photo picker and the staged-photo controls.
///
/// While one pick is being encoded or one collage is uploading, every control
/// that could change the stage is disabled and the composer is `aria-busy`.
fn set_photo_controls_enabled(document: &Document, enabled: bool) {
    for id in [
        view::COMPOSER_PHOTO_ID,
        view::PHOTO_STAGE_SEND_ID,
        view::PHOTO_STAGE_CLEAR_ID,
    ] {
        if let Some(control) = document.get_element_by_id(id) {
            if enabled {
                let _ = control.remove_attribute("disabled");
            } else {
                let _ = control.set_attribute("disabled", "");
            }
        }
    }
    if let Some(form) = document.get_element_by_id(view::COMPOSER_ID) {
        if enabled {
            let _ = form.remove_attribute("aria-busy");
        } else {
            let _ = form.set_attribute("aria-busy", "true");
        }
    }
}

/// Decodes the picked files into staged previews; the collage is sent only by
/// the explicit stage control.
///
/// A file that does not decode or exceeds the limits is skipped and reported;
/// the accepted files still reach the stage. More files than free slots are
/// capped in pick order and the cap is reported, never silently dropped.
fn stage_picked_photos(document: &Document, files: Vec<File>) {
    if PHOTO_STAGE_INFLIGHT.get() || PHOTO_SEND_INFLIGHT.get() {
        return;
    }
    let labels = ChatLabels::from_main(document);
    let staged = STAGED_PHOTOS.with(|slot| slot.borrow().len());
    let slots = chat_media::collage_slots(staged, files.len());
    if slots == 0 {
        show_composer_error(document, &photo_limit_text(&labels));
        return;
    }
    let truncated = files.len() > slots;
    let files: Vec<File> = files.into_iter().take(slots).collect();
    PHOTO_STAGE_INFLIGHT.set(true);
    set_photo_controls_enabled(document, false);
    hide_composer_error(document);
    let document = document.clone();
    spawn_local(async move {
        let mut failure: Option<PhotoFailure> = None;
        let mut accepted: Vec<StagedPhoto> = Vec::new();
        for file in files {
            // `File` is a `Blob` in the DOM; the picker checked its type/size.
            let blob: Blob = file.unchecked_into();
            if !chat_media::is_supported_photo_mime(&blob.type_()) {
                failure.get_or_insert(PhotoFailure::Unsupported);
                continue;
            }
            if blob.size() > chat_media::MAX_IMAGE_INPUT_BYTES {
                failure.get_or_insert(PhotoFailure::TooLarge);
                continue;
            }
            let encoded = match encode_photo(&blob).await {
                Ok(bytes)
                    if !bytes.is_empty() && bytes.len() <= chat_media::MAX_IMAGE_ASSET_BYTES =>
                {
                    bytes
                }
                Ok(_) => {
                    failure.get_or_insert(PhotoFailure::TooLarge);
                    continue;
                }
                Err(error) => {
                    failure.get_or_insert(error);
                    continue;
                }
            };
            let Ok(preview) = blob_from_bytes(&encoded, chat_media::PHOTO_MIME) else {
                failure.get_or_insert(PhotoFailure::Failed);
                continue;
            };
            let Ok(object_url) = Url::create_object_url_with_blob(&preview) else {
                failure.get_or_insert(PhotoFailure::Failed);
                continue;
            };
            accepted.push(StagedPhoto {
                blob: preview,
                object_url,
            });
        }
        STAGED_PHOTOS.with(|slot| slot.borrow_mut().extend(accepted));
        PHOTO_STAGE_INFLIGHT.set(false);
        render_photo_stage(&document);
        let labels = ChatLabels::from_main(&document);
        if let Some(failure) = failure {
            show_composer_error(&document, &photo_failure_text(&labels, failure));
        } else if truncated {
            show_composer_error(&document, &photo_limit_text(&labels));
        }
    });
}

/// Repaints the staged grid and its controls from [`STAGED_PHOTOS`].
fn render_photo_stage(document: &Document) {
    let labels = ChatLabels::from_main(document);
    let staged = STAGED_PHOTOS.with(|slot| slot.borrow().len());
    clear_children(document, view::PHOTO_STAGE_LIST_ID);
    if let Some(list) = document.get_element_by_id(view::PHOTO_STAGE_LIST_ID) {
        STAGED_PHOTOS.with(|slot| {
            let staged_photos = slot.borrow();
            for (index, photo) in staged_photos.iter().enumerate() {
                let Some(item) = create(document, "li", "flora-chat__photo-stage-item") else {
                    continue;
                };
                if let Some(image) = create(document, "img", "flora-chat__photo-stage-image") {
                    let _ = image.set_attribute("src", &photo.object_url);
                    let _ = image.set_attribute("alt", "");
                    let _ = item.append_child(&image);
                }
                let label = chat::fill_placeholders(
                    &labels.photo_preview_item,
                    &[
                        ("index", &(index + 1).to_string()),
                        ("count", &staged.to_string()),
                    ],
                );
                append_text(document, &item, "span", "flora-visually-hidden", &label);
                if let Some(button) = create(document, "button", "flora-chat__photo-stage-remove") {
                    let _ = button.set_attribute("type", "button");
                    let _ = button.set_attribute("data-stage-remove", &index.to_string());
                    let _ = button.set_attribute(
                        "aria-label",
                        &format!("{} {}", labels.photo_remove, index + 1),
                    );
                    button.set_text_content(Some(&labels.photo_remove));
                    let _ = item.append_child(&button);
                }
                let _ = list.append_child(&item);
            }
        });
    }
    toggle_hidden(document, view::PHOTO_STAGE_ID, staged == 0);
    if let Some(button) = document.get_element_by_id(view::PHOTO_STAGE_SEND_ID) {
        let label = if staged == 1 {
            labels.photo_send.clone()
        } else {
            chat::fill_placeholders(&labels.photo_send_many, &[("count", &staged.to_string())])
        };
        button.set_text_content(Some(&label));
    }
    let busy = PHOTO_SEND_INFLIGHT.get() || PHOTO_STAGE_INFLIGHT.get();
    set_photo_controls_enabled(document, !busy);
}

/// Removes one staged photo and revokes its preview URL.
fn remove_staged_photo(document: &Document, index: usize) {
    if PHOTO_SEND_INFLIGHT.get() || PHOTO_STAGE_INFLIGHT.get() {
        return;
    }
    let removed = STAGED_PHOTOS.with(|slot| {
        let mut staged = slot.borrow_mut();
        (index < staged.len()).then(|| staged.remove(index))
    });
    if let Some(photo) = removed {
        let _ = Url::revoke_object_url(&photo.object_url);
    }
    render_photo_stage(document);
}

/// Drops every staged photo and revokes its preview URL.
fn clear_staged_photos() {
    STAGED_PHOTOS.with(|slot| {
        for photo in slot.borrow_mut().drain(..) {
            let _ = Url::revoke_object_url(&photo.object_url);
        }
    });
}

/// Drops the stage and repaints it empty (conversation switch, lock, send).
fn clear_photo_stage(document: &Document) {
    clear_staged_photos();
    render_photo_stage(document);
}

/// Uploads every staged photo, then sends them as one collage message.
fn start_collage_send(peer: &ShellPeer, document: &Document) {
    if PHOTO_SEND_INFLIGHT.get() || PHOTO_STAGE_INFLIGHT.get() {
        return;
    }
    let labels = ChatLabels::from_main(document);
    let blobs: Vec<Blob> = STAGED_PHOTOS.with(|slot| {
        slot.borrow()
            .iter()
            .map(|photo| photo.blob.clone())
            .collect()
    });
    if blobs.is_empty() {
        return;
    }
    let Some(token) = TOKEN.with(|slot| slot.borrow().clone()) else {
        show_composer_error(document, &labels.composer_error);
        return;
    };
    let Some(conversation) = SELECTED.with(|slot| slot.borrow().clone()) else {
        show_composer_error(document, &labels.composer_error);
        return;
    };
    let Some(peer_uuid) = SELECTED_PEER.with(|slot| slot.borrow().clone()) else {
        show_composer_error(document, &labels.composer_error);
        return;
    };
    let Some(viewer) = IDENTITY.with(|slot| slot.borrow().clone()) else {
        show_composer_error(document, &labels.composer_error);
        return;
    };
    if FSCP.with(|slot| slot.borrow().is_none()) {
        show_composer_error(document, &labels.composer_error);
        return;
    }
    PHOTO_SEND_INFLIGHT.set(true);
    set_photo_controls_enabled(document, false);
    hide_composer_error(document);
    let revision = revision();
    let peer = peer.clone();
    let document = document.clone();
    spawn_local(async move {
        let outcome = send_collage(&peer, &token, &conversation, &peer_uuid, &viewer, &blobs).await;
        PHOTO_SEND_INFLIGHT.set(false);
        if outcome.is_ok() {
            clear_photo_stage(&document);
            hide_composer_error(&document);
        }
        if !same_revision(revision) {
            return;
        }
        render_photo_stage(&document);
        set_photo_controls_enabled(&document, true);
        match outcome {
            Ok(()) => {
                let labels = ChatLabels::from_main(&document);
                load_thread(&peer, &document, &conversation, &labels, false).await;
                load_conversations(&peer, &document, false).await;
                probe_unread(&peer, &document).await;
            }
            Err(PhotoFailure::Unauthorized) => end_session(&document, &peer),
            Err(failure) => {
                let labels = ChatLabels::from_main(&document);
                show_composer_error(&document, &photo_failure_text(&labels, failure));
            }
        }
    });
}

async fn send_collage(
    peer: &ShellPeer,
    token: &str,
    conversation_uuid: &str,
    peer_uuid: &str,
    viewer: &str,
    blobs: &[Blob],
) -> Result<(), PhotoFailure> {
    // Fail before uploading anything when the peer publishes no usable key.
    let receiver_key = match peer_agreement_key(peer, token, peer_uuid).await {
        Ok(key) => key,
        Err(SendFailure::Unauthorized) => return Err(PhotoFailure::Unauthorized),
        Err(SendFailure::Failed) | Err(SendFailure::PeerNoKeys) => {
            return Err(PhotoFailure::Failed);
        }
    };
    let mut uploaded: Vec<UploadedPhoto> = Vec::with_capacity(blobs.len());
    for blob in blobs {
        let bytes = blob_bytes(blob).await.map_err(|()| PhotoFailure::Failed)?;
        if bytes.is_empty() || bytes.len() > chat_media::MAX_IMAGE_ASSET_BYTES {
            return Err(PhotoFailure::TooLarge);
        }
        let key =
            chat_media::AssetKey::random(&mut WebSecureRandom).map_err(|_| PhotoFailure::Failed)?;
        let ciphertext = key.encrypt(&bytes).map_err(|_| PhotoFailure::Failed)?;
        let cipher_blob = blob_from_bytes(&ciphertext, "application/octet-stream")
            .map_err(|()| PhotoFailure::Failed)?;
        let uploaded_asset = upload_image_asset(peer, token, peer_uuid, &cipher_blob).await?;
        uploaded.push(UploadedPhoto {
            asset_uuid: uploaded_asset.image_asset_uuid,
            key_base64_url: key.key_base64_url(),
            nonce_base64_url: key.nonce_base64_url(),
        });
    }
    let created_at = js_sys::Date::new_0()
        .to_iso_string()
        .as_string()
        .unwrap_or_default();
    let images: Vec<chat_crypto::ImageAssetInput<'_>> = uploaded
        .iter()
        .map(|photo| chat_crypto::ImageAssetInput {
            asset_uuid: &photo.asset_uuid,
            content_type: chat_media::PHOTO_MIME,
            key_base64_url: &photo.key_base64_url,
            nonce_base64_url: &photo.nonce_base64_url,
        })
        .collect();
    let wire = FSCP.with(|slot| {
        let guard = slot.borrow();
        let material = guard.as_ref().ok_or(PhotoFailure::Failed)?;
        chat_crypto::build_image_collage_wire(
            &mut WebSecureRandom,
            material,
            Uuid::now_v7(),
            Uuid::now_v7(),
            viewer,
            peer_uuid,
            &receiver_key,
            &created_at,
            &images,
        )
        .map_err(|_| PhotoFailure::Failed)
    })?;
    let asset_uuids: Vec<String> = uploaded
        .iter()
        .map(|photo| photo.asset_uuid.clone())
        .collect();
    let url = chat::send_message_url(&peer.origin, conversation_uuid)
        .map_err(|_| PhotoFailure::Failed)?;
    let request_body = chat::send_message_request(&wire, &asset_uuids, None, None);
    let body = serde_json::to_string(&request_body).map_err(|_| PhotoFailure::Failed)?;
    match request("POST", &url, token, Some(&body)).await {
        Ok((200, response)) if chat::parse_send_result(200, &response).is_ok() => Ok(()),
        Ok((401, _)) => Err(PhotoFailure::Unauthorized),
        _ => Err(PhotoFailure::Failed),
    }
}

fn photo_failure_text(labels: &ChatLabels, failure: PhotoFailure) -> String {
    match failure {
        PhotoFailure::TooLarge => labels.photo_too_large.clone(),
        PhotoFailure::Unsupported => labels.photo_unsupported.clone(),
        PhotoFailure::Unauthorized | PhotoFailure::Failed => labels.composer_error.clone(),
    }
}

fn photo_limit_text(labels: &ChatLabels) -> String {
    chat::fill_placeholders(
        &labels.photo_limit,
        &[("count", &chat_media::MAX_COLLAGE_PHOTOS.to_string())],
    )
}

/// Re-encodes a picked photo into a bounded JPEG.
///
/// The canvas pass strips metadata (EXIF/GPS), applies the EXIF orientation
/// through `createImageBitmap` and keeps the encrypted asset well under the
/// server ceiling; the sender's original bytes never leave the browser.
async fn encode_photo(blob: &Blob) -> Result<Vec<u8>, PhotoFailure> {
    let window = web_sys::window().ok_or(PhotoFailure::Failed)?;
    let document = window.document().ok_or(PhotoFailure::Failed)?;
    let bitmap = JsFuture::from(
        window
            .create_image_bitmap_with_blob(blob)
            .map_err(|_| PhotoFailure::Unsupported)?,
    )
    .await
    .map_err(|_| PhotoFailure::Unsupported)?
    .dyn_into::<ImageBitmap>()
    .map_err(|_| PhotoFailure::Unsupported)?;
    let (width, height) =
        chat_media::scale_dimensions(bitmap.width(), bitmap.height(), chat_media::IMAGE_MAX_EDGE);
    let canvas = document
        .create_element("canvas")
        .ok()
        .and_then(|element| element.dyn_into::<HtmlCanvasElement>().ok())
        .ok_or(PhotoFailure::Failed)?;
    canvas.set_width(width);
    canvas.set_height(height);
    let context = canvas
        .get_context("2d")
        .ok()
        .flatten()
        .and_then(|object| object.dyn_into::<CanvasRenderingContext2d>().ok())
        .ok_or(PhotoFailure::Failed)?;
    context
        .draw_image_with_image_bitmap_and_dw_and_dh(
            &bitmap,
            0.0,
            0.0,
            f64::from(width),
            f64::from(height),
        )
        .map_err(|_| PhotoFailure::Failed)?;
    bitmap.close();
    let jpeg = canvas_to_jpeg(&canvas).await?;
    blob_bytes(&jpeg).await.map_err(|()| PhotoFailure::Failed)
}

/// Encodes the canvas as JPEG with the configured quality.
async fn canvas_to_jpeg(canvas: &HtmlCanvasElement) -> Result<Blob, PhotoFailure> {
    let options = js_sys::Object::new();
    js_sys::Reflect::set(
        &options,
        &JsValue::from_str("quality"),
        &JsValue::from_f64(chat_media::IMAGE_JPEG_QUALITY),
    )
    .map_err(|_| PhotoFailure::Failed)?;
    let promise = js_sys::Promise::new(&mut |resolve, reject| {
        let reject_error = reject.clone();
        let callback = Closure::once_into_js(move |blob: Option<Blob>| match blob {
            Some(blob) => {
                let _ = resolve.call1(&JsValue::NULL, blob.as_ref());
            }
            None => {
                let _ = reject.call1(&JsValue::NULL, &JsValue::from_str("photo encode"));
            }
        });
        if let Err(error) = canvas.to_blob_with_type_and_encoder_options(
            callback.unchecked_ref(),
            chat_media::PHOTO_MIME,
            options.as_ref(),
        ) {
            let _ = reject_error.call1(&JsValue::NULL, &error);
        }
    });
    JsFuture::from(promise)
        .await
        .map_err(|_| PhotoFailure::Failed)?
        .dyn_into::<Blob>()
        .map_err(|_| PhotoFailure::Failed)
}

/// Uploads the AES-GCM ciphertext as one multipart field.
async fn upload_image_asset(
    peer: &ShellPeer,
    token: &str,
    peer_uuid: &str,
    ciphertext: &Blob,
) -> Result<UploadImageAssetResultDto, PhotoFailure> {
    let url = chat::image_upload_url(&peer.origin).map_err(|_| PhotoFailure::Failed)?;
    let window = web_sys::window().ok_or(PhotoFailure::Failed)?;
    let form = FormData::new().map_err(|_| PhotoFailure::Failed)?;
    form.append_with_str("toUserUuid", peer_uuid)
        .map_err(|_| PhotoFailure::Failed)?;
    form.append_with_str("contentType", chat_media::PHOTO_MIME)
        .map_err(|_| PhotoFailure::Failed)?;
    form.append_with_blob_and_filename("file", ciphertext, "photo")
        .map_err(|_| PhotoFailure::Failed)?;
    let headers = Headers::new().map_err(|_| PhotoFailure::Failed)?;
    headers
        .set("authorization", &format!("Bearer {token}"))
        .map_err(|_| PhotoFailure::Failed)?;
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_mode(web_sys::RequestMode::Cors);
    init.set_credentials(web_sys::RequestCredentials::Omit);
    init.set_headers_headers(&headers);
    init.set_body(form.as_ref());
    let request = Request::new_with_str_and_init(&url, &init).map_err(|_| PhotoFailure::Failed)?;
    let response = JsFuture::from(window.fetch_with_request(&request))
        .await
        .map_err(|_| PhotoFailure::Failed)?
        .dyn_into::<Response>()
        .map_err(|_| PhotoFailure::Failed)?;
    let status = response.status();
    let text = JsFuture::from(response.text().map_err(|_| PhotoFailure::Failed)?)
        .await
        .map_err(|_| PhotoFailure::Failed)?
        .as_string()
        .unwrap_or_default();
    match status {
        200 => serde_json::from_str::<UploadImageAssetResultDto>(&text)
            .map_err(|_| PhotoFailure::Failed),
        401 => Err(PhotoFailure::Unauthorized),
        _ => Err(PhotoFailure::Failed),
    }
}

/// Finds the photo metadata of an asset in the painted thread rows.
fn photo_row(asset_uuid: &str) -> Option<chat::ImageMessage> {
    THREAD_ROWS.with(|slot| {
        slot.borrow()
            .iter()
            .find_map(|row| {
                row.images
                    .iter()
                    .find(|image| image.asset_uuid == asset_uuid)
            })
            .cloned()
    })
}

/// Cached object URL of an already opened photo.
pub(crate) fn cached_photo_url(asset_uuid: &str) -> Option<String> {
    PHOTO_MEDIA.with(|slot| {
        slot.borrow()
            .iter()
            .find(|entry| entry.asset_uuid == asset_uuid)
            .map(|entry| entry.object_url.clone())
    })
}

fn photo_cell(document: &Document, asset_uuid: &str) -> Option<Element> {
    document
        .query_selector(&format!("[data-photo][data-asset=\"{asset_uuid}\"]"))
        .ok()
        .flatten()
}

/// Paints one decrypted photo into every cell of its asset.
fn paint_photo(document: &Document, asset_uuid: &str, object_url: &str) {
    let Some(cell) = photo_cell(document, asset_uuid) else {
        return;
    };
    let _ = cell.set_attribute("data-state", "ready");
    if let Ok(Some(button)) = cell.query_selector("[data-photo-load]") {
        let _ = button.set_attribute("hidden", "");
        let _ = button.set_attribute("disabled", "");
    }
    if let Ok(Some(image)) = cell.query_selector("[data-photo-image]") {
        let _ = image.set_attribute("src", object_url);
        let _ = image.remove_attribute("hidden");
    }
    if let Ok(Some(status)) = cell.query_selector("[data-photo-status]") {
        let node: &web_sys::Node = status.as_ref();
        node.set_text_content(Some(""));
        let _ = status.set_attribute("hidden", "");
    }
}

/// Returns one cell to the “open photo” state after its object URL is revoked.
fn reset_photo_cell(document: &Document, asset_uuid: &str) {
    let Some(cell) = photo_cell(document, asset_uuid) else {
        return;
    };
    let _ = cell.set_attribute("data-state", "idle");
    if let Ok(Some(image)) = cell.query_selector("[data-photo-image]") {
        let _ = image.remove_attribute("src");
        let _ = image.set_attribute("hidden", "");
    }
    if let Ok(Some(button)) = cell.query_selector("[data-photo-load]") {
        let _ = button.remove_attribute("hidden");
        let _ = button.remove_attribute("disabled");
    }
}

/// Turns one photo bubble into its localized error state.
fn show_photo_error(document: &Document, asset_uuid: &str, label: &str) {
    let Some(cell) = photo_cell(document, asset_uuid) else {
        return;
    };
    let _ = cell.set_attribute("data-state", "error");
    if let Ok(Some(button)) = cell.query_selector("[data-photo-load]") {
        let _ = button.set_attribute("hidden", "");
        let _ = button.set_attribute("disabled", "");
    }
    if let Ok(Some(status)) = cell.query_selector("[data-photo-status]") {
        let node: &web_sys::Node = status.as_ref();
        node.set_text_content(Some(label));
        let _ = status.remove_attribute("hidden");
    }
}

/// Fetches, decrypts and paints one photo on first open.
fn load_photo(peer: &ShellPeer, document: &Document, asset_uuid: &str) {
    if cached_photo_url(asset_uuid).is_some() {
        return;
    }
    let labels = ChatLabels::from_main(document);
    let Some(image) = photo_row(asset_uuid) else {
        return;
    };
    if !chat_media::is_renderable_photo_mime(&image.content_type) {
        show_photo_error(document, asset_uuid, &labels.photo_unsupported);
        return;
    }
    let Some(token) = TOKEN.with(|slot| slot.borrow().clone()) else {
        return;
    };
    if let Some(cell) = photo_cell(document, asset_uuid) {
        let _ = cell.set_attribute("data-state", "loading");
        if let Ok(Some(button)) = cell.query_selector("[data-photo-load]") {
            let _ = button.set_attribute("disabled", "");
        }
    }
    let peer = peer.clone();
    let document = document.clone();
    let asset = asset_uuid.to_string();
    spawn_local(async move {
        let bytes = match fetch_asset_bytes(
            &match chat::image_asset_url(&peer.origin, &asset) {
                Ok(url) => url,
                Err(_) => {
                    let labels = ChatLabels::from_main(&document);
                    show_photo_error(&document, &asset, &labels.photo_unavailable);
                    return;
                }
            },
            &token,
        )
        .await
        {
            Ok(bytes) => bytes,
            Err(VoiceFailure::Unauthorized) => {
                end_session(&document, &peer);
                return;
            }
            Err(VoiceFailure::Failed) => {
                let labels = ChatLabels::from_main(&document);
                show_photo_error(&document, &asset, &labels.photo_unavailable);
                return;
            }
        };
        let plaintext =
            match chat_media::AssetKey::from_base64(&image.key_base64_url, &image.nonce_base64_url)
                .and_then(|key| key.decrypt(&bytes))
            {
                Ok(plaintext) => plaintext,
                Err(_) => {
                    let labels = ChatLabels::from_main(&document);
                    show_photo_error(&document, &asset, &labels.photo_unavailable);
                    return;
                }
            };
        let mime = chat_media::photo_mime(&image.content_type);
        let Ok(blob) = blob_from_bytes(&plaintext, mime) else {
            let labels = ChatLabels::from_main(&document);
            show_photo_error(&document, &asset, &labels.photo_unavailable);
            return;
        };
        let Ok(url) = Url::create_object_url_with_blob(&blob) else {
            let labels = ChatLabels::from_main(&document);
            show_photo_error(&document, &asset, &labels.photo_unavailable);
            return;
        };
        paint_photo(&document, &asset, &url);
        PHOTO_MEDIA.with(|slot| {
            let mut guard = slot.borrow_mut();
            guard.push(PhotoMedia {
                asset_uuid: asset.clone(),
                object_url: url,
            });
            while guard.len() > PHOTO_MEDIA_CACHE {
                let evicted = guard.remove(0);
                reset_photo_cell(&document, &evicted.asset_uuid);
                let _ = Url::revoke_object_url(&evicted.object_url);
            }
        });
    });
}

/// Revokes every decrypted photo of the thread (lock, logout, conversation
/// switch). Painted cells are dropped with the thread DOM.
fn clear_photos() {
    PHOTO_MEDIA.with(|slot| {
        let mut guard = slot.borrow_mut();
        for entry in guard.drain(..) {
            let _ = Url::revoke_object_url(&entry.object_url);
        }
    });
}

/// Appends the photo grid of one message.
///
/// Bars are classed instead of styled inline: the CSP forbids `style-src-attr`,
/// so the sizes live in the shell stylesheet. A photo already open in this
/// thread is painted from the object-URL cache; everything else waits for the
/// user, so opening a thread never downloads every photo at once.
fn append_photos(
    document: &Document,
    parent: &Element,
    images: &[chat::ImageMessage],
    labels: &ChatLabels,
) {
    if images.is_empty() {
        return;
    }
    let Some(grid) = create(document, "div", "flora-chat__photos") else {
        return;
    };
    let _ = grid.set_attribute("data-photos", "");
    let total = images.len();
    for (index, image) in images.iter().enumerate() {
        let Some(cell) = create(document, "div", "flora-chat__photo") else {
            continue;
        };
        let _ = cell.set_attribute("data-photo", "");
        let _ = cell.set_attribute("data-asset", &image.asset_uuid);
        let cell_label = if total > 1 {
            chat::fill_placeholders(
                &labels.photo_preview_item,
                &[
                    ("index", &(index + 1).to_string()),
                    ("count", &total.to_string()),
                ],
            )
        } else {
            labels.photo_preview.clone()
        };
        append_text(
            document,
            &cell,
            "span",
            "flora-visually-hidden",
            &cell_label,
        );
        let renderable = chat_media::is_renderable_photo_mime(&image.content_type);
        let button = create(document, "button", "flora-chat__photo-load");
        if let Some(button) = &button {
            let _ = button.set_attribute("type", "button");
            let _ = button.set_attribute("data-photo-load", "");
            let _ = button.set_attribute("data-asset", &image.asset_uuid);
            let open_label = if total > 1 {
                chat::fill_placeholders(
                    &labels.photo_load_item,
                    &[
                        ("index", &(index + 1).to_string()),
                        ("count", &total.to_string()),
                    ],
                )
            } else {
                labels.photo_load.clone()
            };
            button.set_text_content(Some(&open_label));
            if !renderable {
                let _ = button.set_attribute("hidden", "");
                let _ = button.set_attribute("disabled", "");
            }
            let _ = cell.append_child(button);
        }
        if let Some(image_element) = create(document, "img", "flora-chat__photo-image") {
            let _ = image_element.set_attribute("alt", "");
            let _ = image_element.set_attribute("data-photo-image", "");
            let _ = image_element.set_attribute("hidden", "");
            let _ = cell.append_child(&image_element);
        }
        let status = create(document, "p", "flora-chat__photo-status");
        if let Some(status) = &status {
            let _ = status.set_attribute("role", "status");
            let _ = status.set_attribute("data-photo-status", "");
            let _ = status.set_attribute("hidden", "");
            let _ = cell.append_child(status);
        }
        if !renderable {
            let _ = cell.set_attribute("data-state", "error");
            if let Some(status) = &status {
                let node: &web_sys::Node = status.as_ref();
                node.set_text_content(Some(&labels.photo_unsupported));
                let _ = status.remove_attribute("hidden");
            }
        } else if let Some(url) = cached_photo_url(&image.asset_uuid) {
            let _ = cell.set_attribute("data-state", "ready");
            if let Some(button) = &button {
                let _ = button.set_attribute("hidden", "");
                let _ = button.set_attribute("disabled", "");
            }
            if let Ok(Some(image_element)) = cell.query_selector("[data-photo-image]") {
                let _ = image_element.set_attribute("src", &url);
                let _ = image_element.remove_attribute("hidden");
            }
        } else {
            let _ = cell.set_attribute("data-state", "idle");
        }
        let _ = grid.append_child(&cell);
    }
    let _ = parent.append_child(&grid);
}

// ── Video messages (`P6-2p`) ────────────────────────────────────────────────────

/// Why a video could not be probed, encoded, encrypted or sent.
enum VideoFailure {
    Unauthorized,
    TooLarge,
    TooLong,
    Unsupported,
    Failed,
}

/// One prepared clip, ready to encrypt and send.
struct PreparedVideo {
    bytes: Vec<u8>,
    content_type: String,
    duration_ms: u64,
    width: u32,
    height: u32,
}

/// Whether this browser has a media element the picker can probe.
fn video_supported() -> bool {
    web_sys::window().is_some()
}

/// Reveals the video control once the composer is usable.
fn reveal_video_control(document: &Document) {
    toggle_hidden(document, view::COMPOSER_VIDEO_ID, !video_supported());
}

/// Installs the video picker, its hidden file input and the delegated open
/// listener of the thread.
fn install_video_listeners(peer: &ShellPeer, document: &Document) {
    if let Some(button) = document.get_element_by_id(view::COMPOSER_VIDEO_ID) {
        let document = document.clone();
        let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            event.prevent_default();
            let Some(input) = document.get_element_by_id(view::COMPOSER_VIDEO_INPUT_ID) else {
                return;
            };
            let Some(input) = input.dyn_ref::<HtmlInputElement>() else {
                return;
            };
            input.click();
        });
        let _ = button.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        VIDEO_PICK_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    if let Some(input) = document.get_element_by_id(view::COMPOSER_VIDEO_INPUT_ID) {
        let peer = peer.clone();
        let document = document.clone();
        let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            event.prevent_default();
            let Some(input) = document.get_element_by_id(view::COMPOSER_VIDEO_INPUT_ID) else {
                return;
            };
            let Some(input) = input.dyn_ref::<HtmlInputElement>() else {
                return;
            };
            let file: Option<File> = input.files().and_then(|files| files.item(0));
            // Clearing the value lets the user pick the same file again.
            input.set_value("");
            let Some(file) = file else {
                return;
            };
            start_video_send(&peer, &document, file);
        });
        let _ = input.add_event_listener_with_callback("change", closure.as_ref().unchecked_ref());
        VIDEO_INPUT_CHANGE.with(|slot| *slot.borrow_mut() = Some(closure));
    }
    if let Some(thread) = document.get_element_by_id(view::THREAD_ID) {
        let peer = peer.clone();
        let document = document.clone();
        let closure = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            let Some(target) = event
                .target()
                .and_then(|value| value.dyn_into::<Element>().ok())
            else {
                return;
            };
            let Ok(Some(button)) = target.closest("[data-video-load]") else {
                return;
            };
            let asset = button.get_attribute("data-asset").unwrap_or_default();
            if !chat::is_uuid(&asset) {
                return;
            }
            event.prevent_default();
            load_video(&peer, &document, &asset);
        });
        let _ = thread.add_event_listener_with_callback("click", closure.as_ref().unchecked_ref());
        VIDEO_CLICK.with(|slot| *slot.borrow_mut() = Some(closure));
    }
}

fn set_video_picker_enabled(document: &Document, enabled: bool) {
    if let Some(button) = document.get_element_by_id(view::COMPOSER_VIDEO_ID) {
        if enabled {
            let _ = button.remove_attribute("disabled");
        } else {
            let _ = button.set_attribute("disabled", "");
        }
    }
    if let Some(form) = document.get_element_by_id(view::COMPOSER_ID) {
        if enabled {
            let _ = form.remove_attribute("aria-busy");
        } else {
            let _ = form.set_attribute("aria-busy", "true");
        }
    }
}

/// Picks one clip, prepares it, encrypts it and sends it.
fn start_video_send(peer: &ShellPeer, document: &Document, file: File) {
    if VIDEO_SEND_INFLIGHT.get() {
        return;
    }
    let labels = ChatLabels::from_main(document);
    let Some(token) = TOKEN.with(|slot| slot.borrow().clone()) else {
        show_composer_error(document, &labels.composer_error);
        return;
    };
    let Some(conversation) = SELECTED.with(|slot| slot.borrow().clone()) else {
        show_composer_error(document, &labels.composer_error);
        return;
    };
    let Some(peer_uuid) = SELECTED_PEER.with(|slot| slot.borrow().clone()) else {
        show_composer_error(document, &labels.composer_error);
        return;
    };
    let Some(viewer) = IDENTITY.with(|slot| slot.borrow().clone()) else {
        show_composer_error(document, &labels.composer_error);
        return;
    };
    if FSCP.with(|slot| slot.borrow().is_none()) {
        show_composer_error(document, &labels.composer_error);
        return;
    }
    // `File` is a `Blob` in the DOM; the picker checked its type and size.
    let name = file.name();
    let blob: Blob = file.unchecked_into();
    let Some(mime) = video_input_mime(&blob.type_(), &name) else {
        show_composer_error(document, &labels.video_unsupported);
        return;
    };
    if blob.size() > chat_media::MAX_VIDEO_INPUT_BYTES {
        show_composer_error(document, &labels.video_too_large);
        return;
    }
    VIDEO_SEND_INFLIGHT.set(true);
    set_video_picker_enabled(document, false);
    hide_composer_error(document);
    let revision = revision();
    let peer = peer.clone();
    let document = document.clone();
    spawn_local(async move {
        let outcome = send_video(
            &peer,
            &token,
            &conversation,
            &peer_uuid,
            &viewer,
            &blob,
            &mime,
        )
        .await;
        VIDEO_SEND_INFLIGHT.set(false);
        if !same_revision(revision) {
            return;
        }
        set_video_picker_enabled(&document, true);
        let labels = ChatLabels::from_main(&document);
        match outcome {
            Ok(()) => {
                hide_composer_error(&document);
                load_thread(&peer, &document, &conversation, &labels, false).await;
                load_conversations(&peer, &document, false).await;
                probe_unread(&peer, &document).await;
            }
            Err(VideoFailure::Unauthorized) => end_session(&document, &peer),
            Err(VideoFailure::TooLarge) => {
                show_composer_error(&document, &labels.video_too_large);
            }
            Err(VideoFailure::TooLong) => {
                show_composer_error(&document, &labels.video_too_long);
            }
            Err(VideoFailure::Unsupported) => {
                show_composer_error(&document, &labels.video_unsupported);
            }
            Err(VideoFailure::Failed) => {
                show_composer_error(&document, &labels.composer_error);
            }
        }
    });
}

/// Picker MIME: the declared type when accepted, otherwise the file extension.
fn video_input_mime(declared: &str, name: &str) -> Option<String> {
    if chat_media::is_supported_video_mime(declared) {
        return Some(
            declared
                .split(';')
                .next()
                .unwrap_or(declared)
                .trim()
                .to_lowercase(),
        );
    }
    let name = name.trim().to_lowercase();
    let extension = name.rsplit('/').next().unwrap_or(&name);
    let mime = if extension.ends_with(".mp4") || extension.ends_with(".m4v") {
        "video/mp4"
    } else if extension.ends_with(".mov") {
        "video/quicktime"
    } else if extension.ends_with(".webm") {
        "video/webm"
    } else {
        return None;
    };
    Some(mime.to_string())
}

async fn send_video(
    peer: &ShellPeer,
    token: &str,
    conversation_uuid: &str,
    peer_uuid: &str,
    viewer: &str,
    blob: &Blob,
    mime: &str,
) -> Result<(), VideoFailure> {
    let prepared = prepare_video(blob, mime).await?;
    if prepared.bytes.is_empty() || prepared.bytes.len() as u64 > chat_media::MAX_VIDEO_SEND_BYTES {
        return Err(VideoFailure::TooLarge);
    }
    let key =
        chat_media::AssetKey::random(&mut WebSecureRandom).map_err(|_| VideoFailure::Failed)?;
    let ciphertext = key
        .encrypt(&prepared.bytes)
        .map_err(|_| VideoFailure::Failed)?;
    let cipher_blob = blob_from_bytes(&ciphertext, "application/octet-stream")
        .map_err(|()| VideoFailure::Failed)?;
    let uploaded = upload_video_asset(
        peer,
        token,
        peer_uuid,
        &cipher_blob,
        prepared.duration_ms,
        &prepared.content_type,
    )
    .await?;
    let asset_uuid = uploaded.video_asset_uuid.clone();
    let receiver_key = match peer_agreement_key(peer, token, peer_uuid).await {
        Ok(key) => key,
        Err(SendFailure::Unauthorized) => return Err(VideoFailure::Unauthorized),
        Err(SendFailure::Failed) | Err(SendFailure::PeerNoKeys) => {
            return Err(VideoFailure::Failed);
        }
    };
    let created_at = js_sys::Date::new_0()
        .to_iso_string()
        .as_string()
        .unwrap_or_default();
    let key_base64_url = key.key_base64_url();
    let nonce_base64_url = key.nonce_base64_url();
    let wire = FSCP.with(|slot| {
        let guard = slot.borrow();
        let material = guard.as_ref().ok_or(VideoFailure::Failed)?;
        chat_crypto::build_video_wire(
            &mut WebSecureRandom,
            material,
            Uuid::now_v7(),
            Uuid::now_v7(),
            viewer,
            peer_uuid,
            &receiver_key,
            &created_at,
            &chat_crypto::VideoAssetInput {
                asset_uuid: &asset_uuid,
                content_type: &prepared.content_type,
                duration_ms: prepared.duration_ms,
                width: prepared.width,
                height: prepared.height,
                key_base64_url: &key_base64_url,
                nonce_base64_url: &nonce_base64_url,
            },
        )
        .map_err(|_| VideoFailure::Failed)
    })?;
    let url = chat::send_message_url(&peer.origin, conversation_uuid)
        .map_err(|_| VideoFailure::Failed)?;
    let request_body = chat::send_message_request(&wire, &[], Some(&asset_uuid), None);
    let body = serde_json::to_string(&request_body).map_err(|_| VideoFailure::Failed)?;
    match request("POST", &url, token, Some(&body)).await {
        Ok((200, response)) if chat::parse_send_result(200, &response).is_ok() => Ok(()),
        Ok((401, _)) => Err(VideoFailure::Unauthorized),
        _ => Err(VideoFailure::Failed),
    }
}

/// Probes metadata and, when needed, re-encodes the clip on a canvas.
async fn prepare_video(blob: &Blob, mime: &str) -> Result<PreparedVideo, VideoFailure> {
    let url = Url::create_object_url_with_blob(blob).map_err(|_| VideoFailure::Failed)?;
    let probed = probe_video(&url).await;
    let (duration_ms, width, height) = match probed {
        Ok(probed) => probed,
        Err(failure) => {
            let _ = Url::revoke_object_url(&url);
            return Err(failure);
        }
    };
    if duration_ms > chat_media::MAX_VIDEO_DURATION_MS {
        let _ = Url::revoke_object_url(&url);
        return Err(VideoFailure::TooLong);
    }
    let size = blob.size() as u64;
    if !chat_media::video_needs_transcode(mime, size) {
        let bytes = blob_bytes(blob).await.map_err(|()| VideoFailure::Failed);
        let _ = Url::revoke_object_url(&url);
        return Ok(PreparedVideo {
            bytes: bytes?,
            content_type: mime.to_string(),
            duration_ms,
            width,
            height,
        });
    }
    let recorder_mime = match pick_video_recorder_mime() {
        Some(mime) => mime,
        None => {
            // A small clip that is already a browser container can still be
            // sent as is; anything larger needs the re-encoder.
            if size > chat_media::MAX_VIDEO_SEND_BYTES {
                let _ = Url::revoke_object_url(&url);
                return Err(VideoFailure::TooLarge);
            }
            let bytes = blob_bytes(blob).await.map_err(|()| VideoFailure::Failed);
            let _ = Url::revoke_object_url(&url);
            return Ok(PreparedVideo {
                bytes: bytes?,
                content_type: mime.to_string(),
                duration_ms,
                width,
                height,
            });
        }
    };
    let outcome = transcode_video(&url, width, height, &recorder_mime).await;
    let _ = Url::revoke_object_url(&url);
    let (bytes, width, height) = outcome?;
    if bytes.is_empty() {
        return Err(VideoFailure::Failed);
    }
    if bytes.len() as u64 > chat_media::MAX_VIDEO_SEND_BYTES {
        return Err(VideoFailure::TooLarge);
    }
    Ok(PreparedVideo {
        bytes,
        content_type: video_base_type(&recorder_mime).to_string(),
        duration_ms,
        width,
        height,
    })
}

/// Reads duration and dimensions from a detached `<video>` element.
async fn probe_video(url: &str) -> Result<(u64, u32, u32), VideoFailure> {
    let window = web_sys::window().ok_or(VideoFailure::Failed)?;
    let document = window.document().ok_or(VideoFailure::Failed)?;
    let element = document
        .create_element("video")
        .map_err(|_| VideoFailure::Failed)?;
    let video = element
        .dyn_into::<HtmlVideoElement>()
        .map_err(|_| VideoFailure::Failed)?;
    video.set_preload("metadata");
    video.set_muted(true);
    let promise = media_event_promise(&video, "loadedmetadata");
    video.set_src(url);
    JsFuture::from(promise)
        .await
        .map_err(|_| VideoFailure::Unsupported)?;
    let duration_ms = chat_media::video_duration_ms(video.duration());
    let width = video.video_width();
    let height = video.video_height();
    video.set_src("");
    Ok((duration_ms, width, height))
}

/// First `MediaRecorder` video container this browser accepts.
fn pick_video_recorder_mime() -> Option<String> {
    if !js_sys::Reflect::has(
        web_sys::window()?.as_ref(),
        &JsValue::from_str("MediaRecorder"),
    )
    .unwrap_or(false)
    {
        return None;
    }
    chat_media::VIDEO_RECORDER_MIMES
        .iter()
        .find(|mime| MediaRecorder::is_type_supported(mime))
        .map(|mime| (*mime).to_string())
}

fn video_base_type(mime: &str) -> &str {
    mime.split(';').next().unwrap_or(mime).trim()
}

/// Re-encodes the clip in real time: canvas frames plus a Web Audio destination
/// feed one `MediaRecorder`; the source audio never reaches the speakers.
async fn transcode_video(
    url: &str,
    width: u32,
    height: u32,
    recorder_mime: &str,
) -> Result<(Vec<u8>, u32, u32), VideoFailure> {
    let window = web_sys::window().ok_or(VideoFailure::Unsupported)?;
    let document = window.document().ok_or(VideoFailure::Unsupported)?;
    let element = document
        .create_element("video")
        .map_err(|_| VideoFailure::Unsupported)?;
    let video = element
        .dyn_into::<HtmlVideoElement>()
        .map_err(|_| VideoFailure::Unsupported)?;
    video.set_preload("auto");
    let _ = video.set_attribute("playsinline", "");
    let can_play = media_event_promise(&video, "canplay");
    video.set_src(url);
    JsFuture::from(can_play)
        .await
        .map_err(|_| VideoFailure::Unsupported)?;

    let (target_width, target_height) =
        chat_media::video_dimensions(width, height, chat_media::VIDEO_MAX_EDGE);
    let element = document
        .create_element("canvas")
        .map_err(|_| VideoFailure::Failed)?;
    let canvas = element
        .dyn_into::<HtmlCanvasElement>()
        .map_err(|_| VideoFailure::Failed)?;
    canvas.set_width(target_width);
    canvas.set_height(target_height);
    let context = canvas
        .get_context("2d")
        .map_err(|_| VideoFailure::Failed)?
        .ok_or(VideoFailure::Failed)?
        .dyn_into::<CanvasRenderingContext2d>()
        .map_err(|_| VideoFailure::Failed)?;

    let canvas_stream = canvas
        .capture_stream()
        .map_err(|_| VideoFailure::Unsupported)?;
    let audio_context = AudioContext::new().map_err(|_| VideoFailure::Unsupported)?;
    let source = audio_context
        .create_media_element_source(video.unchecked_ref())
        .map_err(|_| VideoFailure::Unsupported)?;
    let destination = audio_context
        .create_media_stream_destination()
        .map_err(|_| VideoFailure::Unsupported)?;
    let source_node: &AudioNode = source.unchecked_ref();
    let destination_node: &AudioNode = destination.unchecked_ref();
    let _ = source_node.connect_with_audio_node(destination_node);

    let tracks = js_sys::Array::new();
    for track in canvas_stream.get_video_tracks().iter() {
        tracks.push(&track);
    }
    for track in destination.stream().get_audio_tracks().iter() {
        tracks.push(&track);
    }
    let stream = MediaStream::new_with_tracks(tracks.as_ref()).map_err(|_| VideoFailure::Failed)?;
    let options = MediaRecorderOptions::new();
    options.set_mime_type(recorder_mime);
    options.set_video_bits_per_second(chat_media::VIDEO_BITS_PER_SECOND);
    options.set_audio_bits_per_second(chat_media::VIDEO_AUDIO_BITS_PER_SECOND);
    let recorder =
        MediaRecorder::new_with_media_stream_and_media_recorder_options(&stream, &options)
            .map_err(|_| VideoFailure::Unsupported)?;

    let chunks: Rc<RefCell<Vec<Blob>>> = Rc::new(RefCell::new(Vec::new()));
    let data_chunks = chunks.clone();
    let on_data = Closure::<dyn FnMut(BlobEvent)>::new(move |event: BlobEvent| {
        if let Some(data) = event.data()
            && data.size() > 0.0
        {
            data_chunks.borrow_mut().push(data);
        }
    });
    recorder.set_ondataavailable(Some(on_data.as_ref().unchecked_ref()));

    let stopped = js_sys::Promise::new(&mut |resolve, reject| {
        let resolve = resolve.clone();
        let on_stop = Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
            let _ = resolve.call0(&JsValue::NULL);
        });
        let on_error = Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
            let _ = reject.call1(&JsValue::NULL, &JsValue::from_str("video recorder"));
        });
        recorder.set_onstop(Some(on_stop.as_ref().unchecked_ref()));
        recorder.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        on_stop.forget();
        on_error.forget();
    });

    recorder
        .start_with_time_slice(1_000)
        .map_err(|_| VideoFailure::Unsupported)?;
    let draw_context = context.clone();
    let draw_video = video.clone();
    let draw_width = f64::from(target_width);
    let draw_height = f64::from(target_height);
    let draw = Closure::<dyn FnMut()>::new(move || {
        let _ = draw_context.draw_image_with_html_video_element_and_dw_and_dh(
            &draw_video,
            0.0,
            0.0,
            draw_width,
            draw_height,
        );
    });
    let draw_handle = window
        .set_interval_with_callback_and_timeout_and_arguments_0(draw.as_ref().unchecked_ref(), 33)
        .map_err(|_| VideoFailure::Failed)?;

    let ended = media_event_promise(&video, "ended");
    let play = video.play().map_err(|_| VideoFailure::Unsupported)?;
    let played = JsFuture::from(play).await;

    let mut failure = None;
    if played.is_ok() {
        if JsFuture::from(ended).await.is_err() {
            failure = Some(VideoFailure::Failed);
        }
    } else {
        failure = Some(VideoFailure::Unsupported);
    }
    window.clear_interval_with_handle(draw_handle);
    if recorder.state() != RecordingState::Inactive {
        let _ = recorder.stop();
    }
    let stopped = JsFuture::from(stopped).await;
    let _ = video.pause();
    video.set_src("");
    for track in stream.get_tracks().iter() {
        if let Ok(track) = track.dyn_into::<MediaStreamTrack>() {
            track.stop();
        }
    }
    let _ = audio_context.close();
    match failure {
        Some(failure) => Err(failure),
        None => {
            stopped.map_err(|_| VideoFailure::Failed)?;
            let blob = blob_from_chunks(&chunks.borrow(), video_base_type(recorder_mime))
                .map_err(|()| VideoFailure::Failed)?;
            let bytes = blob_bytes(&blob).await.map_err(|()| VideoFailure::Failed)?;
            Ok((bytes, target_width, target_height))
        }
    }
}

/// Promise for one media element event; rejects on `error` or after 20 s.
///
/// The listeners live on the detached element and are collected with it, so the
/// probe still works without a visible `<video>` in the page.
fn media_event_promise(video: &HtmlVideoElement, event: &str) -> js_sys::Promise {
    let video = video.clone();
    let name = event.to_string();
    let window = web_sys::window();
    js_sys::Promise::new(&mut move |resolve, reject| {
        let success = {
            let resolve = resolve.clone();
            Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
                let _ = resolve.call0(&JsValue::NULL);
            })
        };
        let failure = {
            let reject = reject.clone();
            Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
                let _ = reject.call1(&JsValue::NULL, &JsValue::from_str("media event"));
            })
        };
        let _ = video.add_event_listener_with_callback(&name, success.as_ref().unchecked_ref());
        let _ = video.add_event_listener_with_callback("error", failure.as_ref().unchecked_ref());
        success.forget();
        failure.forget();
        if let Some(window) = &window {
            let timeout = Closure::once_into_js(move || {
                let _ = reject.call1(&JsValue::NULL, &JsValue::from_str("media timeout"));
            });
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
                timeout.unchecked_ref(),
                20_000,
            );
        }
    })
}

/// Uploads the AES-GCM ciphertext as one multipart field.
async fn upload_video_asset(
    peer: &ShellPeer,
    token: &str,
    peer_uuid: &str,
    ciphertext: &Blob,
    duration_ms: u64,
    content_type: &str,
) -> Result<UploadVideoAssetResultDto, VideoFailure> {
    let url = chat::video_upload_url(&peer.origin).map_err(|_| VideoFailure::Failed)?;
    let window = web_sys::window().ok_or(VideoFailure::Failed)?;
    let form = FormData::new().map_err(|_| VideoFailure::Failed)?;
    form.append_with_str("toUserUuid", peer_uuid)
        .map_err(|_| VideoFailure::Failed)?;
    form.append_with_str("durationMs", &duration_ms.to_string())
        .map_err(|_| VideoFailure::Failed)?;
    form.append_with_str("contentType", content_type)
        .map_err(|_| VideoFailure::Failed)?;
    form.append_with_blob_and_filename("file", ciphertext, "video")
        .map_err(|_| VideoFailure::Failed)?;
    let headers = Headers::new().map_err(|_| VideoFailure::Failed)?;
    headers
        .set("authorization", &format!("Bearer {token}"))
        .map_err(|_| VideoFailure::Failed)?;
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_mode(web_sys::RequestMode::Cors);
    init.set_credentials(web_sys::RequestCredentials::Omit);
    init.set_headers_headers(&headers);
    init.set_body(form.as_ref());
    let request = Request::new_with_str_and_init(&url, &init).map_err(|_| VideoFailure::Failed)?;
    let response = JsFuture::from(window.fetch_with_request(&request))
        .await
        .map_err(|_| VideoFailure::Failed)?
        .dyn_into::<Response>()
        .map_err(|_| VideoFailure::Failed)?;
    let status = response.status();
    let text = JsFuture::from(response.text().map_err(|_| VideoFailure::Failed)?)
        .await
        .map_err(|_| VideoFailure::Failed)?
        .as_string()
        .unwrap_or_default();
    match status {
        200 => serde_json::from_str::<UploadVideoAssetResultDto>(&text)
            .map_err(|_| VideoFailure::Failed),
        401 => Err(VideoFailure::Unauthorized),
        _ => Err(VideoFailure::Failed),
    }
}

/// Finds the video metadata of an asset in the painted thread rows.
fn video_row(asset_uuid: &str) -> Option<chat::VideoMessage> {
    THREAD_ROWS.with(|slot| {
        slot.borrow()
            .iter()
            .find_map(|row| {
                row.video
                    .as_ref()
                    .filter(|video| video.asset_uuid == asset_uuid)
            })
            .cloned()
    })
}

/// Cached object URL of an already opened video.
fn cached_video_url(asset_uuid: &str) -> Option<String> {
    VIDEO_MEDIA.with(|slot| {
        slot.borrow()
            .iter()
            .find(|entry| entry.asset_uuid == asset_uuid)
            .map(|entry| entry.object_url.clone())
    })
}

fn video_cell(document: &Document, asset_uuid: &str) -> Option<Element> {
    document
        .query_selector(&format!("[data-video][data-asset=\"{asset_uuid}\"]"))
        .ok()
        .flatten()
}

/// Paints one decrypted clip into its bubble.
fn paint_video(document: &Document, asset_uuid: &str, object_url: &str) {
    let Some(cell) = video_cell(document, asset_uuid) else {
        return;
    };
    let _ = cell.set_attribute("data-state", "ready");
    if let Ok(Some(button)) = cell.query_selector("[data-video-load]") {
        let _ = button.set_attribute("hidden", "");
        let _ = button.set_attribute("disabled", "");
    }
    if let Ok(Some(player)) = cell.query_selector("[data-video-player]") {
        let _ = player.set_attribute("src", object_url);
        let _ = player.remove_attribute("hidden");
        if let Some(player) = player.dyn_ref::<HtmlVideoElement>() {
            player.load();
        }
    }
    if let Ok(Some(status)) = cell.query_selector("[data-video-status]") {
        let node: &web_sys::Node = status.as_ref();
        node.set_text_content(Some(""));
        let _ = status.set_attribute("hidden", "");
    }
}

/// Returns one bubble to the “open video” state after its object URL is revoked.
fn reset_video_cell(document: &Document, asset_uuid: &str) {
    let Some(cell) = video_cell(document, asset_uuid) else {
        return;
    };
    let _ = cell.set_attribute("data-state", "idle");
    if let Ok(Some(player)) = cell.query_selector("[data-video-player]") {
        if let Some(player) = player.dyn_ref::<HtmlVideoElement>() {
            let _ = player.pause();
            let _ = player.remove_attribute("src");
            player.load();
        }
        let _ = player.set_attribute("hidden", "");
    }
    if let Ok(Some(button)) = cell.query_selector("[data-video-load]") {
        let _ = button.remove_attribute("hidden");
        let _ = button.remove_attribute("disabled");
    }
}

/// Turns one video bubble into its localized error state.
fn show_video_error(document: &Document, asset_uuid: &str, label: &str) {
    let Some(cell) = video_cell(document, asset_uuid) else {
        return;
    };
    let _ = cell.set_attribute("data-state", "error");
    if let Ok(Some(button)) = cell.query_selector("[data-video-load]") {
        let _ = button.set_attribute("hidden", "");
        let _ = button.set_attribute("disabled", "");
    }
    if let Ok(Some(status)) = cell.query_selector("[data-video-status]") {
        let node: &web_sys::Node = status.as_ref();
        node.set_text_content(Some(label));
        let _ = status.remove_attribute("hidden");
    }
}

/// Fetches, decrypts and opens one clip on first open.
fn load_video(peer: &ShellPeer, document: &Document, asset_uuid: &str) {
    if cached_video_url(asset_uuid).is_some() {
        return;
    }
    let labels = ChatLabels::from_main(document);
    let Some(video) = video_row(asset_uuid) else {
        return;
    };
    if !chat_media::is_renderable_video_mime(&video.content_type) {
        show_video_error(document, asset_uuid, &labels.video_unsupported);
        return;
    }
    let Some(token) = TOKEN.with(|slot| slot.borrow().clone()) else {
        return;
    };
    if let Some(cell) = video_cell(document, asset_uuid) {
        let _ = cell.set_attribute("data-state", "loading");
        if let Ok(Some(button)) = cell.query_selector("[data-video-load]") {
            let _ = button.set_attribute("disabled", "");
        }
    }
    let peer = peer.clone();
    let document = document.clone();
    let asset = asset_uuid.to_string();
    spawn_local(async move {
        let bytes = match fetch_asset_bytes(
            &match chat::video_asset_url(&peer.origin, &asset) {
                Ok(url) => url,
                Err(_) => {
                    let labels = ChatLabels::from_main(&document);
                    show_video_error(&document, &asset, &labels.video_unavailable);
                    return;
                }
            },
            &token,
        )
        .await
        {
            Ok(bytes) => bytes,
            Err(VoiceFailure::Unauthorized) => {
                end_session(&document, &peer);
                return;
            }
            Err(VoiceFailure::Failed) => {
                let labels = ChatLabels::from_main(&document);
                show_video_error(&document, &asset, &labels.video_unavailable);
                return;
            }
        };
        let plaintext =
            match chat_media::AssetKey::from_base64(&video.key_base64_url, &video.nonce_base64_url)
                .and_then(|key| key.decrypt(&bytes))
            {
                Ok(plaintext) => plaintext,
                Err(_) => {
                    let labels = ChatLabels::from_main(&document);
                    show_video_error(&document, &asset, &labels.video_unavailable);
                    return;
                }
            };
        let mime = chat_media::video_mime(&video.content_type);
        let Ok(blob) = blob_from_bytes(&plaintext, mime) else {
            let labels = ChatLabels::from_main(&document);
            show_video_error(&document, &asset, &labels.video_unavailable);
            return;
        };
        let Ok(url) = Url::create_object_url_with_blob(&blob) else {
            let labels = ChatLabels::from_main(&document);
            show_video_error(&document, &asset, &labels.video_unavailable);
            return;
        };
        paint_video(&document, &asset, &url);
        VIDEO_MEDIA.with(|slot| {
            let mut guard = slot.borrow_mut();
            guard.push(VideoMedia {
                asset_uuid: asset.clone(),
                object_url: url,
            });
            while guard.len() > VIDEO_MEDIA_CACHE {
                let evicted = guard.remove(0);
                reset_video_cell(&document, &evicted.asset_uuid);
                let _ = Url::revoke_object_url(&evicted.object_url);
            }
        });
    });
}

/// Revokes every decrypted clip of the thread (lock, logout, switch).
fn clear_videos() {
    VIDEO_MEDIA.with(|slot| {
        let mut guard = slot.borrow_mut();
        for entry in guard.drain(..) {
            let _ = Url::revoke_object_url(&entry.object_url);
        }
    });
}

/// Appends the video bubble: hidden label, open control, duration and a
/// `<video controls>` that receives a same-origin blob URL on first open.
fn append_video_card(
    document: &Document,
    parent: &Element,
    video: &chat::VideoMessage,
    labels: &ChatLabels,
) {
    let Some(card) = create(document, "div", "flora-chat__video") else {
        return;
    };
    let _ = card.set_attribute("data-video", "");
    let _ = card.set_attribute("data-asset", &video.asset_uuid);
    append_text(
        document,
        &card,
        "span",
        "flora-visually-hidden",
        &labels.video_preview,
    );
    let renderable = chat_media::is_renderable_video_mime(&video.content_type);
    let button = create(document, "button", "flora-chat__video-load");
    if let Some(button) = &button {
        let _ = button.set_attribute("type", "button");
        let _ = button.set_attribute("data-video-load", "");
        let _ = button.set_attribute("data-asset", &video.asset_uuid);
        button.set_text_content(Some(&labels.video_load));
        if !renderable {
            let _ = button.set_attribute("hidden", "");
            let _ = button.set_attribute("disabled", "");
        }
        let _ = card.append_child(button);
    }
    if video.duration_ms > 0 {
        append_text(
            document,
            &card,
            "span",
            "flora-chat__video-time",
            &chat_media::format_duration(video.duration_ms),
        );
    }
    if let Some(player) = create(document, "video", "flora-chat__video-player") {
        let _ = player.set_attribute("data-video-player", "");
        let _ = player.set_attribute("controls", "");
        let _ = player.set_attribute("preload", "metadata");
        let _ = player.set_attribute("playsinline", "");
        let _ = player.set_attribute("hidden", "");
        let _ = card.append_child(&player);
    }
    let status = create(document, "p", "flora-chat__video-status");
    if let Some(status) = &status {
        let _ = status.set_attribute("role", "status");
        let _ = status.set_attribute("data-video-status", "");
        let _ = status.set_attribute("hidden", "");
        let _ = card.append_child(status);
    }
    if !renderable {
        let _ = card.set_attribute("data-state", "error");
        if let Some(status) = &status {
            let node: &web_sys::Node = status.as_ref();
            node.set_text_content(Some(&labels.video_unsupported));
            let _ = status.remove_attribute("hidden");
        }
    } else if let Some(url) = cached_video_url(&video.asset_uuid) {
        let _ = card.set_attribute("data-state", "ready");
        if let Some(button) = &button {
            let _ = button.set_attribute("hidden", "");
            let _ = button.set_attribute("disabled", "");
        }
        if let Ok(Some(player)) = card.query_selector("[data-video-player]") {
            let _ = player.set_attribute("src", &url);
            let _ = player.remove_attribute("hidden");
        }
    } else {
        let _ = card.set_attribute("data-state", "idle");
    }
    let _ = parent.append_child(&card);
}

fn select_conversation(
    peer_window: ShellPeer,
    document: Document,
    uuid: String,
    name: String,
    handle: String,
    peer_uuid: String,
) {
    SELECTED.with(|slot| *slot.borrow_mut() = Some(uuid.clone()));
    SELECTED_PEER.with(|slot| {
        *slot.borrow_mut() = if chat::is_uuid(&peer_uuid) {
            Some(peer_uuid)
        } else {
            None
        };
    });
    set_chat_view(&document, view::CHAT_VIEW_CHAT);
    mark_selected(&document, &uuid);
    if !refresh_peer_header_from_rows(&document, &uuid) {
        set_peer_header(&document, &name, &handle, None, None);
    }
    crate::web_share::reset(&document);
    toggle_hidden(&document, view::THREAD_EMPTY_ID, true);
    hide_chat_error(&document);
    THREAD_ROWS.with(|slot| slot.borrow_mut().clear());
    THREAD_CURSOR.with(|slot| *slot.borrow_mut() = None);
    THREAD_PAGED.set(false);
    set_more_visible(&document, view::THREAD_MORE_ID, false);
    clear_children(&document, view::THREAD_ID);
    clear_voice_media();
    clear_photos();
    clear_videos();
    clear_photo_stage(&document);
    let labels = ChatLabels::from_main(&document);
    spawn_local(async move {
        load_thread(&peer_window, &document, &uuid, &labels, false).await;
    });
}

/// Query string of the messaging-origin document (`"?with=…"` or empty).
fn location_search(document: &Document) -> String {
    let Ok(url) = document.url() else {
        return String::new();
    };
    let Ok(parsed) = web_sys::Url::new(&url) else {
        return String::new();
    };
    parsed.search()
}

/// Opens the `/messages?with=<uuid>` target once the bridge token is live.
///
/// The conversation id is the deterministic DM UUIDv5 of the viewer and the
/// peer; a peer without messages yet opens an empty thread whose thread reads
/// carry `otherUserUuid` until the first message exists.
fn open_deep_link(peer: &ShellPeer, document: &Document) {
    let Some(target) = DEEP_LINK.with(|slot| slot.borrow_mut().take()) else {
        return;
    };
    let Some(owner) = IDENTITY.with(|slot| slot.borrow().clone()) else {
        return;
    };
    if owner.eq_ignore_ascii_case(&target.peer_uuid) {
        return;
    }
    let Some(conversation_uuid) = chat::dm_conversation_uuid(&owner, &target.peer_uuid) else {
        return;
    };
    // A peer without messages has no conversation row yet: the open thread is
    // allowed to stay unlisted until the first message creates the row.
    let listed = CONVERSATIONS_ROWS.with(|slot| {
        slot.borrow()
            .iter()
            .any(|row| row.conversation_uuid == conversation_uuid)
    });
    SELECTED_UNLISTED.set(!listed);
    let labels = ChatLabels::from_main(document);
    let name = if !target.display_name.is_empty() {
        target.display_name.clone()
    } else if !target.username.is_empty() {
        target.username.clone()
    } else {
        labels.sender_them.clone()
    };
    select_conversation(
        peer.clone(),
        document.clone(),
        conversation_uuid,
        name,
        target.username.clone(),
        target.peer_uuid,
    );
}

fn chat_avatar_src(shell_origin: &str, uuid: &str) -> Option<String> {
    let origin = shell_origin.trim().trim_end_matches('/');
    let uuid = uuid.trim();
    if origin.is_empty()
        || uuid.is_empty()
        || uuid.len() > 64
        || !uuid
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return None;
    }
    Some(format!("{origin}/api/auth/avatar/{uuid}?fmt=png"))
}

fn conversation_initials(name: &str) -> String {
    let mut chars = name.trim().chars();
    match (chars.next(), chars.next()) {
        (Some(first), Some(second)) => {
            let mut initials = String::new();
            initials.extend(first.to_uppercase());
            initials.extend(second.to_uppercase());
            initials
        }
        (Some(first), None) => first.to_uppercase().collect(),
        _ => "?".to_string(),
    }
}

fn shell_origin(document: &Document) -> String {
    document
        .get_element_by_id(MAIN_ELEMENT_ID)
        .and_then(|main| main.get_attribute(view::SHELL_ORIGIN_ATTR))
        .unwrap_or_default()
}

fn render_conversations(document: &Document, rows: &[chat::ConversationRow], _labels: &ChatLabels) {
    let Some(list) = document.get_element_by_id(view::CONVERSATIONS_ID) else {
        return;
    };
    clear_children(document, view::CONVERSATIONS_ID);
    let shell_origin = shell_origin(document);
    let selected = SELECTED.with(|slot| slot.borrow().clone());
    let mut selection_still_listed = false;
    for row in rows {
        if selected.as_deref() == Some(row.conversation_uuid.as_str()) {
            selection_still_listed = true;
        }
        let Some(item) = create(document, "li", "flora-chat__conversation-item") else {
            continue;
        };
        let avatar_src = row
            .avatar_uuid
            .as_deref()
            .and_then(|uuid| chat_avatar_src(&shell_origin, uuid));
        let button_class = if avatar_src.is_some() {
            "flora-chat__conversation flora-chat__conversation--avatar"
        } else {
            "flora-chat__conversation"
        };
        let Some(button) = create(document, "button", button_class) else {
            continue;
        };
        let _ = button.set_attribute("type", "button");
        let _ = button.set_attribute("data-conversation", &row.conversation_uuid);
        let _ = button.set_attribute("data-conversation-name", &row.name);
        let _ = button.set_attribute("data-conversation-handle", &row.handle);
        let _ = button.set_attribute("data-conversation-peer", &row.peer_uuid);
        let _ = button.set_attribute(
            "data-conversation-initials",
            &conversation_initials(&row.name),
        );
        if selected.as_deref() == Some(row.conversation_uuid.as_str()) {
            let _ = button.set_attribute("aria-current", "true");
        }
        if let Some(src) = avatar_src {
            if let Some(img) = create(document, "img", "flora-chat__conversation-avatar") {
                let _ = img.set_attribute("src", &src);
                let _ = img.set_attribute("alt", "");
                let _ = img.set_attribute("loading", "lazy");
                let _ = button.append_child(&img);
            }
        }
        let Some(body) = create(document, "span", "flora-chat__conversation-body") else {
            continue;
        };
        let Some(header) = create(document, "span", "flora-chat__row") else {
            continue;
        };
        append_text(
            document,
            &header,
            "span",
            "flora-chat__conversation-name",
            &row.name,
        );
        if !row.handle.is_empty() {
            append_text(
                document,
                &header,
                "span",
                "flora-chat__conversation-handle",
                &format!("@{}", row.handle),
            );
        }
        let _ = body.append_child(&header);
        if !row.preview.is_empty() {
            append_text(
                document,
                &body,
                "p",
                "flora-chat__conversation-preview",
                &row.preview,
            );
        }
        let _ = button.append_child(&body);
        let _ = item.append_child(&button);
        if let Some(actions) = create(document, "span", "flora-chat__conversation-actions") {
            if row.unread > 0 {
                append_text(
                    document,
                    &actions,
                    "span",
                    "flora-chat__conversation-unread",
                    &row.unread.to_string(),
                );
            }
            let _ = item.append_child(&actions);
        }
        if let Some(more) = create(document, "span", "flora-chat__conversation-more") {
            let _ = more.set_attribute("aria-hidden", "true");
            let _ = item.append_child(&more);
        }
        let _ = list.append_child(&item);
    }
    toggle_hidden(document, view::LIST_EMPTY_ID, !rows.is_empty());
    apply_search_filter(document);
    if selection_still_listed {
        SELECTED_UNLISTED.set(false);
    }
    let keep_unlisted = selected.is_some() && SELECTED_UNLISTED.get();
    if !keep_unlisted && (rows.is_empty() || (selected.is_some() && !selection_still_listed)) {
        reset_thread(document);
    }
}

fn render_thread(
    document: &Document,
    rows: &[chat::MessageRow],
    labels: &ChatLabels,
    anchor: bool,
) {
    let Some(thread) = document.get_element_by_id(view::THREAD_ID) else {
        return;
    };
    // An older page is prepended above the viewport: keep the message the user
    // was reading in place instead of jumping to the new top.
    let anchor_before = anchor.then(|| (thread.scroll_height(), thread.scroll_top()));
    clear_children(document, view::THREAD_ID);
    for row in rows {
        let Some(item) = create(document, "li", "flora-chat__message") else {
            continue;
        };
        let _ = item.set_attribute("data-message", &row.message_uuid);
        let _ = item.set_attribute("data-from", if row.from_me { "me" } else { "them" });
        let sender = if row.from_me {
            labels.sender_me.as_str()
        } else {
            labels.sender_them.as_str()
        };
        append_text(
            document,
            &item,
            "span",
            "flora-visually-hidden",
            &format!("{sender}: "),
        );
        if !row.text.is_empty() {
            append_text(document, &item, "p", "flora-chat__message-text", &row.text);
        }
        if let Some(voice) = &row.voice {
            append_voice_card(document, &item, voice, labels);
        }
        append_photos(document, &item, &row.images, labels);
        if let Some(video) = &row.video {
            append_video_card(document, &item, video, labels);
        }
        if let Some(actions) = create(document, "span", "flora-chat__message-actions") {
            append_time(document, &actions, "flora-chat__message-time", &row.at);
            let _ = item.append_child(&actions);
        }
        let _ = thread.append_child(&item);
    }
    toggle_hidden(document, view::THREAD_EMPTY_ID, !rows.is_empty());
    if let Some((height_before, top_before)) = anchor_before {
        let added = thread.scroll_height() - height_before;
        thread.set_scroll_top(top_before.saturating_add(added));
    }
}

fn reset_thread(document: &Document) {
    SELECTED.with(|slot| *slot.borrow_mut() = None);
    SELECTED_PEER.with(|slot| *slot.borrow_mut() = None);
    SELECTED_UNLISTED.set(false);
    crate::web_share::reset(document);
    THREAD_ROWS.with(|slot| slot.borrow_mut().clear());
    THREAD_CURSOR.with(|slot| *slot.borrow_mut() = None);
    THREAD_PAGED.set(false);
    set_more_visible(document, view::THREAD_MORE_ID, false);
    clear_children(document, view::THREAD_ID);
    clear_voice_media();
    clear_photos();
    clear_videos();
    set_peer_header(document, "", "", None, None);
    toggle_hidden(document, view::THREAD_EMPTY_ID, false);
    set_chat_view(document, view::CHAT_VIEW_LIST);
}

/// Drops every piece of conversation data from the DOM; called on lock/error so
/// a dead bridge never leaves a readable thread behind (`origin_bridge.md` §5).
fn clear_chat(document: &Document) {
    reset_thread(document);
    CONVERSATIONS_ROWS.with(|slot| slot.borrow_mut().clear());
    CONVERSATIONS_CURSOR.with(|slot| *slot.borrow_mut() = None);
    CONVERSATIONS_PAGED.set(false);
    // A request that never settles must not leave the next bridge session
    // without its page control; a late response is dropped by the revision.
    LIST_MORE_INFLIGHT.set(false);
    THREAD_MORE_INFLIGHT.set(false);
    set_more_visible(document, view::CONVERSATIONS_MORE_ID, false);
    clear_children(document, view::CONVERSATIONS_ID);
    toggle_hidden(document, view::LIST_EMPTY_ID, true);
    toggle_hidden(document, view::THREAD_EMPTY_ID, true);
    toggle_hidden(document, view::CHAT_ERROR_ID, true);
    toggle_hidden(document, view::CHAT_RETRY_ID, true);
}

fn show_chat_error(document: &Document) {
    toggle_hidden(document, view::CHAT_ERROR_ID, false);
    toggle_hidden(document, view::CHAT_RETRY_ID, false);
}

fn hide_chat_error(document: &Document) {
    toggle_hidden(document, view::CHAT_ERROR_ID, true);
    toggle_hidden(document, view::CHAT_RETRY_ID, true);
}

fn mark_selected(document: &Document, uuid: &str) {
    let Some(list) = document.get_element_by_id(view::CONVERSATIONS_ID) else {
        return;
    };
    let buttons = list.query_selector_all("[data-conversation]").ok();
    if let Some(buttons) = buttons {
        for index in 0..buttons.length() {
            let Some(node) = buttons.item(index) else {
                continue;
            };
            let Ok(button) = node.dyn_into::<Element>() else {
                continue;
            };
            if button.get_attribute("data-conversation").as_deref() == Some(uuid) {
                let _ = button.set_attribute("aria-current", "true");
            } else {
                let _ = button.remove_attribute("aria-current");
            }
        }
    }
}

/// Repaints the open-thread header (avatar, name + handle, online status).
///
/// `online` is `None` when presence is unknown (an unlisted deep-link peer).
fn set_peer_header(
    document: &Document,
    name: &str,
    handle: &str,
    avatar_uuid: Option<&str>,
    online: Option<bool>,
) {
    let labels = ChatLabels::from_main(document);
    toggle_hidden(document, view::PEER_HEADER_ID, name.is_empty());
    if let Some(element) = document.get_element_by_id(view::PEER_NAME_ID) {
        element.set_text_content(Some(name));
    }
    if let Some(element) = document.get_element_by_id(view::PEER_HANDLE_ID) {
        let handle = handle.trim().trim_start_matches('@');
        if handle.is_empty() {
            element.set_text_content(Some(""));
            toggle_hidden(document, view::PEER_HANDLE_ID, true);
        } else {
            element.set_text_content(Some(&format!("@{handle}")));
            toggle_hidden(document, view::PEER_HANDLE_ID, false);
        }
    }
    if let Some(element) = document.get_element_by_id(view::PEER_STATUS_ID) {
        match online {
            Some(is_online) => {
                let text = if is_online {
                    &labels.status_online
                } else {
                    &labels.status_offline
                };
                element.set_text_content(Some(text));
                toggle_hidden(document, view::PEER_STATUS_ID, false);
            }
            None => {
                element.set_text_content(Some(""));
                toggle_hidden(document, view::PEER_STATUS_ID, true);
            }
        }
    }
    if let Some(element) = document.get_element_by_id(view::PEER_AVATAR_ID) {
        element.set_text_content(Some(&conversation_initials(name)));
        let origin = shell_origin(document);
        if let Some(src) = avatar_uuid.and_then(|uuid| chat_avatar_src(&origin, uuid)) {
            if let Some(img) = create(document, "img", "flora-chat__peer-avatar-img") {
                let _ = img.set_attribute("src", &src);
                let _ = img.set_attribute("alt", "");
                let _ = element.append_child(&img);
            }
        }
    }
}

/// Repaints the open-thread header from the matching conversation row.
///
/// Returns `false` when the open conversation is not in the loaded list (an
/// unlisted deep-link peer), so the caller keeps the fallback header.
fn refresh_peer_header_from_rows(document: &Document, conversation_uuid: &str) -> bool {
    let row = CONVERSATIONS_ROWS.with(|slot| {
        slot.borrow()
            .iter()
            .find(|row| row.conversation_uuid == conversation_uuid)
            .cloned()
    });
    match row {
        Some(row) => {
            set_peer_header(
                document,
                &row.name,
                &row.handle,
                row.avatar_uuid.as_deref(),
                Some(row.online),
            );
            true
        }
        None => false,
    }
}

fn toggle_hidden(document: &Document, id: &str, hidden: bool) {
    if let Some(element) = document.get_element_by_id(id) {
        if hidden {
            let _ = element.set_attribute("hidden", "");
        } else {
            let _ = element.remove_attribute("hidden");
        }
    }
}

fn set_more_visible(document: &Document, id: &str, visible: bool) {
    toggle_hidden(document, id, !visible);
}

fn set_more_busy(document: &Document, id: &str, busy: bool) {
    if let Some(element) = document.get_element_by_id(id) {
        if busy {
            let _ = element.set_attribute("disabled", "");
        } else {
            let _ = element.remove_attribute("disabled");
        }
    }
}

fn set_text(document: &Document, id: &str, text: &str) {
    if let Some(element) = document.get_element_by_id(id) {
        let node: &web_sys::Node = element.as_ref();
        node.set_text_content(Some(text));
    }
}

fn clear_children(document: &Document, id: &str) {
    if let Some(element) = document.get_element_by_id(id) {
        element.set_text_content(Some(""));
    }
}

fn create(document: &Document, tag: &str, class: &str) -> Option<Element> {
    let element = document.create_element(tag).ok()?;
    if !class.is_empty() {
        let _ = element.set_attribute("class", class);
    }
    Some(element)
}

fn append_text(document: &Document, parent: &Element, tag: &str, class: &str, text: &str) {
    if let Some(element) = create(document, tag, class) {
        element.set_text_content(Some(text));
        let _ = parent.append_child(&element);
    }
}

/// Appends `<time datetime="iso">localized time</time>`.
fn append_time(document: &Document, parent: &Element, class: &str, iso: &str) {
    if let Some(element) = create(document, "time", class) {
        let _ = element.set_attribute("datetime", iso);
        element.set_text_content(Some(&format_time(document, iso)));
        let _ = parent.append_child(&element);
    }
}

pub(crate) fn format_time(document: &Document, iso: &str) -> String {
    let date = js_sys::Date::new(&JsValue::from_str(iso));
    if date.get_time().is_nan() {
        return iso.to_string();
    }
    let lang = document
        .document_element()
        .and_then(|root| root.get_attribute("lang"))
        .unwrap_or_else(|| "en".to_string());
    date.to_locale_time_string(&lang)
        .as_string()
        .unwrap_or_else(|| iso.to_string())
}

/// Appends the voice bubble: play control, waveform bars and duration.
///
/// Bars are classed (`data-level="0..=11"`) instead of styled inline: the CSP
/// forbids `style-src-attr`, so the heights live in the shell stylesheet.
fn append_voice_card(
    document: &Document,
    parent: &Element,
    voice: &chat::VoiceMessage,
    labels: &ChatLabels,
) {
    let Some(card) = create(document, "div", "flora-chat__voice") else {
        return;
    };
    let _ = card.set_attribute("data-voice-card", "");
    let _ = card.set_attribute("data-asset", &voice.asset_uuid);
    let _ = card.set_attribute("data-state", "idle");

    let play_button = create(document, "button", "flora-chat__voice-play");
    if let Some(button) = &play_button {
        let _ = button.set_attribute("type", "button");
        let _ = button.set_attribute("data-voice-play", "");
        let _ = button.set_attribute("data-asset", &voice.asset_uuid);
        set_voice_button(button, labels, false);
        let _ = card.append_child(button);
    }

    let wave = create(document, "div", "flora-chat__wave");
    if let Some(wave) = &wave {
        let _ = wave.set_attribute("aria-hidden", "true");
        for level in chat_media::bucket_waveform(&voice.waveform, chat_media::VOICE_BUBBLE_BARS) {
            if let Some(bar) = create(document, "span", "flora-chat__wave-bar") {
                let _ = bar.set_attribute("data-level", &level.to_string());
                let _ = wave.append_child(&bar);
            }
        }
        let _ = card.append_child(wave);
    }

    append_text(
        document,
        &card,
        "span",
        "flora-chat__voice-time",
        &chat_media::format_duration(voice.duration_ms),
    );
    if let Some(status) = create(document, "p", "flora-chat__voice-status") {
        let _ = status.set_attribute("role", "status");
        let _ = status.set_attribute("data-voice-status", "");
        let _ = status.set_attribute("hidden", "");
        let _ = card.append_child(&status);
    }

    // A repaint while the asset is already open keeps the control honest.
    if let Some(button) = &play_button {
        let playing = VOICE_MEDIA.with(|slot| {
            slot.borrow()
                .iter()
                .find(|entry| entry.asset_uuid == voice.asset_uuid)
                .map(|entry| !entry.audio.paused())
        });
        if let Some(playing) = playing {
            set_voice_button(button, labels, playing);
            let _ = card.set_attribute("data-state", if playing { "play" } else { "paused" });
        }
    }
    let _ = parent.append_child(&card);
}

/// Drops an active take and restores the text composer (lock, logout, idle).
fn cancel_voice_recording(document: &Document) {
    if RECORDING.with(|slot| slot.borrow().is_some()) {
        stop_voice_recording(true);
    }
    if let Some(window) = web_sys::window() {
        clear_recording_timer(&window);
    }
    if document.get_element_by_id(view::VOICE_PANEL_ID).is_some() {
        restore_composer(document);
    }
}

/// Schedules the first renewal and the single retry for one token lifetime.
fn schedule_renewal(peer: &ShellPeer, exp: i64) {
    if let Some(window) = web_sys::window() {
        clear_renewal(&window);
    }
    schedule(
        peer,
        bridge::renewal_due(exp),
        bridge::MESSAGE_RENEW,
        &RENEW,
        &RENEW_CALLBACK,
    );
    schedule(
        peer,
        bridge::renewal_retry_due(exp),
        bridge::MESSAGE_RENEW,
        &RETRY,
        &RETRY_CALLBACK,
    );
}

/// Schedules the hard lock at the token expiry.
fn schedule_expiry(peer: ShellPeer, document: Document, exp: i64) {
    let Some(window) = web_sys::window() else {
        return;
    };
    clear_expiry(&window);
    let callback = Closure::<dyn FnMut()>::new(move || {
        lock(&document, &peer);
    });
    if let Ok(handle) = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        callback.as_ref().unchecked_ref(),
        delay_ms(exp),
    ) {
        EXPIRY.with(|slot| *slot.borrow_mut() = Some(handle));
        EXPIRY_CALLBACK.with(|slot| *slot.borrow_mut() = Some(callback));
    }
}

/// Posts one closed message at `at` (unix seconds), keeping the closure alive.
/// The `bridge:ready` retry is a no-op once a token exists.
fn schedule(
    peer: &ShellPeer,
    at: i64,
    kind: &'static str,
    handle_slot: &'static std::thread::LocalKey<RefCell<Option<i32>>>,
    callback_slot: &'static std::thread::LocalKey<RefCell<Option<Closure<dyn FnMut()>>>>,
) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let peer = peer.clone();
    let callback = Closure::<dyn FnMut()>::new(move || {
        if kind == bridge::MESSAGE_READY && TOKEN.with(|slot| slot.borrow().is_some()) {
            return;
        }
        report(&peer, kind);
    });
    if let Ok(handle) = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        callback.as_ref().unchecked_ref(),
        delay_ms(at),
    ) {
        handle_slot.with(|slot| *slot.borrow_mut() = Some(handle));
        callback_slot.with(|slot| *slot.borrow_mut() = Some(callback));
    }
}

fn clear_renewal(window: &Window) {
    if let Some(handle) = RENEW.with(|slot| slot.borrow_mut().take()) {
        window.clear_timeout_with_handle(handle);
    }
    RENEW_CALLBACK.with(|slot| *slot.borrow_mut() = None);
    if let Some(handle) = RETRY.with(|slot| slot.borrow_mut().take()) {
        window.clear_timeout_with_handle(handle);
    }
    RETRY_CALLBACK.with(|slot| *slot.borrow_mut() = None);
}

fn clear_expiry(window: &Window) {
    if let Some(handle) = EXPIRY.with(|slot| slot.borrow_mut().take()) {
        window.clear_timeout_with_handle(handle);
    }
    EXPIRY_CALLBACK.with(|slot| *slot.borrow_mut() = None);
}

fn clear_idle_timer(window: &Window) {
    if let Some(handle) = IDLE.with(|slot| slot.borrow_mut().take()) {
        window.clear_timeout_with_handle(handle);
    }
    IDLE_CALLBACK.with(|slot| *slot.borrow_mut() = None);
}

/// Sets the realtime phase on the document root (`data-flora-realtime`).
fn set_realtime_state(document: &Document, state: &str) {
    if let Some(root) = document.document_element() {
        let _ = root.set_attribute(view::REALTIME_STATE_ATTR, state);
    }
}

fn realtime_current(generation: u64) -> bool {
    REALTIME_GENERATION.with(std::cell::Cell::get) == generation
}

fn realtime_jitter() -> f64 {
    js_sys::Math::random()
}

/// Opens the shell event stream for the current bridge token.
///
/// Replaces any previous stream: a renewal gets a fresh `Last-Event-ID` window on
/// the same session, so a token rotation never strands the page on a stream that
/// was opened with the old capability.
fn start_realtime(peer: ShellPeer, document: Document) {
    let Ok(controller) = AbortController::new() else {
        return;
    };
    if let Some(previous) =
        REALTIME_ABORT.with(|slot| slot.borrow_mut().replace(controller.clone()))
    {
        previous.abort();
    }
    let generation = REALTIME_GENERATION.with(|slot| {
        let next = slot.get().wrapping_add(1);
        slot.set(next);
        next
    });
    set_realtime_state(&document, view::REALTIME_CONNECTING);
    let signal = controller.signal();
    spawn_local(async move {
        let mut attempt = 0_u32;
        loop {
            if !realtime_current(generation) {
                return;
            }
            let Some(token) = TOKEN.with(|slot| slot.borrow().clone()) else {
                return;
            };
            let Ok(url) = chat::events_url(&peer.origin) else {
                set_realtime_state(&document, view::REALTIME_RETRY);
                return;
            };
            let last = REALTIME_LAST_ID.with(|slot| *slot.borrow());
            let opened = open_events(&url, &token, last, &signal).await;
            match opened {
                EventOpen::Response(response) => {
                    if !realtime_current(generation) {
                        return;
                    }
                    set_realtime_state(&document, view::REALTIME_LIVE);
                    attempt = 0;
                    match read_events(response, generation, &signal, &peer, &document).await {
                        EventRead::Aborted => return,
                        EventRead::Ended | EventRead::Failed => {}
                    }
                    if !realtime_current(generation) {
                        return;
                    }
                    set_realtime_state(&document, view::REALTIME_RETRY);
                }
                EventOpen::Unauthorized => {
                    if realtime_current(generation) {
                        end_session(&document, &peer);
                    }
                    return;
                }
                EventOpen::Aborted => return,
                EventOpen::Failed => {
                    if !realtime_current(generation) {
                        return;
                    }
                    set_realtime_state(&document, view::REALTIME_RETRY);
                }
            }
            let delay = chat::realtime_retry_ms(attempt, realtime_jitter());
            attempt = attempt.saturating_add(1);
            if !sleep_ms(delay).await || !realtime_current(generation) {
                return;
            }
        }
    });
}

/// Stops the stream and every pending realtime repaint.
///
/// A new bridge session starts with no cursor; a renewal keeps it, so the shell
/// replay window can fill the gap between the aborted and the fresh stream.
fn stop_realtime(document: &Document, reset_cursor: bool) {
    REALTIME_GENERATION.with(|slot| slot.set(slot.get().wrapping_add(1)));
    if let Some(controller) = REALTIME_ABORT.with(|slot| slot.borrow_mut().take()) {
        controller.abort();
    }
    if let Some(window) = web_sys::window()
        && let Some(handle) = REALTIME_REFRESH.with(|slot| slot.borrow_mut().take())
    {
        window.clear_timeout_with_handle(handle);
    }
    REALTIME_CALLBACK.with(|slot| *slot.borrow_mut() = None);
    REALTIME_INFLIGHT.set(false);
    REALTIME_PENDING.set(false);
    REALTIME_THREAD.set(false);
    if reset_cursor {
        REALTIME_LAST_ID.with(|slot| *slot.borrow_mut() = None);
    }
    set_realtime_state(document, view::REALTIME_OFF);
}

enum EventOpen {
    Response(Response),
    Unauthorized,
    Failed,
    Aborted,
}

enum EventRead {
    Ended,
    Failed,
    Aborted,
}

async fn open_events(
    url: &str,
    token: &str,
    last_event_id: Option<u64>,
    signal: &AbortSignal,
) -> EventOpen {
    let Some(window) = web_sys::window() else {
        return EventOpen::Failed;
    };
    let Ok(headers) = Headers::new() else {
        return EventOpen::Failed;
    };
    if headers
        .set("authorization", &format!("Bearer {token}"))
        .is_err()
    {
        return EventOpen::Failed;
    }
    let _ = headers.set("accept", "text/event-stream");
    if let Some(last) = last_event_id {
        let _ = headers.set("last-event-id", &last.to_string());
    }
    let init = RequestInit::new();
    init.set_method("GET");
    init.set_mode(web_sys::RequestMode::Cors);
    init.set_credentials(web_sys::RequestCredentials::Omit);
    init.set_headers_headers(&headers);
    init.set_signal(Some(signal));
    let Ok(request) = Request::new_with_str_and_init(url, &init) else {
        return EventOpen::Failed;
    };
    let response = JsFuture::from(window.fetch_with_request(&request)).await;
    if signal.aborted() {
        return EventOpen::Aborted;
    }
    let Ok(value) = response else {
        return EventOpen::Failed;
    };
    let Ok(response) = value.dyn_into::<Response>() else {
        return EventOpen::Failed;
    };
    match response.status() {
        200 => EventOpen::Response(response),
        401 | 403 => EventOpen::Unauthorized,
        _ => EventOpen::Failed,
    }
}

/// Reads frames until the shell closes the stream, the client aborts or a frame
/// cannot be parsed.
async fn read_events(
    response: Response,
    generation: u64,
    signal: &AbortSignal,
    peer: &ShellPeer,
    document: &Document,
) -> EventRead {
    let Some(body) = response.body() else {
        return EventRead::Failed;
    };
    let reader = body
        .get_reader()
        .unchecked_into::<ReadableStreamDefaultReader>();
    let Ok(decoder) = TextDecoder::new() else {
        return EventRead::Failed;
    };
    let options = TextDecodeOptions::new();
    options.set_stream(true);
    let mut parser = chat::SseFrameParser::default();
    loop {
        let read = JsFuture::from(reader.read()).await;
        if signal.aborted() || !realtime_current(generation) {
            return EventRead::Aborted;
        }
        let Ok(value) = read else {
            return EventRead::Failed;
        };
        if value.is_undefined() || value.is_null() {
            return EventRead::Ended;
        }
        let result = value.unchecked_into::<ReadableStreamReadResult>();
        if result.get_done().unwrap_or(true) {
            return EventRead::Ended;
        }
        let chunk = result.get_value();
        if chunk.is_undefined() || chunk.is_null() {
            return EventRead::Ended;
        }
        let bytes = js_sys::Uint8Array::new(&chunk);
        let data = bytes.to_vec();
        let Ok(text) = decoder.decode_with_u8_array_and_options(&data, &options) else {
            return EventRead::Failed;
        };
        let Ok(frames) = parser.push(&text) else {
            return EventRead::Failed;
        };
        for frame in frames {
            if !realtime_current(generation) {
                return EventRead::Aborted;
            }
            if let Some(id) = frame.id {
                REALTIME_LAST_ID.with(|slot| {
                    let current = *slot.borrow();
                    if current.is_none_or(|current| id > current) {
                        *slot.borrow_mut() = Some(id);
                    }
                });
            }
            match chat::parse_realtime_frame(&frame) {
                chat::RealtimeSignal::Resync => {
                    let thread = SELECTED.with(|slot| slot.borrow().is_some());
                    schedule_realtime_refresh(peer, document, thread);
                }
                chat::RealtimeSignal::Message { conversation_uuid } => {
                    let thread = selection_is(&conversation_uuid);
                    schedule_realtime_refresh(peer, document, thread);
                }
                chat::RealtimeSignal::Ignored => {}
            }
        }
    }
}

/// Arms one debounced repaint; repeated signals in the window share it.
fn schedule_realtime_refresh(peer: &ShellPeer, document: &Document, thread: bool) {
    if thread {
        REALTIME_THREAD.set(true);
    }
    if REALTIME_REFRESH.with(|slot| slot.borrow().is_some()) {
        return;
    }
    arm_realtime_refresh(peer.clone(), document.clone());
}

fn arm_realtime_refresh(peer: ShellPeer, document: Document) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let callback = Closure::<dyn FnMut()>::new(move || {
        REALTIME_REFRESH.with(|slot| *slot.borrow_mut() = None);
        run_realtime_refresh(peer.clone(), document.clone());
    });
    if let Ok(handle) = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        callback.as_ref().unchecked_ref(),
        REALTIME_REFRESH_DEBOUNCE_MS,
    ) {
        REALTIME_REFRESH.with(|slot| *slot.borrow_mut() = Some(handle));
        REALTIME_CALLBACK.with(|slot| *slot.borrow_mut() = Some(callback));
    }
}

/// Repaints the list and, when the signal touched the open thread, the thread.
///
/// One refresh at a time: a signal that arrives meanwhile sets
/// [`REALTIME_PENDING`] and gets the next round, so a burst cannot lose the last
/// message. Rows are merged, not replaced (see [`chat::merge_thread_rows`]).
fn run_realtime_refresh(peer: ShellPeer, document: Document) {
    if REALTIME_INFLIGHT.replace(true) {
        REALTIME_PENDING.set(true);
        return;
    }
    let thread = REALTIME_THREAD.replace(false);
    let revision = revision();
    let finish_peer = peer.clone();
    let finish_document = document.clone();
    spawn_local(async move {
        if same_revision(revision) {
            let labels = ChatLabels::from_main(&document);
            let selected = SELECTED.with(|slot| slot.borrow().clone());
            match (thread, selected) {
                (true, Some(conversation)) if !THREAD_MORE_INFLIGHT.get() => {
                    load_thread(&peer, &document, &conversation, &labels, false).await;
                }
                (true, Some(_)) => {
                    // An older page is in flight; retry the thread after it
                    // settles instead of collapsing the paging window.
                    REALTIME_PENDING.set(true);
                    load_conversations(&peer, &document, false).await;
                    probe_unread(&peer, &document).await;
                }
                _ => {
                    load_conversations(&peer, &document, false).await;
                    probe_unread(&peer, &document).await;
                }
            }
        }
        finish_realtime_refresh(finish_peer, finish_document);
    });
}

fn finish_realtime_refresh(peer: ShellPeer, document: Document) {
    REALTIME_INFLIGHT.set(false);
    let again = REALTIME_PENDING.replace(false) || REALTIME_THREAD.get();
    if again && REALTIME_REFRESH.with(|slot| slot.borrow().is_none()) {
        arm_realtime_refresh(peer, document);
    }
}

/// Abortable delay; returns whether the full delay elapsed.
pub(crate) async fn sleep_ms(delay: i32) -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        let _ =
            window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, delay.max(0));
    });
    JsFuture::from(promise).await.is_ok()
}

/// Restarts the idle lease whenever the user interacts with the document.
///
/// The lease only runs while keys are open: a locked chat has nothing to drop,
/// and repeated locks would turn into an ack/remint loop with the shell.
fn install_idle_listener(document: &Document) {
    let target = document.clone();
    let closure = Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
        if chat_v2::has_session() {
            schedule_idle(&target);
        }
    });
    for event in ["pointerdown", "keydown", "focusin"] {
        let _ = document.add_event_listener_with_callback(event, closure.as_ref().unchecked_ref());
    }
    IDLE_ACTIVITY.with(|slot| *slot.borrow_mut() = Some(closure));
}

/// (Re)arms the idle lease from the server-rendered value (`origin_bridge.md` §3).
fn schedule_idle(document: &Document) {
    let Some(window) = web_sys::window() else {
        return;
    };
    clear_idle_timer(&window);
    let raw = main_attr(document, view::IDLE_LEASE_ATTR);
    let lease = bridge::idle_lease_seconds(Some(&raw), i64::from(view::IDLE_LEASE_SECONDS));
    let document = document.clone();
    let callback = Closure::<dyn FnMut()>::new(move || {
        if !chat_v2::has_session() {
            return;
        }
        lock_keys(&document);
    });
    let millis = i32::try_from(lease.saturating_mul(1_000)).unwrap_or(i32::MAX);
    if let Ok(handle) = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        callback.as_ref().unchecked_ref(),
        millis,
    ) {
        IDLE.with(|slot| *slot.borrow_mut() = Some(handle));
        IDLE_CALLBACK.with(|slot| *slot.borrow_mut() = Some(callback));
    }
}

/// Idle lease expiry: zeroize the open keys and every rendered plaintext while
/// the bridge token stays alive. The next unlock re-reads the sealed profile.
///
/// A renewal ticket that arrives afterwards must not silently reopen the keys:
/// `IDLE_LOCKED` suppresses the automatic resolve until the user unlocks.
fn lock_keys(document: &Document) {
    cancel_voice_recording(document);
    crate::chat_devices::clear(document);
    crate::chat_recovery::clear(document);
    chat_v2::clear_session();
    IDLE_LOCKED.set(true);
    bump_revision();
    CONVERSATIONS_ROWS.with(|slot| slot.borrow_mut().clear());
    CONVERSATIONS_CURSOR.with(|slot| *slot.borrow_mut() = None);
    CONVERSATIONS_PAGED.set(false);
    THREAD_ROWS.with(|slot| slot.borrow_mut().clear());
    THREAD_CURSOR.with(|slot| *slot.borrow_mut() = None);
    THREAD_PAGED.set(false);
    clear_voice_media();
    clear_photos();
    clear_videos();
    clear_photo_stage(document);
    crate::web_share::reset(document);
    set_more_visible(document, view::CONVERSATIONS_MORE_ID, false);
    set_more_visible(document, view::THREAD_MORE_ID, false);
    for id in [view::CONVERSATIONS_ID, view::THREAD_ID] {
        if let Some(node) = document.get_element_by_id(id) {
            let node: &web_sys::Node = node.as_ref();
            node.set_text_content(Some(""));
        }
    }
    let labels = ChatLabels::from_main(document);
    set_unlock_state(
        document,
        view::UNLOCK_IDLE,
        &labels.unlock_idle,
        true,
        None,
        false,
    );
    let Some(peer) = SHELL.with(|slot| slot.borrow().clone()) else {
        return;
    };
    let document = document.clone();
    spawn_local(async move {
        load_conversations(&peer, &document, true).await;
        if let Some(conversation) = SELECTED.with(|slot| slot.borrow().clone()) {
            let labels = ChatLabels::from_main(&document);
            load_thread(&peer, &document, &conversation, &labels, true).await;
        }
    });
}

fn clear_timers() {
    if let Some(window) = web_sys::window() {
        clear_renewal(&window);
        clear_expiry(&window);
        clear_idle_timer(&window);
    }
}

/// Shell-initiated lock (or token expiry): drop the token, open keys, timers,
/// unread and every rendered conversation, then acknowledge the lock to the shell.
///
/// A local lock is not a session end: peers keep their own tokens, so this path
/// does not announce itself on the lifecycle channel.
fn lock(document: &Document, peer: &ShellPeer) {
    lock_surface(document);
    report(peer, bridge::MESSAGE_LOCKED);
}

/// A definitive rejection (`401`/`403`) means the shared shell session is gone:
/// lock this surface, acknowledge it to the shell, and tell peer documents of
/// the same origin so none keeps plaintext behind a dead session.
pub(crate) fn end_session(document: &Document, peer: &ShellPeer) {
    announce(lifecycle::SESSION_ENDED);
    lock(document, peer);
}

/// A peer document ended the session or wiped the profile: drop this surface
/// too and acknowledge the lock to this document's shell, without re-announcing
/// (the sender already did). A wiped profile also drops the account hint: the
/// next ticket must name the account before any resolve runs.
fn lock_from_peer(document: &Document, peer: &ShellPeer, kind: lifecycle::Kind) {
    if kind == lifecycle::Kind::ProfileWiped {
        IDENTITY.with(|slot| *slot.borrow_mut() = None);
    }
    lock_surface(document);
    report(peer, bridge::MESSAGE_LOCKED);
}

/// Drops the bridge token and every plaintext surface; no ack.
fn lock_surface(document: &Document) {
    TOKEN.with(|slot| *slot.borrow_mut() = None);
    cancel_voice_recording(document);
    crate::chat_devices::clear(document);
    chat_v2::forget_runtime();
    IDLE_LOCKED.set(false);
    bump_revision();
    stop_realtime(document, true);
    clear_timers();
    hide_unread(document);
    clear_chat(document);
    clear_photo_stage(document);
    crate::web_share::reset(document);
    reset_unlock(document);
    set_state(document, view::BRIDGE_LOCKED);
    set_status(document, peer_label(document, view::LABEL_LOCKED_ATTR));
}

/// The shell ended the session: lock, wipe the legacy v1 sealed profile and the
/// plaintext caches of this origin, then acknowledge the logout. The sealed v2
/// stores are owner-scoped and survive, like Android sign-out: another account
/// opens its own namespace and cannot read this owner's store, and the same
/// account unlocks it again without a password.
///
/// The wipe holds the cross-tab owner gate, the same one the resolve holds, so a
/// queued resolve cannot write a profile after the wipe. The ack is only sent
/// after the wipe: a failed wipe reports `bridge:error` instead of pretending the
/// profile is gone. A successful wipe is also announced to peer documents: they
/// share the namespace and must drop their open material.
fn logout(document: &Document, peer: &ShellPeer) {
    let owner = IDENTITY.with(|slot| slot.borrow().clone());
    lock_surface(document);
    IDENTITY.with(|slot| *slot.borrow_mut() = None);
    let profile_id = messaging_profile_id(&peer.origin);
    let peer = peer.clone();
    spawn_local(async move {
        let wipe = || async {
            match WebFscpKeyStorage::open(&profile_id).await {
                Ok(mut storage) => storage.clear_all_profiles().await.is_ok(),
                Err(_) => false,
            }
        };
        let wiped_v1 = match owner.as_deref() {
            Some(owner) => WebLocksExecutor.run(owner, wipe).await,
            None => wipe().await,
        };
        let wiped = wiped_v1 && chat_v2::clear_store_profile().await;
        if wiped {
            announce_with(lifecycle::PROFILE_WIPED, owner.as_deref());
            report(&peer, bridge::MESSAGE_LOGGED_OUT);
        } else {
            report(&peer, bridge::MESSAGE_ERROR);
        }
    });
}

/// Puts the unlock panel back into its initial waiting phase.
fn reset_unlock(document: &Document) {
    IDLE_LOCKED.set(false);
    crate::chat_recovery::clear(document);
    if let Some(window) = web_sys::window() {
        clear_idle_timer(&window);
    }
    set_unlock_state(
        document,
        view::UNLOCK_WAITING,
        &config_attr(document, view::LABEL_UNLOCK_WAITING_ATTR),
        false,
        None,
        false,
    );
    clear_value(document, view::UNLOCK_PASSWORD_ID);
}

fn fail(peer: &ShellPeer, document: &Document) {
    TOKEN.with(|slot| *slot.borrow_mut() = None);
    cancel_voice_recording(document);
    chat_v2::forget_runtime();
    IDLE_LOCKED.set(false);
    bump_revision();
    stop_realtime(document, true);
    clear_timers();
    clear_chat(document);
    reset_unlock(document);
    set_state(document, view::BRIDGE_ERROR);
    set_status(document, peer_label(document, view::LABEL_ERROR_ATTR));
    report(peer, bridge::MESSAGE_ERROR);
}

/// Posts one closed chat → shell message; failures are not recoverable and must
/// not break the visible state.
fn report(peer: &ShellPeer, kind: &str) {
    let message = JsValue::from_str(&serde_json::json!({ "type": kind }).to_string());
    let _ = peer.window.post_message(&message, &peer.origin);
}

/// Tells the shell whether the chat unlock modal covers the iframe, so the
/// shell dims its sidebar like the Next full-viewport modal backdrop.
fn report_modal(open: bool) {
    let message =
        JsValue::from_str(&serde_json::json!({ "type": "chat:modal", "open": open }).to_string());
    SHELL.with(|slot| {
        if let Some(peer) = slot.borrow().as_ref() {
            let _ = peer.window.post_message(&message, &peer.origin);
        }
    });
}

fn peer_label(document: &Document, attribute: &str) -> String {
    main_attr(document, attribute)
}

fn main_attr(document: &Document, attribute: &str) -> String {
    document
        .get_element_by_id(MAIN_ELEMENT_ID)
        .and_then(|main| main.get_attribute(attribute))
        .unwrap_or_default()
}

/// Label attribute from the hidden chat-label node, falling back to `<main>`.
pub(crate) fn config_attr(document: &Document, attribute: &str) -> String {
    for id in [
        view::LABELS_ID,
        view::VOICE_LABELS_ID,
        view::PHOTO_LABELS_ID,
        view::VIDEO_LABELS_ID,
        view::SHARE_LABELS_ID,
        view::DEVICES_LABELS_ID,
        view::DEVICES_CONVERT_LABELS_ID,
        view::RECOVERY_LABELS_ID,
    ] {
        if let Some(value) = document
            .get_element_by_id(id)
            .and_then(|node| node.get_attribute(attribute))
        {
            return value;
        }
    }
    document
        .get_element_by_id(MAIN_ELEMENT_ID)
        .and_then(|main| main.get_attribute(attribute))
        .unwrap_or_default()
}

fn set_state(document: &Document, state: &str) {
    if let Some(root) = document.document_element() {
        let _ = root.set_attribute(view::BRIDGE_STATE_ATTR, state);
    }
}

fn set_status(document: &Document, text: String) {
    if let Some(element) = document.get_element_by_id(view::BRIDGE_STATUS_ID) {
        let node: &web_sys::Node = element.as_ref();
        node.set_text_content(Some(&text));
    }
}

fn show_unread(document: &Document, count: u64) {
    if count == 0 {
        hide_unread(document);
        return;
    }
    if let Some(element) = document.get_element_by_id(view::BRIDGE_UNREAD_ID) {
        let _ = element.remove_attribute("hidden");
        let node: &web_sys::Node = element.as_ref();
        node.set_text_content(Some(&count.to_string()));
    }
}

fn hide_unread(document: &Document) {
    if let Some(element) = document.get_element_by_id(view::BRIDGE_UNREAD_ID) {
        let _ = element.set_attribute("hidden", "");
        let node: &web_sys::Node = element.as_ref();
        node.set_text_content(Some(""));
    }
}

fn now() -> i64 {
    (js_sys::Date::now() / 1000.0) as i64
}

/// Whether the bridge still runs the session the request started in.
pub(crate) fn same_revision(revision: u64) -> bool {
    self::revision() == revision
}

/// Whether `uuid` is still the conversation the viewer selected; a late
/// response for a previously opened conversation must not replace the thread.
fn selection_is(uuid: &str) -> bool {
    SELECTED.with(|slot| slot.borrow().as_deref() == Some(uuid))
}

pub(crate) fn revision() -> u64 {
    REVISION.with(std::cell::Cell::get)
}

fn bump_revision() {
    REVISION.with(|slot| slot.set(slot.get().wrapping_add(1)));
}

/// Delay from `now` to `at` (unix seconds) in milliseconds, clamped to `i32`.
fn delay_ms(at: i64) -> i32 {
    let millis = at.saturating_sub(now()).saturating_mul(1_000);
    i32::try_from(millis).unwrap_or(i32::MAX)
}
