#![forbid(unsafe_code)]
//! Wasm exports: the only symbols the production route-group artifact exposes.
//!
//! Domain crates linked into this artifact are libraries; nothing from
//! `flora-client-web` is re-exported through the facade.

use std::sync::atomic::{AtomicBool, Ordering};

use wasm_bindgen::prelude::*;

use social_web_view::content::{self, PageData};
use social_web_view::hydration::{self, MAIN_ELEMENT_ID, PAYLOAD_ATTR, SIGNATURE_ATTR};

static HYDRATION_STARTED: AtomicBool = AtomicBool::new(false);
static PANIC_HOOK: AtomicBool = AtomicBool::new(false);

/// Routes a panic message to the console instead of trapping silently; the
/// observability sink is P6-1, the message is the contract-testable part today.
fn install_panic_hook() {
    if PANIC_HOOK.swap(true, Ordering::SeqCst) {
        return;
    }
    std::panic::set_hook(Box::new(|info| {
        web_sys::console::error_1(&JsValue::from_str(&format!("flora-entry panic: {info}")));
    }));
}

/// Entry ABI version; the loader and the Service Worker compare it.
#[wasm_bindgen]
pub fn entry_abi_version() -> u32 {
    crate::entry::ENTRY_ABI_VERSION
}

/// Boots the entry: adopts the SSR DOM when the page carries a payload.
#[wasm_bindgen]
pub fn start() -> Result<(), JsValue> {
    hydrate_if_present()
}

/// Adopts the SSR DOM. Idempotent per page.
#[wasm_bindgen]
pub fn hydrate() -> Result<(), JsValue> {
    hydrate_if_present()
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

fn hydrate_if_present() -> Result<(), JsValue> {
    install_panic_hook();
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("flora-entry: no window"))?;
    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("flora-entry: no document"))?;
    let Some(main) = document.get_element_by_id(MAIN_ELEMENT_ID) else {
        return Ok(());
    };
    let Some(payload) = main.get_attribute(PAYLOAD_ATTR) else {
        // Error pages and future non-hydrated routes carry no payload.
        return Ok(());
    };
    if HYDRATION_STARTED.swap(true, Ordering::SeqCst) {
        return Ok(());
    }

    let expected = main.get_attribute(SIGNATURE_ATTR);
    let data = hydration::parse_payload(&payload).map_err(js_error)?;
    let actual = hydration::signature(&data).map_err(js_error)?;
    let expected_main = hydration::main_node(&data.route.key()).dom_attr();
    let id_matches = main
        .get_attribute("data-flora-id")
        .is_some_and(|observed| observed == expected_main);
    // The id and the signature are two independent witnesses: a DOM swap that
    // keeps the payload still fails here because the root id no longer matches.
    let expected = expected.filter(|_| id_matches);
    let decision = hydration::decide(expected.as_deref(), Some(&actual), cfg!(debug_assertions));
    if decision == hydration::HydrationDecision::Fail {
        return Err(JsValue::from_str(
            "flora-entry: hydration contract mismatch; refusing to adopt the DOM",
        ));
    }

    let content = content::resolve(&data).map_err(js_error)?;
    let attributes = hydration::attributes(&data).map_err(js_error)?;
    if decision == hydration::HydrationDecision::FullRender {
        report_mismatch(&document, &data);
        clear_body(&document);
        leptos::mount::mount_to_body(move || {
            social_web_view::leptos_view::body(content, attributes)
        });
        mark(&document, "rendered");
    } else {
        leptos::mount::hydrate_body(move || {
            social_web_view::leptos_view::body(content, attributes)
        });
        mark(&document, "adopted");
    }
    Ok(())
}

fn js_error(error: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&format!("flora-entry: {error}"))
}

/// Removes the untrusted SSR body before the full-render fallback. DOM node
/// removal, not `innerHTML`; the hydrated body is rebuilt by the same view.
fn clear_body(document: &web_sys::Document) {
    if let Some(body) = document.body() {
        while let Some(child) = body.first_child() {
            let _ = body.remove_child(&child);
        }
    }
}

/// Hydration outcome for tests/telemetry: `adopted` keeps the SSR nodes,
/// `rendered` is the production mismatch fallback; the loader marks `error`
/// when the entry never reaches this point.
fn mark(document: &web_sys::Document, value: &str) {
    if let Some(root) = document.document_element() {
        let _ = root.set_attribute("data-flora-hydrated", value);
    }
}

/// Production telemetry marker for a contract mismatch. The observability
/// sink is wired in P6-1; the DOM attribute and console record are the
/// contract-testable part today.
fn report_mismatch(document: &web_sys::Document, data: &PageData) {
    web_sys::console::error_1(&JsValue::from_str(&format!(
        "flora-entry: hydration mismatch on {}",
        data.route.key()
    )));
    if let Some(root) = document.document_element() {
        let _ = root.set_attribute("data-flora-hydration", "mismatch");
    }
}
