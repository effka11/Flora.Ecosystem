#![forbid(unsafe_code)]
//! DOM/fetch adapter for the `chat` route group's origin bridge.
//!
//! The page is SSR-only; this entry never hydrates a view. It installs one
//! `message` listener, validates the sender through [`crate::bridge`], exchanges
//! the ticket for a bridge token at the shell, probes the proxy with
//! `/api/messaging/unread-count`, schedules renewal and repaints the three
//! shell-owned status nodes. Any failure leaves the page readable and tells the
//! user to reopen chat from Flora.

use std::cell::RefCell;

use flora_client_api_contracts::BridgeExchangeRequest;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Document, Headers, MessageEvent, Request, RequestInit, Response, Window};

use social_web_view::hydration::MAIN_ELEMENT_ID;
use social_web_view::messaging as view;

use crate::bridge;

thread_local! {
    /// Shell origin and the exact window that may post tickets.
    static SHELL: RefCell<Option<ShellPeer>> = const { RefCell::new(None) };
    /// Live token; never persisted, never leaves this document.
    static TOKEN: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Pending renewal timer.
    static RENEW: RefCell<Option<i32>> = const { RefCell::new(None) };
    /// Renewal closure kept alive for the page lifetime.
    static RENEW_CALLBACK: RefCell<Option<Closure<dyn FnMut()>>> = const { RefCell::new(None) };
    /// Message listener kept alive for the page lifetime.
    static LISTENER: RefCell<Option<Closure<dyn FnMut(MessageEvent)>>> = const { RefCell::new(None) };
}

#[derive(Clone)]
struct ShellPeer {
    origin: String,
    window: Window,
    exchange_url: String,
    unread_url: String,
}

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
    SHELL.with(|slot| *slot.borrow_mut() = Some(peer.clone()));
    post(&peer, bridge::MESSAGE_READY)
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
    if let Ok(opener) = window.opener()
        && let Ok(opener) = opener.dyn_into::<Window>()
        && !same_window(&opener, window)
    {
        return Some(opener);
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
            bridge::RemoteMessage::Ticket { request, exp } => {
                spawn_exchange(peer.clone(), document.clone(), request, exp);
            }
            bridge::RemoteMessage::Lock | bridge::RemoteMessage::Logout => lock(&document),
            // Renewal is chat → shell; a shell-originated renew carries no ticket.
            bridge::RemoteMessage::Renew => {}
        }
    })
}

fn spawn_exchange(peer: ShellPeer, document: Document, request: BridgeExchangeRequest, exp: i64) {
    spawn_local(async move {
        let body = match bridge::exchange_body(&request) {
            Ok(body) => body,
            Err(_) => {
                fail(&document);
                return;
            }
        };
        let status_and_body = match exchange(&peer, &body).await {
            Ok(value) => value,
            Err(_) => {
                fail(&document);
                return;
            }
        };
        let token = match bridge::parse_exchange(status_and_body.0, &status_and_body.1, now()) {
            Ok(token) => token,
            Err(_) => {
                fail(&document);
                return;
            }
        };
        TOKEN.with(|slot| *slot.borrow_mut() = Some(token.token.as_str().to_string()));
        set_state(&document, view::BRIDGE_CONNECTED);
        set_status(&document, peer_label(&document, view::LABEL_CONNECTED_ATTR));
        schedule_renewal(peer.clone(), exp);
        probe_unread(peer, document).await;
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

async fn probe_unread(peer: ShellPeer, document: Document) {
    let Some(token) = TOKEN.with(|slot| slot.borrow().clone()) else {
        return;
    };
    let Some(window) = web_sys::window() else {
        return;
    };
    let Ok(headers) = Headers::new() else {
        return;
    };
    if headers
        .set("authorization", &format!("Bearer {token}"))
        .is_err()
    {
        return;
    }
    let init = RequestInit::new();
    init.set_method("GET");
    init.set_mode(web_sys::RequestMode::Cors);
    init.set_credentials(web_sys::RequestCredentials::Omit);
    init.set_headers_headers(&headers);
    let Ok(request) = Request::new_with_str_and_init(&peer.unread_url, &init) else {
        return;
    };
    let Ok(value) = JsFuture::from(window.fetch_with_request(&request)).await else {
        set_state(&document, view::BRIDGE_ERROR);
        return;
    };
    let Ok(response) = value.dyn_into::<Response>() else {
        set_state(&document, view::BRIDGE_ERROR);
        return;
    };
    if !response.ok() {
        fail(&document);
        return;
    }
    let Ok(promise) = response.text() else {
        fail(&document);
        return;
    };
    let Ok(text) = JsFuture::from(promise).await else {
        return;
    };
    if let Some(count) = text
        .as_string()
        .and_then(|body| bridge::parse_unread_count(&body))
    {
        show_unread(&document, count);
    }
}

fn schedule_renewal(peer: ShellPeer, exp: i64) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let delay_ms = bridge::renewal_due(exp)
        .saturating_sub(now())
        .saturating_mul(1_000);
    let delay = i32::try_from(delay_ms).unwrap_or(i32::MAX);
    clear_renewal(&window);
    let callback = Closure::<dyn FnMut()>::new(move || {
        let _ = post(&peer, bridge::MESSAGE_RENEW);
    });
    if let Ok(handle) = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        callback.as_ref().unchecked_ref(),
        delay,
    ) {
        RENEW.with(|slot| *slot.borrow_mut() = Some(handle));
        RENEW_CALLBACK.with(|slot| *slot.borrow_mut() = Some(callback));
    }
}

fn clear_renewal(window: &Window) {
    if let Some(handle) = RENEW.with(|slot| slot.borrow_mut().take()) {
        window.clear_timeout_with_handle(handle);
    }
    RENEW_CALLBACK.with(|slot| *slot.borrow_mut() = None);
}

fn lock(document: &Document) {
    TOKEN.with(|slot| *slot.borrow_mut() = None);
    if let Some(window) = web_sys::window() {
        clear_renewal(&window);
    }
    hide_unread(document);
    set_state(document, view::BRIDGE_LOCKED);
    set_status(document, peer_label(document, view::LABEL_LOCKED_ATTR));
}

fn fail(document: &Document) {
    TOKEN.with(|slot| *slot.borrow_mut() = None);
    set_state(document, view::BRIDGE_ERROR);
    set_status(document, peer_label(document, view::LABEL_ERROR_ATTR));
}

fn post(peer: &ShellPeer, kind: &str) -> Result<(), JsValue> {
    let message = JsValue::from_str(&serde_json::json!({ "type": kind }).to_string());
    peer.window.post_message(&message, &peer.origin)
}

fn peer_label(document: &Document, attribute: &str) -> String {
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
