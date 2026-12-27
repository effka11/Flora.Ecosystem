//! Sealed durable storage of the native FCS-2 store (mobile host glue).
//!
//! The FFI runtime keeps the v2 store in process memory; on mobile a process restart would lose
//! the device material, ratchet sessions, replay rows and the pending rotation/bootstrap state.
//! This module persists the whole `NativeV2Stores` document as one sealed blob:
//!
//! 1. the native store serializes its state into the versioned JSON document
//!    (`NativeV2Stores::export_persisted_json`),
//! 2. the host supplies a keystore-backed `seal(owner, plaintext)` / `unseal(owner, sealed)`
//!    callback (Android: AES-256-GCM with a non-exportable `AndroidKeyStore` key; the key never
//!    leaves the platform keystore and plaintext never leaves native memory),
//! 3. the sealed bytes are written under the host-provided private directory (`noBackupFilesDir`
//!    on Android) with an atomic temp-file rename.
//!
//! The JS bridge never sees the store, its plaintext or the wrapping key. A missing blob is a
//! first start; an unreadable, tampered or foreign blob fails closed (never a silent reset).
//! Logout (`session.sign_out` with `wipeLocalMaterial`) deletes the blob.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use thiserror::Error;
use zeroize::Zeroizing;

use crate::abi::{FFI_INVALID_ARGUMENT, FFI_OK};

/// Maximum owner-norm byte length accepted as a file-key input.
const MAX_OWNER_BYTES: usize = 512;
/// Maximum state directory path length accepted from the host.
const MAX_DIR_BYTES: usize = 4096;
/// Subdirectory under the host-provided private directory.
const STATE_SUBDIR: &str = "flora_v2_state";
/// File suffix of one sealed owner state.
const STATE_SUFFIX: &str = ".sealed";
/// File suffix of an in-progress atomic write.
const TEMP_SUFFIX: &str = ".tmp";

/// Host sealing callback: `seal(owner, plaintext)` into a malloc'd sealed buffer.
///
/// Status `0` means `out`/`out_len` carry the sealed bytes; any other status is a failure and
/// the caller never frees output on failure. The host owns the buffer until `free_bytes`.
pub type SealFn = unsafe extern "C" fn(
    owner: *const u8,
    owner_len: usize,
    plain: *const u8,
    plain_len: usize,
    out: *mut *mut u8,
    out_len: *mut usize,
) -> i32;

/// Host unsealing callback: `unseal(owner, sealed)` into a malloc'd plaintext buffer.
///
/// Status `0` means `out`/`out_len` carry the plaintext, status `1` means the blob was refused
/// (wrong owner/key, tampered or malformed) and any other status is an internal host failure.
pub type UnsealFn = unsafe extern "C" fn(
    owner: *const u8,
    owner_len: usize,
    sealed: *const u8,
    sealed_len: usize,
    out: *mut *mut u8,
    out_len: *mut usize,
) -> i32;

/// Host buffer release callback (same allocator the host used for `seal`/`unseal` output).
pub type FreeFn = unsafe extern "C" fn(bytes: *mut u8, len: usize);

/// C ABI layout of the host sealing callbacks (mirrored by `flora_client_ffi_jni.c`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FloraFfiStateHost {
    /// Seal plaintext for one normalized owner.
    pub seal: Option<SealFn>,
    /// Unseal a blob for one normalized owner.
    pub unseal: Option<UnsealFn>,
    /// Release a buffer returned by `seal`/`unseal`.
    pub free_bytes: Option<FreeFn>,
}

#[derive(Debug, Error)]
pub(crate) enum StateStoreError {
    /// The host storage bridge is not configured.
    #[error("sealed v2 state storage is not configured")]
    Unconfigured,
    /// The owner or directory argument is invalid.
    #[error("sealed v2 state storage argument is invalid")]
    InvalidArgument,
    /// Reading or writing the state file failed.
    #[error("sealed v2 state file I/O failed")]
    Io,
    /// The host seal callback refused or failed.
    #[error("sealed v2 state seal failed")]
    SealFailed,
    /// The host unseal callback failed internally.
    #[error("sealed v2 state unseal failed")]
    UnsealFailed,
    /// The blob is malformed, tampered or belongs to another owner/key.
    #[error("sealed v2 state is corrupt")]
    Corrupt,
}

impl From<StateStoreError> for String {
    fn from(error: StateStoreError) -> Self {
        error.to_string()
    }
}

/// Snapshot of the process-wide host configuration.
#[derive(Clone)]
struct StoreConfig {
    host: FloraFfiStateHost,
    dir: PathBuf,
}

struct GlobalConfig {
    host: Option<FloraFfiStateHost>,
    dir: Option<PathBuf>,
}

fn config_slot() -> &'static Mutex<GlobalConfig> {
    static CONFIG: OnceLock<Mutex<GlobalConfig>> = OnceLock::new();
    CONFIG.get_or_init(|| {
        Mutex::new(GlobalConfig {
            host: None,
            dir: None,
        })
    })
}

fn lock_config() -> std::sync::MutexGuard<'static, GlobalConfig> {
    config_slot()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn snapshot() -> Option<StoreConfig> {
    let cfg = lock_config();
    match (&cfg.host, &cfg.dir) {
        (Some(host), Some(dir)) => Some(StoreConfig {
            host: *host,
            dir: dir.clone(),
        }),
        _ => None,
    }
}

/// Whether the host sealing callbacks and storage directory are both configured.
pub(crate) fn is_enabled() -> bool {
    snapshot().is_some()
}

/// Register the host sealing callbacks (`flora-client-ffi` exported host bridge).
///
/// # Safety
///
/// `host` must point to a valid `FloraFfiStateHost` whose function pointers stay callable for
/// the lifetime of the process.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flora_ffi_set_state_host(host: *const FloraFfiStateHost) -> i32 {
    if host.is_null() {
        return FFI_INVALID_ARGUMENT;
    }
    let host = unsafe { *host };
    if host.seal.is_none() || host.unseal.is_none() || host.free_bytes.is_none() {
        return FFI_INVALID_ARGUMENT;
    }
    lock_config().host = Some(host);
    FFI_OK
}

/// Set the host-provided private directory for sealed state files.
///
/// # Safety
///
/// `path` must point to `len` readable UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flora_ffi_set_state_dir(path: *const u8, len: usize) -> i32 {
    if path.is_null() || len == 0 || len > MAX_DIR_BYTES {
        return FFI_INVALID_ARGUMENT;
    }
    let bytes = unsafe { std::slice::from_raw_parts(path, len) };
    if bytes.contains(&0) {
        return FFI_INVALID_ARGUMENT;
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return FFI_INVALID_ARGUMENT;
    };
    if text.trim().is_empty() {
        return FFI_INVALID_ARGUMENT;
    }
    lock_config().dir = Some(PathBuf::from(text));
    FFI_OK
}

/// Guard around a host-allocated output buffer.
struct HostBuffer {
    ptr: *mut u8,
    len: usize,
    free: FreeFn,
}

impl HostBuffer {
    fn from_parts(ptr: *mut u8, len: usize, free: FreeFn) -> Option<Self> {
        if ptr.is_null() {
            None
        } else {
            Some(Self { ptr, len, free })
        }
    }

    fn as_slice(&self) -> &[u8] {
        if self.len == 0 {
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

fn seal_with(
    host: &FloraFfiStateHost,
    owner: &str,
    plaintext: &[u8],
) -> Result<Vec<u8>, StateStoreError> {
    let seal = host.seal.ok_or(StateStoreError::Unconfigured)?;
    let free = host.free_bytes.ok_or(StateStoreError::Unconfigured)?;
    let mut out: *mut u8 = std::ptr::null_mut();
    let mut out_len: usize = 0;
    let status = unsafe {
        seal(
            owner.as_ptr(),
            owner.len(),
            plaintext.as_ptr(),
            plaintext.len(),
            &mut out,
            &mut out_len,
        )
    };
    if status != 0 {
        // The host keeps ownership on failure; the caller never frees the output then.
        return Err(StateStoreError::SealFailed);
    }
    let buffer = HostBuffer::from_parts(out, out_len, free).ok_or(StateStoreError::SealFailed)?;
    if buffer.len == 0 {
        return Err(StateStoreError::SealFailed);
    }
    Ok(buffer.as_slice().to_vec())
}

fn unseal_with(
    host: &FloraFfiStateHost,
    owner: &str,
    sealed: &[u8],
) -> Result<Zeroizing<Vec<u8>>, StateStoreError> {
    let unseal = host.unseal.ok_or(StateStoreError::Unconfigured)?;
    let free = host.free_bytes.ok_or(StateStoreError::Unconfigured)?;
    let mut out: *mut u8 = std::ptr::null_mut();
    let mut out_len: usize = 0;
    let status = unsafe {
        unseal(
            owner.as_ptr(),
            owner.len(),
            sealed.as_ptr(),
            sealed.len(),
            &mut out,
            &mut out_len,
        )
    };
    match status {
        0 => {
            let buffer =
                HostBuffer::from_parts(out, out_len, free).ok_or(StateStoreError::Corrupt)?;
            if buffer.len == 0 {
                return Err(StateStoreError::Corrupt);
            }
            Ok(Zeroizing::new(buffer.as_slice().to_vec()))
        }
        1 => Err(StateStoreError::Corrupt),
        _ => Err(StateStoreError::UnsealFailed),
    }
}

fn state_dir(dir: &Path) -> PathBuf {
    dir.join(STATE_SUBDIR)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[usize::from(byte >> 4)] as char);
        out.push(HEX[usize::from(byte & 0x0f)] as char);
    }
    out
}

fn state_file(dir: &Path, owner: &str) -> Result<PathBuf, StateStoreError> {
    if owner.is_empty() || owner.len() > MAX_OWNER_BYTES {
        return Err(StateStoreError::InvalidArgument);
    }
    Ok(state_dir(dir).join(format!("{}{}", hex_encode(owner.as_bytes()), STATE_SUFFIX)))
}

fn save_with(config: &StoreConfig, owner: &str, plaintext: &[u8]) -> Result<(), StateStoreError> {
    let target = state_file(&config.dir, owner)?;
    let sealed = seal_with(&config.host, owner, plaintext)?;
    let parent = target.parent().ok_or(StateStoreError::InvalidArgument)?;
    std::fs::create_dir_all(parent).map_err(|_| StateStoreError::Io)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
    }
    let temp = target.with_extension(format!("sealed{TEMP_SUFFIX}"));
    std::fs::write(&temp, &sealed).map_err(|_| StateStoreError::Io)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(windows)]
    {
        // `rename` does not replace an existing file on Windows; tests run there.
        let _ = std::fs::remove_file(&target);
    }
    std::fs::rename(&temp, &target).map_err(|_| {
        let _ = std::fs::remove_file(&temp);
        StateStoreError::Io
    })?;
    Ok(())
}

fn load_with(
    config: &StoreConfig,
    owner: &str,
) -> Result<Option<Zeroizing<Vec<u8>>>, StateStoreError> {
    let target = state_file(&config.dir, owner)?;
    let sealed = match std::fs::read(&target) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(StateStoreError::Io),
    };
    if sealed.is_empty() {
        return Err(StateStoreError::Corrupt);
    }
    unseal_with(&config.host, owner, &sealed).map(Some)
}

fn delete_owner_with(config: &StoreConfig, owner: &str) -> Result<(), StateStoreError> {
    let target = state_file(&config.dir, owner)?;
    match std::fs::remove_file(&target) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(StateStoreError::Io),
    }
}

fn delete_all_with(config: &StoreConfig) -> Result<(), StateStoreError> {
    match std::fs::remove_dir_all(state_dir(&config.dir)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(StateStoreError::Io),
    }
}

/// Seal and store the persisted document of `owner_norm`.
pub(crate) fn save(owner_norm: &str, plaintext: &[u8]) -> Result<(), StateStoreError> {
    let Some(config) = snapshot() else {
        return Ok(());
    };
    save_with(&config, owner_norm, plaintext)
}

/// Load and open the persisted document of `owner_norm`; `None` on first start.
pub(crate) fn load(owner_norm: &str) -> Result<Option<Zeroizing<Vec<u8>>>, StateStoreError> {
    let Some(config) = snapshot() else {
        return Ok(None);
    };
    load_with(&config, owner_norm)
}

/// Remove the sealed blob of one owner (logout wipe).
pub(crate) fn delete_owner(owner_norm: &str) {
    if let Some(config) = snapshot() {
        let _ = delete_owner_with(&config, owner_norm);
    }
}

/// Remove every sealed blob (logout wipe without an owner).
pub(crate) fn delete_all() {
    if let Some(config) = snapshot() {
        let _ = delete_all_with(&config);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    unsafe extern "C" fn test_seal(
        owner: *const u8,
        owner_len: usize,
        plain: *const u8,
        plain_len: usize,
        out: *mut *mut u8,
        out_len: *mut usize,
    ) -> i32 {
        if owner.is_null()
            || out.is_null()
            || out_len.is_null()
            || owner_len == 0
            || owner_len > 255
        {
            return -1;
        }
        let owner_bytes = unsafe { std::slice::from_raw_parts(owner, owner_len) };
        let plain_bytes = if plain.is_null() || plain_len == 0 {
            &[][..]
        } else {
            unsafe { std::slice::from_raw_parts(plain, plain_len) }
        };
        let mut sealed = Vec::with_capacity(owner_bytes.len() + 2 + plain_bytes.len());
        sealed.push(owner_bytes.len() as u8);
        sealed.extend_from_slice(owner_bytes);
        sealed.extend(plain_bytes.iter().map(|byte| byte ^ 0x5a));
        let checksum = sealed.iter().fold(0u8, |acc, byte| acc.wrapping_add(*byte));
        sealed.push(checksum);
        let boxed = sealed.into_boxed_slice();
        let len = boxed.len();
        let ptr = Box::into_raw(boxed).cast::<u8>();
        unsafe {
            *out = ptr;
            *out_len = len;
        }
        0
    }

    unsafe extern "C" fn test_unseal(
        owner: *const u8,
        owner_len: usize,
        sealed: *const u8,
        sealed_len: usize,
        out: *mut *mut u8,
        out_len: *mut usize,
    ) -> i32 {
        if owner.is_null()
            || sealed.is_null()
            || out.is_null()
            || out_len.is_null()
            || sealed_len < 2
        {
            return 1;
        }
        let owner_bytes = unsafe { std::slice::from_raw_parts(owner, owner_len) };
        let sealed_bytes = unsafe { std::slice::from_raw_parts(sealed, sealed_len) };
        let embedded_len = usize::from(sealed_bytes[0]);
        // Layout: [owner_len][owner][plain ^ 0x5a][checksum]. The checksum rejects any tamper.
        if embedded_len + 2 >= sealed_bytes.len()
            || &sealed_bytes[1..1 + embedded_len] != owner_bytes
        {
            return 1;
        }
        let body = &sealed_bytes[1 + embedded_len..sealed_bytes.len() - 1];
        let expected = sealed_bytes[..sealed_bytes.len() - 1]
            .iter()
            .fold(0u8, |acc, byte| acc.wrapping_add(*byte));
        if expected != sealed_bytes[sealed_bytes.len() - 1] {
            return 1;
        }
        let plain: Vec<u8> = body.iter().map(|byte| byte ^ 0x5a).collect();
        let boxed = plain.into_boxed_slice();
        let len = boxed.len();
        let ptr = Box::into_raw(boxed).cast::<u8>();
        unsafe {
            *out = ptr;
            *out_len = len;
        }
        0
    }

    unsafe extern "C" fn test_free(bytes: *mut u8, len: usize) {
        if !bytes.is_null() && len > 0 {
            let slice = std::ptr::slice_from_raw_parts_mut(bytes, len);
            drop(unsafe { Box::from_raw(slice) });
        }
    }

    fn host() -> FloraFfiStateHost {
        FloraFfiStateHost {
            seal: Some(test_seal),
            unseal: Some(test_unseal),
            free_bytes: Some(test_free),
        }
    }

    fn temp_config() -> StoreConfig {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("flora-v2-state-test-{}-{}", std::process::id(), id));
        let _ = std::fs::remove_dir_all(&dir);
        StoreConfig { host: host(), dir }
    }

    const OWNER: &str = "11111111-1111-4111-8111-111111111111";
    const OTHER: &str = "22222222-2222-4222-8222-222222222222";

    #[test]
    fn the_state_host_layout_matches_the_c_struct() {
        assert_eq!(
            std::mem::size_of::<FloraFfiStateHost>(),
            3 * std::mem::size_of::<*const ()>()
        );
        assert_eq!(
            std::mem::size_of::<Option<SealFn>>(),
            std::mem::size_of::<*const ()>()
        );
        assert_eq!(
            std::mem::size_of::<Option<UnsealFn>>(),
            std::mem::size_of::<*const ()>()
        );
        assert_eq!(
            std::mem::size_of::<Option<FreeFn>>(),
            std::mem::size_of::<*const ()>()
        );
    }

    #[test]
    fn save_and_load_roundtrip_and_delete() {
        let config = temp_config();
        assert!(load_with(&config, OWNER).expect("load empty").is_none());
        save_with(&config, OWNER, br#"{"version":1}"#).expect("save");
        let loaded = load_with(&config, OWNER).expect("load").expect("present");
        assert_eq!(loaded.as_slice(), br#"{"version":1}"#);
        // The file never contains the plaintext document.
        let raw = std::fs::read(state_file(&config.dir, OWNER).expect("path")).expect("file");
        assert!(!raw.windows(7).any(|window| window == b"version"));
        delete_owner_with(&config, OWNER).expect("delete");
        assert!(
            load_with(&config, OWNER)
                .expect("load after delete")
                .is_none()
        );
        let _ = std::fs::remove_dir_all(&config.dir);
    }

    #[test]
    fn corrupt_tampered_or_foreign_blob_fails_closed() {
        let config = temp_config();
        save_with(&config, OWNER, br#"{"a":1}"#).expect("save");
        let path = state_file(&config.dir, OWNER).expect("path");
        let mut raw = std::fs::read(&path).expect("read");
        let last = raw.len() - 1;
        raw[last] ^= 0xff;
        std::fs::write(&path, raw).expect("tamper");
        assert!(matches!(
            load_with(&config, OWNER),
            Err(StateStoreError::Corrupt)
        ));
        // A valid blob swapped to another owner is refused by the owner-bound AAD check.
        save_with(&config, OWNER, br#"{"a":1}"#).expect("save again");
        let blob = std::fs::read(&path).expect("read");
        let other_path = state_file(&config.dir, OTHER).expect("other path");
        std::fs::create_dir_all(other_path.parent().expect("parent")).expect("dir");
        std::fs::write(&other_path, blob).expect("copy");
        assert!(matches!(
            load_with(&config, OTHER),
            Err(StateStoreError::Corrupt)
        ));
        delete_all_with(&config).expect("delete all");
        let _ = std::fs::remove_dir_all(&config.dir);
    }

    #[test]
    fn unconfigured_host_is_a_noop_and_bad_args_are_refused() {
        assert!(
            load_with(
                &StoreConfig {
                    host: host(),
                    dir: std::env::temp_dir(),
                },
                ""
            )
            .is_err()
        );
        let bad_owner = "x".repeat(MAX_OWNER_BYTES + 1);
        assert!(matches!(
            save_with(
                &StoreConfig {
                    host: host(),
                    dir: std::env::temp_dir(),
                },
                &bad_owner,
                b"{}"
            ),
            Err(StateStoreError::InvalidArgument)
        ));
        let mut empty = FloraFfiStateHost {
            seal: None,
            unseal: None,
            free_bytes: None,
        };
        assert_eq!(
            unsafe { flora_ffi_set_state_host(&empty) },
            FFI_INVALID_ARGUMENT
        );
        empty.seal = Some(test_seal);
        assert_eq!(
            unsafe { flora_ffi_set_state_host(&empty) },
            FFI_INVALID_ARGUMENT
        );
    }

    static mut FAILED_OUTPUT: [u8; 4] = [0; 4];
    static FREE_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn failing_seal(
        _owner: *const u8,
        _owner_len: usize,
        _plain: *const u8,
        _plain_len: usize,
        out: *mut *mut u8,
        out_len: *mut usize,
    ) -> i32 {
        unsafe {
            *out = std::ptr::addr_of_mut!(FAILED_OUTPUT).cast::<u8>();
            *out_len = 4;
        }
        1
    }

    unsafe extern "C" fn failing_unseal(
        _owner: *const u8,
        _owner_len: usize,
        _sealed: *const u8,
        _sealed_len: usize,
        out: *mut *mut u8,
        out_len: *mut usize,
    ) -> i32 {
        unsafe {
            *out = std::ptr::addr_of_mut!(FAILED_OUTPUT).cast::<u8>();
            *out_len = 4;
        }
        1
    }

    unsafe extern "C" fn counting_free(_bytes: *mut u8, _len: usize) {
        FREE_CALLS.fetch_add(1, Ordering::SeqCst);
    }

    #[test]
    fn a_failed_host_callback_output_is_never_freed() {
        FREE_CALLS.store(0, Ordering::SeqCst);
        let failing_seal_host = FloraFfiStateHost {
            seal: Some(failing_seal),
            unseal: Some(test_unseal),
            free_bytes: Some(counting_free),
        };
        assert!(matches!(
            seal_with(&failing_seal_host, OWNER, b"secret"),
            Err(StateStoreError::SealFailed)
        ));
        let failing_unseal_host = FloraFfiStateHost {
            seal: Some(test_seal),
            unseal: Some(failing_unseal),
            free_bytes: Some(counting_free),
        };
        assert!(matches!(
            unseal_with(&failing_unseal_host, OWNER, b"sealed"),
            Err(StateStoreError::Corrupt)
        ));
        assert_eq!(
            FREE_CALLS.load(Ordering::SeqCst),
            0,
            "a failed host callback output stays owned by the host"
        );
    }
}
