#![forbid(unsafe_code)]
//! Shared wasm-entry helpers for the shell (`hydrate`) and chat (`chat`) route
//! groups. Only DOM-free platform setup lives here.

use std::sync::atomic::{AtomicBool, Ordering};

use wasm_bindgen::JsValue;

static PANIC_HOOK: AtomicBool = AtomicBool::new(false);

/// Routes a panic message to the console instead of trapping silently; both
/// route groups install it once per document.
pub fn install_panic_hook() {
    if PANIC_HOOK.swap(true, Ordering::SeqCst) {
        return;
    }
    std::panic::set_hook(Box::new(|info| {
        web_sys::console::error_1(&JsValue::from_str(&format!("flora-entry panic: {info}")));
    }));
}
