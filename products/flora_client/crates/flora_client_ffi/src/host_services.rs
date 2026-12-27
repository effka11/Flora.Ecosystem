//! Host-call boundary of `flora-client-ffi`: HTTP executor, streaming transfer, DPoP signer and
//! the OS secure TokenStore (`ffi_abi.md` §2.5).
//!
//! The core never touches the network or the platform keystore: the host glue installs C
//! callbacks with [`flora_ffi_set_host_services`] and the runtime calls them through the
//! [`HostServices`] port. Every request/response is UTF-8 JSON with camelCase fields; secrets
//! cross only this trusted boundary (never the bridge: no event or command payload carries a
//! token, password or proof key).
//!
//! - **HTTP executor.** `http_execute` performs one relative-path call; the host owns the
//!   origin, the timeout and the transport. `http_transfer` streams a host-owned sandbox file by
//!   opaque handle: file bytes never enter Rust or the bridge.
//! - **DPoP signer.** `dpop_sign` returns one compact JWT proof for the exact method/path/access
//!   token; without a callback the core sends no proof (test/web hosts) and the server enforces
//!   its own gate.
//! - **TokenStore.** `token_load`/`token_store`/`token_clear` keep the access/refresh pair as
//!   `{"access","refresh","expiresAtMs"}`. With host services installed the host store is the only
//!   store (fail-closed: a store failure is a transient error); without them a process-local
//!   memory store backs tests.
//!
//! Callback status codes: `0` — success (outputs written when present); `1` — network failure or
//! token pair absent (for `token_load`); `2` — host timeout; `3` — protocol refusal; any other
//! status is an internal host failure. Output buffers are allocated by the host and released
//! through `free_bytes`.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{
    Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard,
};

use flora_client_native::SessionTokens;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::abi::{FFI_HOST_ERROR, FFI_INVALID_ARGUMENT, FFI_OK, FFI_PANIC};

/// Failure of one host-boundary call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HostError {
    /// No host services are installed or a required callback is missing.
    Unavailable,
    /// The host could not reach the server.
    Network,
    /// The host call ran past its deadline.
    Timeout,
    /// The host answered outside the JSON contract.
    Protocol,
    /// The host token store refused a load/store/clear or held an undecodable pair.
    Storage,
}

/// Request of `http_execute`: one relative-path HTTP call (`ffi_abi.md` §2.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct HostHttpRequest {
    pub method: String,
    pub path_and_query: String,
    pub headers: BTreeMap<String, String>,
    pub body: Option<String>,
}

/// Response of `http_execute`/`http_transfer` as the host reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HostHttpResponse {
    pub status: u16,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: Option<String>,
}

/// Direction of one streaming transfer (`ffi_abi.md` §2.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum HostTransferDirection {
    Upload,
    Download,
}

/// Non-secret metadata of one streamed upload/download.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct HostTransferMetadata {
    pub content_type: Option<String>,
    pub content_length: Option<u64>,
    pub file_name: Option<String>,
}

/// Request of `http_transfer`: the host streams a sandbox file by opaque handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct HostTransferRequest {
    pub direction: HostTransferDirection,
    pub method: String,
    pub path_and_query: String,
    pub headers: BTreeMap<String, String>,
    pub file_handle: String,
    pub metadata: HostTransferMetadata,
}

/// Request of `dpop_sign`: the proof covers the exact method/path and, when present, `ath`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct HostDpopRequest {
    pub method: String,
    pub path_and_query: String,
    pub access_token: Option<String>,
}

/// The host-call port implemented by the C callback adapter and by test fakes.
pub(crate) trait HostServices: Send + Sync {
    /// Perform one relative-path HTTP call.
    fn http_execute(&self, request: &HostHttpRequest) -> Result<HostHttpResponse, HostError>;
    /// Perform one streamed upload or download through a host-owned sandbox handle.
    fn http_transfer(&self, request: &HostTransferRequest) -> Result<HostHttpResponse, HostError>;
    /// Sign one DPoP proof; `None` means the host has no signer (omit the header).
    fn dpop_sign(&self, request: &HostDpopRequest) -> Result<Option<String>, HostError>;
    /// Load the stored pair; `None` when no pair is stored.
    fn token_load(&self) -> Result<Option<SessionTokens>, HostError>;
    /// Replace the stored pair.
    fn token_store(&self, tokens: &SessionTokens) -> Result<(), HostError>;
    /// Remove the stored pair.
    fn token_clear(&self) -> Result<(), HostError>;
}

/// Host HTTP executor callback (`http_execute`).
pub type HttpExecuteCallback = unsafe extern "C" fn(
    request_json: *const u8,
    request_len: usize,
    response_json: *mut *mut u8,
    response_len: *mut usize,
) -> i32;

/// Host streaming transfer callback (`http_transfer`).
pub type HttpTransferCallback = unsafe extern "C" fn(
    request_json: *const u8,
    request_len: usize,
    response_json: *mut *mut u8,
    response_len: *mut usize,
) -> i32;

/// Host DPoP signer callback (`dpop_sign`): writes the compact JWT proof bytes.
pub type DpopSignCallback = unsafe extern "C" fn(
    request_json: *const u8,
    request_len: usize,
    proof: *mut *mut u8,
    proof_len: *mut usize,
) -> i32;

/// Host token load callback (`token_load`): `0` ok, `1` absent, anything else an error.
pub type TokenLoadCallback = unsafe extern "C" fn(bytes: *mut *mut u8, len: *mut usize) -> i32;

/// Host token store callback (`token_store`).
pub type TokenStoreCallback = unsafe extern "C" fn(bytes: *const u8, len: usize) -> i32;

/// Host token clear callback (`token_clear`).
pub type TokenClearCallback = unsafe extern "C" fn() -> i32;

/// Host buffer release callback (the same allocator used for callback outputs).
pub type FreeBytesCallback = unsafe extern "C" fn(bytes: *mut u8, len: usize);

/// C layout of the host-call boundary, mirrored by `flora_ffi_host_services` in the header.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FloraFfiHostServices {
    pub http_execute: Option<HttpExecuteCallback>,
    pub http_transfer: Option<HttpTransferCallback>,
    pub dpop_sign: Option<DpopSignCallback>,
    pub token_load: Option<TokenLoadCallback>,
    pub token_store: Option<TokenStoreCallback>,
    pub token_clear: Option<TokenClearCallback>,
    pub free_bytes: Option<FreeBytesCallback>,
}

/// Guard around a host-allocated output buffer.
struct HostBuffer {
    ptr: *mut u8,
    len: usize,
    free: FreeBytesCallback,
}

impl HostBuffer {
    fn as_slice(&self) -> &[u8] {
        if self.len == 0 || self.ptr.is_null() {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
        }
    }
}

impl Drop for HostBuffer {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.free)(self.ptr, self.len) };
        }
    }
}

fn invoke_with_output<F>(free: FreeBytesCallback, invoke: F) -> Result<Vec<u8>, i32>
where
    F: FnOnce(*mut *mut u8, *mut usize) -> i32,
{
    let mut ptr: *mut u8 = std::ptr::null_mut();
    let mut len: usize = 0;
    let status = invoke(&mut ptr, &mut len);
    if status != 0 {
        // The host keeps ownership on failure; the caller never frees the output then.
        return Err(status);
    }
    let buffer = HostBuffer { ptr, len, free };
    Ok(buffer.as_slice().to_vec())
}

fn callback_error(status: i32) -> HostError {
    match status {
        1 => HostError::Network,
        2 => HostError::Timeout,
        3 => HostError::Protocol,
        _ => HostError::Unavailable,
    }
}

fn parse_http_response(bytes: &[u8]) -> Result<HostHttpResponse, HostError> {
    let response: HostHttpResponse =
        serde_json::from_slice(bytes).map_err(|_| HostError::Protocol)?;
    if !(100..=599).contains(&response.status) {
        return Err(HostError::Protocol);
    }
    Ok(response)
}

/// Serialized token pair shared with the host store (`{"access","refresh","expiresAtMs"}`).
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HostTokenPair {
    access: String,
    refresh: String,
    expires_at_ms: u64,
}

struct CallbackHostServices {
    raw: FloraFfiHostServices,
    free: FreeBytesCallback,
}

impl CallbackHostServices {
    fn new(raw: FloraFfiHostServices, free: FreeBytesCallback) -> Self {
        Self { raw, free }
    }
}

impl HostServices for CallbackHostServices {
    fn http_execute(&self, request: &HostHttpRequest) -> Result<HostHttpResponse, HostError> {
        let callback = self.raw.http_execute.ok_or(HostError::Unavailable)?;
        let body = Zeroizing::new(serde_json::to_vec(request).map_err(|_| HostError::Protocol)?);
        let bytes = invoke_with_output(self.free, |out, out_len| unsafe {
            callback(body.as_ptr(), body.len(), out, out_len)
        })
        .map_err(callback_error)?;
        parse_http_response(&bytes)
    }

    fn http_transfer(&self, request: &HostTransferRequest) -> Result<HostHttpResponse, HostError> {
        let callback = self.raw.http_transfer.ok_or(HostError::Unavailable)?;
        let body = Zeroizing::new(serde_json::to_vec(request).map_err(|_| HostError::Protocol)?);
        let bytes = invoke_with_output(self.free, |out, out_len| unsafe {
            callback(body.as_ptr(), body.len(), out, out_len)
        })
        .map_err(callback_error)?;
        parse_http_response(&bytes)
    }

    fn dpop_sign(&self, request: &HostDpopRequest) -> Result<Option<String>, HostError> {
        let Some(callback) = self.raw.dpop_sign else {
            return Ok(None);
        };
        let body = Zeroizing::new(serde_json::to_vec(request).map_err(|_| HostError::Protocol)?);
        let proof = invoke_with_output(self.free, |out, out_len| unsafe {
            callback(body.as_ptr(), body.len(), out, out_len)
        })
        .map_err(callback_error)?;
        let proof = String::from_utf8(proof).map_err(|_| HostError::Protocol)?;
        let proof = proof.trim();
        if proof.is_empty() {
            Ok(None)
        } else {
            Ok(Some(proof.to_owned()))
        }
    }

    fn token_load(&self) -> Result<Option<SessionTokens>, HostError> {
        let callback = self.raw.token_load.ok_or(HostError::Unavailable)?;
        let status =
            invoke_with_output(self.free, |out, out_len| unsafe { callback(out, out_len) });
        let bytes = match status {
            Ok(bytes) => Zeroizing::new(bytes),
            Err(1) => return Ok(None),
            Err(_) => return Err(HostError::Storage),
        };
        let pair: HostTokenPair = serde_json::from_slice(&bytes).map_err(|_| HostError::Storage)?;
        Ok(Some(SessionTokens::new(
            pair.access,
            pair.refresh,
            pair.expires_at_ms,
        )))
    }

    fn token_store(&self, tokens: &SessionTokens) -> Result<(), HostError> {
        let callback = self.raw.token_store.ok_or(HostError::Unavailable)?;
        let mut pair = HostTokenPair {
            access: tokens.access().to_owned(),
            refresh: tokens.refresh().to_owned(),
            expires_at_ms: tokens.expires_at_ms(),
        };
        let serialized = serde_json::to_vec(&pair).map_err(|_| HostError::Protocol);
        pair.access.zeroize();
        pair.refresh.zeroize();
        let body = Zeroizing::new(serialized?);
        let status = unsafe { callback(body.as_ptr(), body.len()) };
        if status == 0 {
            Ok(())
        } else {
            Err(HostError::Storage)
        }
    }

    fn token_clear(&self) -> Result<(), HostError> {
        let callback = self.raw.token_clear.ok_or(HostError::Unavailable)?;
        let status = unsafe { callback() };
        if status == 0 {
            Ok(())
        } else {
            Err(HostError::Storage)
        }
    }
}

static SERVICES: OnceLock<RwLock<Option<Arc<dyn HostServices>>>> = OnceLock::new();

fn services_slot() -> &'static RwLock<Option<Arc<dyn HostServices>>> {
    SERVICES.get_or_init(|| RwLock::new(None))
}

fn read_services() -> RwLockReadGuard<'static, Option<Arc<dyn HostServices>>> {
    services_slot()
        .read()
        .unwrap_or_else(PoisonError::into_inner)
}

fn write_services() -> RwLockWriteGuard<'static, Option<Arc<dyn HostServices>>> {
    services_slot()
        .write()
        .unwrap_or_else(PoisonError::into_inner)
}

/// The currently installed host services, if any.
#[must_use]
pub(crate) fn current() -> Option<Arc<dyn HostServices>> {
    read_services().clone()
}

fn install(services: Arc<dyn HostServices>) {
    *write_services() = Some(services);
}

/// Process-local fallback token store used only while no host services are installed.
static FALLBACK_TOKENS: OnceLock<Mutex<Option<SessionTokens>>> = OnceLock::new();

fn fallback_slot() -> &'static Mutex<Option<SessionTokens>> {
    FALLBACK_TOKENS.get_or_init(|| Mutex::new(None))
}

fn lock_fallback() -> MutexGuard<'static, Option<SessionTokens>> {
    fallback_slot()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn clone_tokens(tokens: &SessionTokens) -> SessionTokens {
    SessionTokens::new(
        tokens.access().to_owned(),
        tokens.refresh().to_owned(),
        tokens.expires_at_ms(),
    )
}

/// Install host services through the C ABI.
///
/// A null pointer is an argument error. An all-null struct clears the installed services (the
/// fallback in-memory token store applies again). Any callback that can return an allocated
/// buffer requires `free_bytes`; a partial struct is accepted and every missing callback fails
/// closed at the point of use.
///
/// # Safety
///
/// `services` must point to a readable `FloraFfiHostServices` whose callbacks stay callable for
/// the lifetime of the process.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flora_ffi_set_host_services(services: *const FloraFfiHostServices) -> i32 {
    if services.is_null() {
        return FFI_INVALID_ARGUMENT;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let raw = unsafe { *services };
        let allocates = raw.http_execute.is_some()
            || raw.http_transfer.is_some()
            || raw.dpop_sign.is_some()
            || raw.token_load.is_some();
        let any = allocates || raw.token_store.is_some() || raw.token_clear.is_some();
        if !any {
            *write_services() = None;
            return FFI_OK;
        }
        let Some(free) = raw.free_bytes else {
            return FFI_INVALID_ARGUMENT;
        };
        install(Arc::new(CallbackHostServices::new(raw, free)));
        FFI_OK
    }))
    .unwrap_or(FFI_PANIC)
}

/// Perform one relative-path HTTP call through the installed host executor.
pub(crate) fn http_execute(request: &HostHttpRequest) -> Result<HostHttpResponse, HostError> {
    let services = current().ok_or(HostError::Unavailable)?;
    let response = services.http_execute(request)?;
    if !(100..=599).contains(&response.status) {
        return Err(HostError::Protocol);
    }
    Ok(response)
}

/// Perform one streamed upload/download through the installed host executor.
pub(crate) fn http_transfer(request: &HostTransferRequest) -> Result<HostHttpResponse, HostError> {
    let services = current().ok_or(HostError::Unavailable)?;
    let response = services.http_transfer(request)?;
    if !(100..=599).contains(&response.status) {
        return Err(HostError::Protocol);
    }
    Ok(response)
}

/// Sign one DPoP proof; `None` when no signer is configured (the header is omitted).
pub(crate) fn dpop_sign(request: &HostDpopRequest) -> Result<Option<String>, HostError> {
    match current() {
        Some(services) => services.dpop_sign(request),
        None => Ok(None),
    }
}

/// Load the token pair from the host store, or from the fallback memory store when no host
/// services are installed.
pub(crate) fn tokens_load() -> Result<Option<SessionTokens>, HostError> {
    match current() {
        Some(services) => services.token_load(),
        None => Ok(lock_fallback().as_ref().map(clone_tokens)),
    }
}

/// Store the token pair in the host store (fail-closed), or in the fallback memory store when no
/// host services are installed.
pub(crate) fn tokens_store(tokens: &SessionTokens) -> Result<(), HostError> {
    match current() {
        Some(services) => services.token_store(tokens),
        None => {
            *lock_fallback() = Some(clone_tokens(tokens));
            Ok(())
        }
    }
}

/// Clear the token pair from the host store, or from the fallback memory store when no host
/// services are installed.
pub(crate) fn tokens_clear() -> Result<(), HostError> {
    match current() {
        Some(services) => services.token_clear(),
        None => {
            *lock_fallback() = None;
            Ok(())
        }
    }
}

/// Install a fake host for runtime tests.
#[cfg(test)]
pub(crate) fn install_for_tests(services: Arc<dyn HostServices>) {
    install(services);
}

/// Clear the host services and the fallback token store between tests.
#[cfg(test)]
pub(crate) fn reset_for_tests() {
    if let Some(slot) = SERVICES.get() {
        *slot.write().unwrap_or_else(PoisonError::into_inner) = None;
    }
    *lock_fallback() = None;
}

/// Init-time symbol name check: the C header and `lib.rs` publish `FFI_HOST_ERROR` for the host
/// boundary; keep the constant reachable from this module's diagnostics.
const _: i32 = FFI_HOST_ERROR;

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::c_void;
    use std::mem::{offset_of, size_of};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn the_host_services_layout_matches_the_c_struct() {
        let pointer = size_of::<*const ()>();
        assert_eq!(size_of::<FloraFfiHostServices>(), 7 * pointer);
        assert_eq!(offset_of!(FloraFfiHostServices, http_execute), 0);
        assert_eq!(offset_of!(FloraFfiHostServices, http_transfer), pointer);
        assert_eq!(offset_of!(FloraFfiHostServices, dpop_sign), 2 * pointer);
        assert_eq!(offset_of!(FloraFfiHostServices, token_load), 3 * pointer);
        assert_eq!(offset_of!(FloraFfiHostServices, token_store), 4 * pointer);
        assert_eq!(offset_of!(FloraFfiHostServices, token_clear), 5 * pointer);
        assert_eq!(offset_of!(FloraFfiHostServices, free_bytes), 6 * pointer);
        let header = include_str!("../include/flora_client_ffi.h");
        assert!(
            header.contains("typedef int32_t (*flora_ffi_http_execute_callback)"),
            "{header}"
        );
        assert!(
            header.contains("typedef int32_t (*flora_ffi_http_transfer_callback)"),
            "{header}"
        );
        assert!(
            header.contains("typedef int32_t (*flora_ffi_dpop_sign_callback)"),
            "{header}"
        );
        assert!(
            header.contains("typedef int32_t (*flora_ffi_token_load_callback)"),
            "{header}"
        );
        assert!(
            header.contains("typedef int32_t (*flora_ffi_token_store_callback)"),
            "{header}"
        );
        assert!(
            header.contains("typedef int32_t (*flora_ffi_token_clear_callback)"),
            "{header}"
        );
        assert!(
            header.contains("flora_ffi_http_execute_callback http_execute;"),
            "{header}"
        );
        assert!(
            header.contains("flora_ffi_http_transfer_callback http_transfer;"),
            "{header}"
        );
        assert!(
            header.contains("flora_ffi_dpop_sign_callback dpop_sign;"),
            "{header}"
        );
        assert!(
            header.contains("flora_ffi_token_load_callback token_load;"),
            "{header}"
        );
        assert!(
            header.contains("flora_ffi_token_store_callback token_store;"),
            "{header}"
        );
        assert!(
            header.contains("flora_ffi_token_clear_callback token_clear;"),
            "{header}"
        );
        assert!(
            header.contains("flora_ffi_free_bytes_callback free_bytes;"),
            "{header}"
        );
        assert!(header.contains("} flora_ffi_host_services;"), "{header}");
        assert!(
            header.contains("flora_ffi_set_host_services(const flora_ffi_host_services *services)"),
            "{header}"
        );
        let first = header.find("flora_ffi_host_services").expect("struct");
        let last = header.find("flora_ffi_set_host_services").expect("setter");
        assert!(first < last, "the struct precedes the setter: {header}");
    }

    static RECORDED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    static STORED_TOKENS: Mutex<Vec<u8>> = Mutex::new(Vec::new());

    fn record(text: &str) {
        RECORDED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(text.to_owned());
    }

    fn alloc_output(bytes: &[u8]) -> (*mut u8, usize) {
        let boxed = bytes.to_vec().into_boxed_slice();
        let len = boxed.len();
        (Box::into_raw(boxed).cast::<u8>(), len)
    }

    unsafe extern "C" fn test_free(bytes: *mut u8, len: usize) {
        if !bytes.is_null() && len > 0 {
            let slice = std::ptr::slice_from_raw_parts_mut(bytes, len);
            drop(unsafe { Box::from_raw(slice) });
        }
    }

    unsafe extern "C" fn test_http_execute(
        request_json: *const u8,
        request_len: usize,
        response_json: *mut *mut u8,
        response_len: *mut usize,
    ) -> i32 {
        let text = unsafe {
            std::str::from_utf8_unchecked(std::slice::from_raw_parts(request_json, request_len))
        };
        record(&format!("http:{text}"));
        let response = br#"{"status":200,"headers":{"Content-Type":"application/json"},"body":"{\"ok\":true}"}"#;
        let (ptr, len) = alloc_output(response);
        unsafe {
            *response_json = ptr;
            *response_len = len;
        }
        0
    }

    unsafe extern "C" fn test_http_transfer(
        request_json: *const u8,
        request_len: usize,
        response_json: *mut *mut u8,
        response_len: *mut usize,
    ) -> i32 {
        let text = unsafe {
            std::str::from_utf8_unchecked(std::slice::from_raw_parts(request_json, request_len))
        };
        record(&format!("transfer:{text}"));
        let response = br#"{"status":204,"headers":{},"body":null}"#;
        let (ptr, len) = alloc_output(response);
        unsafe {
            *response_json = ptr;
            *response_len = len;
        }
        0
    }

    unsafe extern "C" fn test_dpop_sign(
        request_json: *const u8,
        request_len: usize,
        proof: *mut *mut u8,
        proof_len: *mut usize,
    ) -> i32 {
        let text = unsafe {
            std::str::from_utf8_unchecked(std::slice::from_raw_parts(request_json, request_len))
        };
        record(&format!("dpop:{text}"));
        let (ptr, len) = alloc_output(b"header.payload.signature");
        unsafe {
            *proof = ptr;
            *proof_len = len;
        }
        0
    }

    unsafe extern "C" fn test_token_store(bytes: *const u8, len: usize) -> i32 {
        let slice = unsafe { std::slice::from_raw_parts(bytes, len) };
        record(&format!(
            "store:{}",
            std::str::from_utf8(slice).unwrap_or_default()
        ));
        *STORED_TOKENS.lock().unwrap_or_else(PoisonError::into_inner) = slice.to_vec();
        0
    }

    unsafe extern "C" fn test_token_load(out: *mut *mut u8, len: *mut usize) -> i32 {
        record("load");
        let stored = STORED_TOKENS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if stored.is_empty() {
            return 1;
        }
        let (ptr, out_len) = alloc_output(&stored);
        unsafe {
            *out = ptr;
            *len = out_len;
        }
        0
    }

    unsafe extern "C" fn test_token_clear() -> i32 {
        record("clear");
        STORED_TOKENS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        0
    }

    #[test]
    fn the_c_boundary_speaks_camel_case_json_for_every_host_call() {
        crate::tests::scoped(|| {
            RECORDED
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
            STORED_TOKENS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clear();
            let raw = FloraFfiHostServices {
                http_execute: Some(test_http_execute),
                http_transfer: Some(test_http_transfer),
                dpop_sign: Some(test_dpop_sign),
                token_load: Some(test_token_load),
                token_store: Some(test_token_store),
                token_clear: Some(test_token_clear),
                free_bytes: Some(test_free),
            };
            let services = CallbackHostServices::new(raw, test_free);
            let mut headers = BTreeMap::new();
            headers.insert("authorization".to_owned(), "Bearer a".to_owned());
            let response = services
                .http_execute(&HostHttpRequest {
                    method: "POST".to_owned(),
                    path_and_query: "/api/auth/login".to_owned(),
                    headers,
                    body: Some(r#"{"email":"u@e","password":"p"}"#.to_owned()),
                })
                .expect("http response");
            assert_eq!(response.status, 200);
            assert_eq!(response.body.as_deref(), Some(r#"{"ok":true}"#));

            let transfer = services
                .http_transfer(&HostTransferRequest {
                    direction: HostTransferDirection::Upload,
                    method: "POST".to_owned(),
                    path_and_query: "/api/media/upload".to_owned(),
                    headers: BTreeMap::new(),
                    file_handle: "handle-1".to_owned(),
                    metadata: HostTransferMetadata {
                        content_type: Some("image/png".to_owned()),
                        content_length: Some(12),
                        file_name: Some("a.png".to_owned()),
                    },
                })
                .expect("transfer response");
            assert_eq!(transfer.status, 204);
            assert!(transfer.body.is_none());

            let proof = services
                .dpop_sign(&HostDpopRequest {
                    method: "GET".to_owned(),
                    path_and_query: "/api/auth/me".to_owned(),
                    access_token: Some("access-1".to_owned()),
                })
                .expect("proof");
            assert_eq!(proof.as_deref(), Some("header.payload.signature"));

            let tokens = SessionTokens::new("access-1".to_owned(), "refresh-1".to_owned(), 1234);
            services.token_store(&tokens).expect("store");
            let loaded = services.token_load().expect("load").expect("present");
            assert_eq!(loaded.access(), "access-1");
            assert_eq!(loaded.refresh(), "refresh-1");
            assert_eq!(loaded.expires_at_ms(), 1234);
            services.token_clear().expect("clear");
            assert!(services.token_load().expect("load absent").is_none());

            let recorded = RECORDED
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            assert!(recorded[0].starts_with("http:{"), "{}", recorded[0]);
            let http_json: serde_json::Value =
                serde_json::from_str(&recorded[0]["http:".len()..]).expect("http request JSON");
            assert_eq!(http_json["method"], "POST");
            assert_eq!(http_json["pathAndQuery"], "/api/auth/login");
            assert_eq!(http_json["headers"]["authorization"], "Bearer a");
            assert_eq!(http_json["body"], r#"{"email":"u@e","password":"p"}"#);

            let transfer_json: serde_json::Value =
                serde_json::from_str(&recorded[1]["transfer:".len()..]).expect("transfer JSON");
            assert_eq!(transfer_json["direction"], "upload");
            assert_eq!(transfer_json["fileHandle"], "handle-1");
            assert_eq!(transfer_json["metadata"]["contentType"], "image/png");
            assert_eq!(transfer_json["metadata"]["contentLength"], 12);
            assert_eq!(transfer_json["metadata"]["fileName"], "a.png");

            let dpop_json: serde_json::Value =
                serde_json::from_str(&recorded[2]["dpop:".len()..]).expect("dpop JSON");
            assert_eq!(dpop_json["method"], "GET");
            assert_eq!(dpop_json["pathAndQuery"], "/api/auth/me");
            assert_eq!(dpop_json["accessToken"], "access-1");

            let stored_json: serde_json::Value =
                serde_json::from_str(&recorded[3]["store:".len()..]).expect("token JSON");
            assert_eq!(stored_json["access"], "access-1");
            assert_eq!(stored_json["refresh"], "refresh-1");
            assert_eq!(stored_json["expiresAtMs"], 1234);
            assert_eq!(recorded[4], "load");
            assert_eq!(recorded[5], "clear");
            assert_eq!(recorded[6], "load");
        });
    }

    #[test]
    fn a_null_host_pointer_and_unallocatable_output_are_refused() {
        crate::tests::scoped(|| {
            assert_eq!(
                unsafe { flora_ffi_set_host_services(std::ptr::null()) },
                FFI_INVALID_ARGUMENT
            );
            let missing_free = FloraFfiHostServices {
                http_execute: Some(test_http_execute),
                http_transfer: None,
                dpop_sign: None,
                token_load: None,
                token_store: None,
                token_clear: None,
                free_bytes: None,
            };
            assert_eq!(
                unsafe { flora_ffi_set_host_services(&missing_free) },
                FFI_INVALID_ARGUMENT
            );
            let empty = FloraFfiHostServices {
                http_execute: None,
                http_transfer: None,
                dpop_sign: None,
                token_load: None,
                token_store: None,
                token_clear: None,
                free_bytes: None,
            };
            assert_eq!(unsafe { flora_ffi_set_host_services(&empty) }, FFI_OK);
            let _unused: *mut c_void = std::ptr::null_mut();
        });
    }

    static mut FAILED_OUTPUT: [u8; 4] = [0; 4];
    static FAILED_FREE_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn counting_free(_bytes: *mut u8, _len: usize) {
        FAILED_FREE_CALLS.fetch_add(1, Ordering::SeqCst);
    }

    #[test]
    fn a_failed_callback_output_is_never_freed() {
        crate::tests::scoped(|| {
            FAILED_FREE_CALLS.store(0, Ordering::SeqCst);
            let status = invoke_with_output(counting_free, |out, out_len| {
                unsafe {
                    *out = std::ptr::addr_of_mut!(FAILED_OUTPUT).cast::<u8>();
                    *out_len = 4;
                }
                3
            });
            assert_eq!(status, Err(3));
            assert_eq!(
                FAILED_FREE_CALLS.load(Ordering::SeqCst),
                0,
                "a failed host callback output stays owned by the host"
            );
        });
    }
}
