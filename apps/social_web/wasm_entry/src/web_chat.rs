#![forbid(unsafe_code)]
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

use std::cell::RefCell;

use flora_client_api_contracts::{BridgeExchangeRequest, ConversationsPageDto, MessagesPageDto};
use flora_client_web::fscp_profile::{
    FscpBootstrapStatus, FscpLocalMaterial, FscpResolveOptions, FscpResolvePorts, FscpRetryOptions,
    KeyStorage, OwnerSerializer, resolve_fscp_material_on_device,
};
use flora_client_web::web::{
    WebClock, WebFscpKeyStorage, WebLocksExecutor, WebRng, WebSecureRandom, WebSleeper,
};
use uuid::Uuid;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AbortController, AbortSignal, BroadcastChannel, Document, Element, Event, Headers,
    HtmlInputElement, HtmlTextAreaElement, MessageEvent, ReadableStreamDefaultReader,
    ReadableStreamReadResult, Request, RequestInit, Response, TextDecodeOptions, TextDecoder,
    Window,
};

use social_web_view::hydration::MAIN_ELEMENT_ID;
use social_web_view::messaging as view;

use crate::bridge;
use crate::chat::{self, ChatError, MessageDecryptor};
use crate::chat_api::{self, JsonHttp};
use crate::chat_crypto;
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
    /// Thread older-page control listener.
    static THREAD_MORE_CLICK: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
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
}

type PeerListener = RefCell<Option<Closure<dyn FnMut(MessageEvent)>>>;

#[derive(Clone)]
struct ShellPeer {
    origin: String,
    window: Window,
    exchange_url: String,
    unread_url: String,
}

/// Localized labels the SSR page hands to the entry as `data-flora-label-*`.
struct ChatLabels {
    locked_preview: String,
    attachment: String,
    sender_me: String,
    sender_them: String,
    unread: String,
    unlocking: String,
    unlock_ready: String,
    unlock_degraded: String,
    unlock_needs: String,
    unlock_wrong: String,
    unlock_no_backup: String,
    unlock_idle: String,
    unlock_unavailable: String,
    unlock_error: String,
    composer_empty: String,
    composer_error: String,
}

impl ChatLabels {
    fn from_main(document: &Document) -> Self {
        Self {
            locked_preview: config_attr(document, view::LABEL_LOCKED_PREVIEW_ATTR),
            attachment: config_attr(document, view::LABEL_ATTACHMENT_ATTR),
            sender_me: config_attr(document, view::LABEL_SENDER_ME_ATTR),
            sender_them: config_attr(document, view::LABEL_SENDER_THEM_ATTR),
            unread: config_attr(document, view::LABEL_UNREAD_ATTR),
            unlocking: config_attr(document, view::LABEL_UNLOCKING_ATTR),
            unlock_ready: config_attr(document, view::LABEL_UNLOCK_READY_ATTR),
            unlock_degraded: config_attr(document, view::LABEL_UNLOCK_DEGRADED_ATTR),
            unlock_needs: config_attr(document, view::LABEL_UNLOCK_NEEDS_ATTR),
            unlock_wrong: config_attr(document, view::LABEL_UNLOCK_WRONG_ATTR),
            unlock_no_backup: config_attr(document, view::LABEL_UNLOCK_NO_BACKUP_ATTR),
            unlock_idle: config_attr(document, view::LABEL_UNLOCK_IDLE_ATTR),
            unlock_unavailable: config_attr(document, view::LABEL_UNLOCK_UNAVAILABLE_ATTR),
            unlock_error: config_attr(document, view::LABEL_UNLOCK_ERROR_ATTR),
            composer_empty: config_attr(document, view::LABEL_COMPOSER_EMPTY_ATTR),
            composer_error: config_attr(document, view::LABEL_COMPOSER_ERROR_ATTR),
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
    SHELL.with(|slot| *slot.borrow_mut() = Some(peer.clone()));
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
                adopt_identity(user_uuid);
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
        let revision = revision();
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
        if !same_revision(revision) {
            return;
        }
        TOKEN.with(|slot| *slot.borrow_mut() = Some(token.token.as_str().to_string()));
        bump_revision();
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
            spawn_unlock(peer.clone(), document.clone(), None);
        }
        load_conversations(&peer, &document, false).await;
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
async fn request(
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

/// Bridge-authorized transport for the FSCP E2E port.
struct WebJsonHttp {
    token: String,
}

impl JsonHttp for WebJsonHttp {
    async fn send<'a>(
        &'a self,
        method: &'a str,
        url: &'a str,
        body: Option<&'a str>,
    ) -> Result<(u16, String), ()> {
        request(method, url, &self.token, body).await
    }
}

/// Decryptor backed by the open material of the current viewer.
struct LiveDecryptor<'a> {
    viewer: &'a str,
    material: &'a FscpLocalMaterial,
}

impl MessageDecryptor for LiveDecryptor<'_> {
    fn decrypt_text(&self, wire: &str) -> Option<String> {
        chat_crypto::open_text(wire, self.viewer, self.material)
    }
}

/// Runs the decoded rows with the viewer's decryptor when keys are open.
fn with_decryptor<T>(run: impl FnOnce(Option<&dyn MessageDecryptor>) -> T) -> T {
    let viewer = IDENTITY.with(|slot| slot.borrow().clone());
    FSCP.with(|slot| {
        let material = slot.borrow();
        let decryptor = material
            .as_ref()
            .zip(viewer.as_deref())
            .map(|(material, viewer)| LiveDecryptor { viewer, material });
        run(decryptor
            .as_ref()
            .map(|decryptor| decryptor as &dyn MessageDecryptor))
    })
}

/// Takes the shell-provided account hint from a ticket message.
///
/// A changed account drops the open material: keys of the previous account must
/// never leak into the next session. The sealed slot itself is not wiped here
/// (it stays fail-closed on a cross-account read); `bridge:logout` clears it.
fn adopt_identity(user_uuid: Option<String>) {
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
        FSCP.with(|slot| *slot.borrow_mut() = None);
    }
}

/// Origin namespace of the sealed FSCP profile (`messaging.<host>.v1`).
fn messaging_profile_id(shell_origin: &str) -> String {
    let host = shell_origin
        .split_once("://")
        .map_or(shell_origin, |(_, rest)| rest);
    format!(
        "messaging.{}.v1",
        host.trim_end_matches('/').to_ascii_lowercase()
    )
}

/// Resolves the account's FSCP material, restoring it from the password backup
/// when the resolve asks for one.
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
    let profile_id = messaging_profile_id(&peer.origin);
    let revision = revision();
    spawn_local(async move {
        let outcome =
            resolve_material(&peer, &token, &owner, &profile_id, password.as_deref()).await;
        UNLOCK_INFLIGHT.set(false);
        if !same_revision(revision) {
            return;
        }
        apply_unlock_outcome(&document, &labels, outcome);
    });
}

enum UnlockOutcome {
    Ready(FscpLocalMaterial),
    Degraded(FscpLocalMaterial),
    NeedsPassword,
    WrongPassword,
    NoBackup,
    Unavailable,
    Failed,
}

async fn resolve_material(
    peer: &ShellPeer,
    token: &str,
    owner: &str,
    profile_id: &str,
    password: Option<&str>,
) -> UnlockOutcome {
    let http = WebJsonHttp {
        token: token.to_string(),
    };
    let api = chat_api::BridgeE2eApi::new(&http, &peer.origin);
    let Ok(mut storage) = WebFscpKeyStorage::open(profile_id).await else {
        return UnlockOutcome::Unavailable;
    };
    let mut rng = WebRng;
    let retry_options = FscpRetryOptions::default();
    let outcome = resolve_fscp_material_on_device(
        FscpResolvePorts {
            api: &api,
            storage: &mut storage,
            serializer: &WebLocksExecutor,
            clock: &WebClock,
            sleeper: &WebSleeper,
            rng: &mut rng,
            retry_options: &retry_options,
            observer: &(),
        },
        FscpResolveOptions {
            owner_user_uuid: owner,
            account_password: password,
            prefer_backup_over_local: false,
            force_restore_from_backup_on_login: false,
            deadline: None,
        },
    )
    .await;
    let Ok(outcome) = outcome else {
        return UnlockOutcome::Failed;
    };
    let status = outcome.bootstrap.status;
    let material = outcome.bootstrap.material;
    match status {
        FscpBootstrapStatus::Ready => material.map_or(UnlockOutcome::Failed, UnlockOutcome::Ready),
        FscpBootstrapStatus::TransientError => {
            material.map_or(UnlockOutcome::Failed, UnlockOutcome::Degraded)
        }
        FscpBootstrapStatus::NeedsRestore => UnlockOutcome::NeedsPassword,
        FscpBootstrapStatus::WrongPassword => UnlockOutcome::WrongPassword,
        FscpBootstrapStatus::BackupNotFound => UnlockOutcome::NoBackup,
        FscpBootstrapStatus::KeyMismatch
        | FscpBootstrapStatus::OrphanLocalProfile
        | FscpBootstrapStatus::RegistrationPending
        | FscpBootstrapStatus::NotInitialized
        | _ => UnlockOutcome::Failed,
    }
}

fn apply_unlock_outcome(document: &Document, labels: &ChatLabels, outcome: UnlockOutcome) {
    // Renewal re-resolves the same material; it must not restart the idle clock,
    // otherwise a bridge that renews every few minutes would never idle-lock.
    let keys_were_open = FSCP.with(|slot| slot.borrow().is_some());
    match outcome {
        UnlockOutcome::Ready(material) => {
            FSCP.with(|slot| *slot.borrow_mut() = Some(material));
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
        UnlockOutcome::Degraded(material) => {
            FSCP.with(|slot| *slot.borrow_mut() = Some(material));
            set_unlock_state(
                document,
                view::UNLOCK_DEGRADED,
                &labels.unlock_degraded,
                false,
                None,
                false,
            );
            if !keys_were_open {
                schedule_idle(document);
            }
            reload_open_conversation(document);
        }
        UnlockOutcome::NeedsPassword => {
            set_unlock_state(
                document,
                view::UNLOCK_NEEDS_PASSWORD,
                &labels.unlock_needs,
                true,
                None,
                false,
            );
        }
        UnlockOutcome::WrongPassword => set_unlock_state(
            document,
            view::UNLOCK_WRONG_PASSWORD,
            &labels.unlock_needs,
            true,
            Some(&labels.unlock_wrong),
            false,
        ),
        UnlockOutcome::NoBackup => set_unlock_state(
            document,
            view::UNLOCK_NO_BACKUP,
            &labels.unlock_no_backup,
            false,
            None,
            false,
        ),
        UnlockOutcome::Unavailable => set_unlock_state(
            document,
            view::UNLOCK_UNAVAILABLE,
            &labels.unlock_unavailable,
            false,
            None,
            false,
        ),
        UnlockOutcome::Failed => set_unlock_state(
            document,
            view::UNLOCK_ERROR,
            &labels.unlock_error,
            false,
            None,
            false,
        ),
    }
}

/// Applies one unlock phase to the document and the unlock panel.
fn set_unlock_state(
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
    set_text(document, view::UNLOCK_STATUS_ID, status);
    toggle_hidden(document, view::UNLOCK_FORM_ID, !form);
    toggle_hidden(document, view::UNLOCK_ERROR_ID, error.is_none());
    if let Some(error) = error {
        set_text(document, view::UNLOCK_ERROR_ID, error);
    }
    toggle_hidden(document, view::LOCKED_ID, composer);
    toggle_hidden(document, view::COMPOSER_ID, !composer);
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
            let labels = ChatLabels::from_main(document);
            let fresh = with_decryptor(|decryptor| {
                chat::conversation_rows(&page, &labels.locked_preview, decryptor)
            });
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
    cursor: Option<&str>,
) -> Result<MessagesPageDto, ChatError> {
    let url = chat::messages_url_with_cursor(&peer.origin, conversation_uuid, cursor)?;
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
                let labels = ChatLabels::from_main(&document);
                let fresh = with_decryptor(|decryptor| {
                    chat::conversation_rows(&page, &labels.locked_preview, decryptor)
                });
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
        let outcome = fetch_messages_page(&peer, &token, &conversation, Some(&cursor)).await;
        THREAD_MORE_INFLIGHT.set(false);
        if !same_revision(revision) || !selection_is(&conversation) {
            set_more_busy(&document, view::THREAD_MORE_ID, false);
            return;
        }
        set_more_busy(&document, view::THREAD_MORE_ID, false);
        match outcome {
            Ok(page) => {
                let older = with_decryptor(|decryptor| {
                    chat::message_rows(&page, &labels.locked_preview, &labels.attachment, decryptor)
                });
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
    let page = match fetch_messages_page(peer, &token, conversation_uuid, None).await {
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
    let fresh = with_decryptor(|decryptor| {
        chat::message_rows(&page, &labels.locked_preview, &labels.attachment, decryptor)
    });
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
    if let Ok(url) = chat::read_url(&peer.origin, conversation_uuid) {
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
            let peer_uuid = button
                .get_attribute("data-conversation-peer")
                .unwrap_or_default();
            select_conversation(peer.clone(), document.clone(), uuid, name, peer_uuid);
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
    install_unlock_listener(peer, document);
    install_composer_listener(peer, document);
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
        spawn_unlock(peer.clone(), document.clone(), password);
    });
    let _ = form.add_event_listener_with_callback("submit", closure.as_ref().unchecked_ref());
    UNLOCK_SUBMIT.with(|slot| *slot.borrow_mut() = Some(closure));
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
        let Some(viewer) = IDENTITY.with(|slot| slot.borrow().clone()) else {
            show_composer_error(&document, &labels.composer_error);
            return;
        };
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
        if FSCP.with(|slot| slot.borrow().is_none()) {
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
            let result =
                send_message(&peer, &token, &conversation, &peer_uuid, &viewer, &text).await;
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
    Failed,
}

async fn send_message(
    peer: &ShellPeer,
    token: &str,
    conversation_uuid: &str,
    peer_uuid: &str,
    viewer: &str,
    text: &str,
) -> Result<(), SendFailure> {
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
    let receiver_key =
        chat_crypto::peer_key_from_value(&key_value).map_err(|_| SendFailure::Failed)?;

    let wire = FSCP.with(|slot| {
        let guard = slot.borrow();
        let material = guard.as_ref().ok_or(SendFailure::Failed)?;
        let created_at = js_sys::Date::new_0()
            .to_iso_string()
            .as_string()
            .unwrap_or_default();
        chat_crypto::build_text_wire(
            &mut WebSecureRandom,
            material,
            Uuid::now_v7(),
            Uuid::now_v7(),
            viewer,
            peer_uuid,
            &receiver_key,
            &created_at,
            text,
        )
        .map_err(|_| SendFailure::Failed)
    })?;

    let url =
        chat::send_message_url(&peer.origin, conversation_uuid).map_err(|_| SendFailure::Failed)?;
    let request_body = chat::send_message_request(&wire);
    let body = serde_json::to_string(&request_body).map_err(|_| SendFailure::Failed)?;
    let (status, response) = request("POST", &url, token, Some(&body))
        .await
        .map_err(|()| SendFailure::Failed)?;
    match status {
        200 => chat::parse_send_result(status, &response)
            .map(|_| ())
            .map_err(|_| SendFailure::Failed),
        401 => Err(SendFailure::Unauthorized),
        _ => Err(SendFailure::Failed),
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

fn select_conversation(
    peer_window: ShellPeer,
    document: Document,
    uuid: String,
    name: String,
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
    mark_selected(&document, &uuid);
    set_peer_name(&document, &name);
    toggle_hidden(&document, view::THREAD_EMPTY_ID, true);
    hide_chat_error(&document);
    THREAD_ROWS.with(|slot| slot.borrow_mut().clear());
    THREAD_CURSOR.with(|slot| *slot.borrow_mut() = None);
    THREAD_PAGED.set(false);
    set_more_visible(&document, view::THREAD_MORE_ID, false);
    clear_children(&document, view::THREAD_ID);
    let labels = ChatLabels::from_main(&document);
    spawn_local(async move {
        load_thread(&peer_window, &document, &uuid, &labels, false).await;
    });
}

fn render_conversations(document: &Document, rows: &[chat::ConversationRow], labels: &ChatLabels) {
    let Some(list) = document.get_element_by_id(view::CONVERSATIONS_ID) else {
        return;
    };
    clear_children(document, view::CONVERSATIONS_ID);
    let selected = SELECTED.with(|slot| slot.borrow().clone());
    let mut selection_still_listed = false;
    for row in rows {
        if selected.as_deref() == Some(row.conversation_uuid.as_str()) {
            selection_still_listed = true;
        }
        let Some(item) = create(document, "li", "") else {
            continue;
        };
        let Some(button) = create(document, "button", "flora-chat__conversation") else {
            continue;
        };
        let _ = button.set_attribute("type", "button");
        let _ = button.set_attribute("data-conversation", &row.conversation_uuid);
        let _ = button.set_attribute("data-conversation-name", &row.name);
        let _ = button.set_attribute("data-conversation-peer", &row.peer_uuid);
        if selected.as_deref() == Some(row.conversation_uuid.as_str()) {
            let _ = button.set_attribute("aria-current", "true");
        }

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
        append_time(document, &header, "flora-chat__conversation-time", &row.at);
        if row.unread > 0 {
            let Some(badge) = create(document, "span", "flora-chat__conversation-unread") else {
                continue;
            };
            // The visible number alone is a poor accessible name; the hidden
            // prefix joins the button's name as "Unread messages: 3".
            append_text(
                document,
                &badge,
                "span",
                "flora-visually-hidden",
                &format!("{}: ", labels.unread),
            );
            append_text(document, &badge, "span", "", &row.unread.to_string());
            let _ = header.append_child(&badge);
        }
        let _ = button.append_child(&header);
        if !row.preview.is_empty() {
            append_text(
                document,
                &button,
                "p",
                "flora-chat__conversation-preview",
                &row.preview,
            );
        }
        let _ = item.append_child(&button);
        let _ = list.append_child(&item);
    }
    toggle_hidden(document, view::LIST_EMPTY_ID, !rows.is_empty());
    if rows.is_empty() || (selected.is_some() && !selection_still_listed) {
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
        append_text(document, &item, "p", "flora-chat__message-text", &row.text);
        append_time(document, &item, "flora-chat__message-time", &row.at);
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
    THREAD_ROWS.with(|slot| slot.borrow_mut().clear());
    THREAD_CURSOR.with(|slot| *slot.borrow_mut() = None);
    THREAD_PAGED.set(false);
    set_more_visible(document, view::THREAD_MORE_ID, false);
    clear_children(document, view::THREAD_ID);
    set_peer_name(document, "");
    toggle_hidden(document, view::PEER_NAME_ID, true);
    toggle_hidden(document, view::THREAD_EMPTY_ID, false);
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

fn set_peer_name(document: &Document, name: &str) {
    if let Some(element) = document.get_element_by_id(view::PEER_NAME_ID) {
        element.set_text_content(Some(name));
        toggle_hidden(document, view::PEER_NAME_ID, name.is_empty());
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

fn format_time(document: &Document, iso: &str) -> String {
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
    if let Some(window) = web_sys::window() {
        if let Some(handle) = REALTIME_REFRESH.with(|slot| slot.borrow_mut().take()) {
            window.clear_timeout_with_handle(handle);
        }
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
async fn sleep_ms(delay: i32) -> bool {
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
        if FSCP.with(|slot| slot.borrow().is_some()) {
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
        if FSCP.with(|slot| slot.borrow().is_none()) {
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
    FSCP.with(|slot| *slot.borrow_mut() = None);
    IDLE_LOCKED.set(true);
    bump_revision();
    CONVERSATIONS_ROWS.with(|slot| slot.borrow_mut().clear());
    CONVERSATIONS_CURSOR.with(|slot| *slot.borrow_mut() = None);
    CONVERSATIONS_PAGED.set(false);
    THREAD_ROWS.with(|slot| slot.borrow_mut().clear());
    THREAD_CURSOR.with(|slot| *slot.borrow_mut() = None);
    THREAD_PAGED.set(false);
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
fn end_session(document: &Document, peer: &ShellPeer) {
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
    FSCP.with(|slot| *slot.borrow_mut() = None);
    IDLE_LOCKED.set(false);
    bump_revision();
    stop_realtime(document, true);
    clear_timers();
    hide_unread(document);
    clear_chat(document);
    reset_unlock(document);
    set_state(document, view::BRIDGE_LOCKED);
    set_status(document, peer_label(document, view::LABEL_LOCKED_ATTR));
}

/// The shell ended the session: lock, wipe the sealed FSCP profile so the next
/// account never inherits this origin namespace, then acknowledge the logout.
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
        let wiped = match owner.as_deref() {
            Some(owner) => WebLocksExecutor.run(owner, wipe).await,
            None => wipe().await,
        };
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
    FSCP.with(|slot| *slot.borrow_mut() = None);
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
fn config_attr(document: &Document, attribute: &str) -> String {
    document
        .get_element_by_id(view::LABELS_ID)
        .and_then(|node| node.get_attribute(attribute))
        .or_else(|| {
            document
                .get_element_by_id(MAIN_ELEMENT_ID)
                .and_then(|main| main.get_attribute(attribute))
        })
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
fn same_revision(revision: u64) -> bool {
    self::revision() == revision
}

/// Whether `uuid` is still the conversation the viewer selected; a late
/// response for a previously opened conversation must not replace the thread.
fn selection_is(uuid: &str) -> bool {
    SELECTED.with(|slot| slot.borrow().as_deref() == Some(uuid))
}

fn revision() -> u64 {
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
