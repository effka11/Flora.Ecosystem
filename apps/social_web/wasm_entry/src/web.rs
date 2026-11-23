#![forbid(unsafe_code)]
//! Wasm exports: the only symbols the production route-group artifact exposes.
//!
//! Domain crates linked into this artifact are libraries; nothing from
//! `flora-client-web` is re-exported through the facade.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

use leptos::prelude::{AnyView, Render, UnmountHandle};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

use social_web_view::content::{self, PageData};
use social_web_view::hydration::{self, MAIN_ELEMENT_ID, PAYLOAD_ATTR, SIGNATURE_ATTR, THEME_ATTR};

static PANIC_HOOK: AtomicBool = AtomicBool::new(false);

type RootView = Vec<AnyView>;
type RootState = <RootView as Render>::State;

thread_local! {
    /// Root element adopted by the last `start`/`hydrate` call. A caller that
    /// replaces `<main>` calls `hydrate` again; the same node means the page
    /// was restored (bfcache) or already adopted, so hydration stays idempotent
    /// per root instead of once per document.
    static ROOT: RefCell<Option<web_sys::Element>> = const { RefCell::new(None) };
    /// Owner of the live root. Dropping it releases the reactive system and
    /// removes the nodes of the replaced root, which the caller has already
    /// detached — chrome and the new root are never touched.
    static MOUNT: RefCell<Option<UnmountHandle<RootState>>> = const { RefCell::new(None) };
}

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

/// Boots the entry: adopts the SSR `<main>` when the page carries a payload.
#[wasm_bindgen]
pub fn start() -> Result<(), JsValue> {
    hydrate_root()
}

/// Adopts the current `<main>` root; idempotent per root, so a swapped or
/// bfcache-restored root can be hydrated again without a second adoption.
#[wasm_bindgen]
pub fn hydrate() -> Result<(), JsValue> {
    hydrate_root()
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

fn hydrate_root() -> Result<(), JsValue> {
    install_panic_hook();
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("flora-entry: no window"))?;
    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("flora-entry: no document"))?;
    let Some(main) = document.get_element_by_id(MAIN_ELEMENT_ID) else {
        return Ok(());
    };
    let Some(payload) = main.get_attribute(PAYLOAD_ATTR) else {
        // Error pages from outside the route set carry no payload.
        return Ok(());
    };

    if is_current_root(&main) {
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
    let active = content.active;
    let theme = content.theme;
    let route_key = data.route.key();
    let root = main
        .clone()
        .dyn_into::<web_sys::HtmlElement>()
        .map_err(JsValue::from)?;

    // A caller replaces `<main>` before calling us, so the previous owner's
    // nodes are already detached; dropping it releases effects and listeners.
    let previous = MOUNT.with(|slot| slot.borrow_mut().take());
    drop(previous);

    // The root attributes describe the render; the theme is not covered by the
    // signature, so it is normalized on every hydration.
    let _ = main.set_attribute(THEME_ATTR, theme.as_str());

    if decision == hydration::HydrationDecision::FullRender {
        report_mismatch(&document, &data);
        // The root that failed the contract is not trusted: rewrite the
        // attributes from the payload the entry re-resolved.
        let attributes = hydration::attributes(&data).map_err(js_error)?;
        let _ = main.set_attribute(PAYLOAD_ATTR, &attributes.payload);
        let _ = main.set_attribute(SIGNATURE_ATTR, &attributes.signature);
        let _ = main.set_attribute("data-flora-id", &expected_main);
        clear_children(&main);
        let handle = leptos::mount::mount_to(root, move || {
            social_web_view::leptos_view::main_body(content)
        });
        MOUNT.with(|slot| *slot.borrow_mut() = Some(handle));
        mark(&document, "rendered", &route_key);
    } else {
        let handle = leptos::mount::hydrate_from(root, move || {
            social_web_view::leptos_view::main_body(content)
        });
        MOUNT.with(|slot| *slot.borrow_mut() = Some(handle));
        clear_mismatch(&document);
        mark(&document, "adopted", &route_key);
    }
    sync_nav(&document, active)?;
    ROOT.with(|slot| *slot.borrow_mut() = Some(main));
    Ok(())
}

/// Whether `main` is the root that already owns the live reactive tree.
fn is_current_root(main: &web_sys::Element) -> bool {
    let same = ROOT.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|root| root.is_same_node(Some(main.as_ref())))
    });
    same && MOUNT.with(|slot| slot.borrow().is_some())
}

fn js_error(error: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&format!("flora-entry: {error}"))
}

/// Removes the root's children before the full-render fallback. DOM node
/// removal, not `innerHTML`; the hydrated root is rebuilt by the same view.
fn clear_children(root: &web_sys::Element) {
    while let Some(child) = root.first_child() {
        let _ = root.remove_child(&child);
    }
}

/// Updates the primary-navigation `aria-current` on the non-hydrated header.
///
/// The header is static server markup and is not part of the swapped root, so
/// the entry repaints the one reactive-looking bit from the content model.
fn sync_nav(document: &web_sys::Document, active: content::Active) -> Result<(), JsValue> {
    let current = active.nav_href();
    for href in [content::FEED_HREF, content::RULES_HREF] {
        let id = hydration::link_node("nav", href).dom_attr();
        let selector = format!("header [data-flora-id=\"{id}\"]");
        let Some(link) = document.query_selector(&selector)? else {
            continue;
        };
        if current == Some(href) {
            link.set_attribute("aria-current", "page")?;
        } else {
            link.remove_attribute("aria-current")?;
        }
    }
    Ok(())
}

/// Hydration outcome for tests/telemetry: `adopted` keeps the SSR nodes,
/// `rendered` is the production mismatch fallback; the loader marks `error`
/// when the entry never reaches this point. `data-flora-route` names the root
/// that was adopted, so a browser test can wait for a swap without polling.
fn mark(document: &web_sys::Document, value: &str, route: &str) {
    if let Some(root) = document.document_element() {
        let _ = root.set_attribute("data-flora-hydrated", value);
        let _ = root.set_attribute("data-flora-route", route);
    }
}

fn clear_mismatch(document: &web_sys::Document) {
    if let Some(root) = document.document_element() {
        let _ = root.remove_attribute("data-flora-hydration");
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
