#![forbid(unsafe_code)]
//! Sealed FSCP profile storage and orchestration adapters for the `fscp` profile (`P6-2g`).
//!
//! The chat route group runs on the messaging origin, which has no shell cookie and no
//! plaintext key store. This module provides the platform halves the FSCP bootstrap
//! orchestration pulls through its ports:
//!
//! | Port | Adapter | Platform source |
//! | --- | --- | --- |
//! | `flora_client_fscp::KeyStorage` | [`WebFscpKeyStorage`] | `ClientStateEnvelope` under `fscp.profile` + non-extractable AES-256-GCM DEK in IndexedDB |
//! | `flora_client_fscp::OwnerSerializer` | [`WebLocksExecutor`] | `navigator.locks.request`, per normalized owner |
//! | `flora_client_fscp::Sleeper` | [`WebSleeper`] | `window.setTimeout` |
//! | `fscp_crypto::random::SecureRandom` | [`WebSecureRandom`] | `crypto.getRandomValues` via [`WebRng`] |
//!
//! # Storage rules
//!
//! - The profile is sealed as a `ClientStateEnvelope` (`client_state_envelope.md` §2/§4):
//!   `account_id` is the normalised owner, `profile_id` is the origin namespace, and both are
//!   AAD — a cross-account or cross-origin swap cannot authenticate.
//! - The DEK never leaves WebCrypto: it is a non-extractable `CryptoKey` stored in the same
//!   IndexedDB database, so no key bytes exist in Rust or JavaScript.
//! - The state slot is per origin and kind, exactly as the envelope design defines it. A
//!   stored profile that does not authenticate for the current owner is a foreign profile:
//!   the adapter fails closed instead of wiping or overwriting it. Signing out clears it
//!   through `KeyStorage::clear_all_profiles`.
//! - [`WebFscpKeyStorage::seal_profile_record`] returns the sealed envelope it wrote, so a
//!   caller that must hand the state to another store receives ciphertext and a header only:
//!   the DEK stays inside WebCrypto and the profile never leaves this module in plaintext.
//!
//! # Cross-tab note
//!
//! Two tabs of the messaging origin share one IndexedDB namespace, so the sealed-profile
//! read/decide/write window must be exclusive across documents. [`WebLocksExecutor`] asks the
//! platform for `navigator.locks.request` under a name derived from the normalized owner:
//! bodies of one owner run one after another, bodies of different owners do not block each
//! other (`client_state_envelope.md` §5.4, `origin_bridge.md` §3). [`SerialExecutor`] stays the
//! in-realm fallback for hosts without the API; a stateful caller must run under one or the
//! other, never under both.

use std::future::Future;

use flora_client_fscp::{FscpProfileRecord, KeyStorage, OwnerSerializer, Sleeper};
use flora_client_state::{
    Aead, ClientStateEnvelope, EnvelopeHeader, StateError, StateKind, StateStore, open, seal,
};
use fscp_crypto::CryptoError;
use fscp_crypto::random::SecureRandom;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{CryptoKey, IdbTransactionMode};

use super::state::{WebCryptoAead, WebCryptoError, generate_aes_gcm_key};
use super::state_db::{KEYS_STORE, StateDbError, open_state_db, wait};
use super::state_store::{IdbStateStore, StateStoreError};

/// State kind the FSCP profile is sealed under (`fscp.profile`).
pub const FSCP_PROFILE_KIND: StateKind = StateKind::FscpProfile;

/// Stable `key_id` of the profile DEK. Rotation is a later slice.
pub const FSCP_PROFILE_DEK_ID: &str = "fscp-profile-dek-v1";

/// IndexedDB key of the profile DEK handle: `${profileId}\0${kind}\0${keyId}`.
#[must_use]
pub fn profile_dek_slot(profile_id: &str) -> String {
    format!(
        "{profile_id}\u{0}{}\u{0}{FSCP_PROFILE_DEK_ID}",
        FSCP_PROFILE_KIND.as_str()
    )
}

/// Why a sealed-profile operation failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WebFscpStorageError {
    /// The state store rejected the operation (envelope format or revision).
    #[error(transparent)]
    State(#[from] StateStoreError),
    /// IndexedDB is unavailable or a platform call failed.
    #[error(transparent)]
    Platform(#[from] StateDbError),
    /// WebCrypto is unavailable or refused the operation.
    #[error(transparent)]
    Crypto(#[from] WebCryptoError),
    /// A stored envelope exists but does not authenticate for this owner: a foreign
    /// profile, a lost DEK or tampering. Fail closed, never overwrite.
    #[error("the stored FSCP profile does not authenticate for this account")]
    Unreadable,
    /// The stored envelope authenticated but is not a profile record.
    #[error("the stored FSCP profile is not decodable")]
    Corrupt,
}

/// Sealed `fscp.profile` storage for one origin namespace.
pub struct WebFscpKeyStorage {
    profile_id: String,
    store: IdbStateStore,
}

impl std::fmt::Debug for WebFscpKeyStorage {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WebFscpKeyStorage")
            .field("profile_id", &self.profile_id)
            .finish_non_exhaustive()
    }
}

impl WebFscpKeyStorage {
    /// Opens the state database for `profile_id` (`messaging.<host>.v1`).
    ///
    /// # Errors
    ///
    /// [`WebFscpStorageError::Platform`] when IndexedDB is unavailable.
    pub async fn open(profile_id: &str) -> Result<Self, WebFscpStorageError> {
        Ok(Self {
            profile_id: profile_id.to_owned(),
            store: IdbStateStore::open(profile_id).await?,
        })
    }

    /// The origin namespace this adapter reads and writes.
    #[must_use]
    pub fn profile_id(&self) -> &str {
        &self.profile_id
    }

    /// Reads the DEK handle; `None` when this origin never sealed a profile.
    async fn read_dek(&self) -> Result<Option<CryptoKey>, WebFscpStorageError> {
        let db = open_state_db().await?;
        let transaction = db
            .transaction_with_str_and_mode(KEYS_STORE, IdbTransactionMode::Readonly)
            .map_err(|_| WebFscpStorageError::Platform(StateDbError::Platform))?;
        let store = transaction
            .object_store(KEYS_STORE)
            .map_err(|_| WebFscpStorageError::Platform(StateDbError::Platform))?;
        let request = store
            .get(&JsValue::from_str(&profile_dek_slot(&self.profile_id)))
            .map_err(|_| WebFscpStorageError::Platform(StateDbError::Platform))?;
        let value = wait(&request).await?;
        if value.is_undefined() || value.is_null() {
            return Ok(None);
        }
        value
            .dyn_into::<CryptoKey>()
            .map(Some)
            .map_err(|_| WebFscpStorageError::Unreadable)
    }

    /// Reads the DEK, creating and storing one when `create` is set and none exists.
    async fn dek(&self, create: bool) -> Result<Option<CryptoKey>, WebFscpStorageError> {
        if let Some(key) = self.read_dek().await? {
            return Ok(Some(key));
        }
        if !create {
            return Ok(None);
        }
        let key = generate_aes_gcm_key().await?;
        let db = open_state_db().await?;
        let transaction = db
            .transaction_with_str_and_mode(KEYS_STORE, IdbTransactionMode::Readwrite)
            .map_err(|_| WebFscpStorageError::Platform(StateDbError::Platform))?;
        let store = transaction
            .object_store(KEYS_STORE)
            .map_err(|_| WebFscpStorageError::Platform(StateDbError::Platform))?;
        let key_value: &JsValue = key.as_ref();
        let request = store
            .put_with_key(
                key_value,
                &JsValue::from_str(&profile_dek_slot(&self.profile_id)),
            )
            .map_err(|_| WebFscpStorageError::Platform(StateDbError::Platform))?;
        wait(&request).await?;
        Ok(Some(key))
    }

    async fn read_envelope(&self) -> Result<Option<ClientStateEnvelope>, WebFscpStorageError> {
        self.store.read(FSCP_PROFILE_KIND).await.map_err(Into::into)
    }

    /// Authenticate one stored envelope for `owner_norm` and decode the profile inside it.
    async fn open_record(
        &self,
        envelope: &ClientStateEnvelope,
        owner_norm: &str,
    ) -> Result<FscpProfileRecord, WebFscpStorageError> {
        let Some(key) = self.dek(false).await? else {
            return Err(WebFscpStorageError::Unreadable);
        };
        let plaintext = open(
            &WebCryptoAead,
            &key,
            FSCP_PROFILE_KIND,
            envelope,
            owner_norm,
            &self.profile_id,
        )
        .await
        .map_err(|_| WebFscpStorageError::Unreadable)?;
        serde_json::from_slice(&plaintext).map_err(|_| WebFscpStorageError::Corrupt)
    }

    async fn read_record(
        &self,
        owner_norm: &str,
    ) -> Result<Option<FscpProfileRecord>, WebFscpStorageError> {
        let Some(envelope) = self.read_envelope().await? else {
            return Ok(None);
        };
        self.open_record(&envelope, owner_norm).await.map(Some)
    }

    /// Seal `record` for `owner_norm` at the next revision and persist it.
    ///
    /// The stored envelope is authenticated before the revision is bumped, so a profile that does
    /// not decrypt for this owner — another account, another origin namespace, a lost DEK,
    /// tampering — is refused instead of overwritten. The returned envelope carries the header and
    /// ciphertext only: its nonce/key id are public and the DEK never leaves WebCrypto.
    ///
    /// # Errors
    ///
    /// [`WebFscpStorageError::Unreadable`] when the stored envelope does not authenticate for this
    /// owner, [`WebFscpStorageError::Corrupt`] when it is not a profile record or cannot be
    /// serialised, [`WebFscpStorageError::Platform`] when IndexedDB is unavailable or a request
    /// fails, and [`WebFscpStorageError::Crypto`] when WebCrypto refuses key generation or the AEAD.
    pub async fn seal_profile_record(
        &mut self,
        owner_norm: &str,
        record: &FscpProfileRecord,
    ) -> Result<ClientStateEnvelope, WebFscpStorageError> {
        let stored = self.read_envelope().await?;
        let revision = match &stored {
            Some(envelope) => {
                self.open_record(envelope, owner_norm).await?;
                envelope.revision.saturating_add(1)
            }
            None => 1,
        };
        let key = self
            .dek(true)
            .await?
            .ok_or(WebFscpStorageError::Unreadable)?;
        let plaintext = serde_json::to_vec(record).map_err(|_| WebFscpStorageError::Corrupt)?;
        let nonce = fresh_nonce().map_err(WebFscpStorageError::Crypto)?;
        let header = EnvelopeHeader {
            kind: FSCP_PROFILE_KIND,
            revision,
            key_id: FSCP_PROFILE_DEK_ID,
            aead: Aead::Aes256Gcm,
            nonce: &nonce,
            account_id: owner_norm,
            profile_id: &self.profile_id,
        };
        let envelope = seal(&WebCryptoAead, &key, &header, &plaintext)
            .await
            .map_err(|error| match error {
                StateError::Adapter(inner) => WebFscpStorageError::Crypto(inner),
                StateError::Envelope(_) => WebFscpStorageError::Corrupt,
            })?;
        self.store.write(envelope.clone()).await?;
        Ok(envelope)
    }
}

impl KeyStorage for WebFscpKeyStorage {
    type Error = WebFscpStorageError;

    async fn get_profile(
        &self,
        owner_norm: &str,
    ) -> Result<Option<FscpProfileRecord>, Self::Error> {
        self.read_record(owner_norm).await
    }

    async fn set_profile(
        &mut self,
        owner_norm: &str,
        record: &FscpProfileRecord,
    ) -> Result<(), Self::Error> {
        // Gate-free by contract: the `OwnerSerializer` is held by the caller (resolve, recovery,
        // device conversion, the facade's own sealer). Taking the per-owner Web Lock here would
        // re-enter a non-reentrant lock and deadlock those callers.
        self.seal_profile_record(owner_norm, record)
            .await
            .map(|_| ())
    }

    async fn clear_profile(&mut self, owner_norm: &str) -> Result<(), Self::Error> {
        // Only a profile that authenticates for this owner may be removed; a foreign or
        // unreadable envelope stays untouched (fail closed). Gate-free by contract: the caller owns
        // the per-owner `OwnerSerializer`, so taking the Web Lock here would re-enter it.
        if self.read_record(owner_norm).await?.is_some() {
            self.store.remove(FSCP_PROFILE_KIND).await?;
        }
        Ok(())
    }

    async fn clear_all_profiles(&mut self) -> Result<(), Self::Error> {
        self.store.remove(FSCP_PROFILE_KIND).await?;
        Ok(())
    }
}

/// 12-byte AES-GCM nonce from the platform CSPRNG; fails closed without WebCrypto.
fn fresh_nonce() -> Result<[u8; 12], WebCryptoError> {
    #[cfg(target_arch = "wasm32")]
    {
        let crypto = super::state::crypto()?;
        let mut nonce = [0_u8; 12];
        crypto
            .get_random_values_with_u8_array(&mut nonce)
            .map_err(|_| WebCryptoError::Operation)?;
        Ok(nonce)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Err(WebCryptoError::Unavailable)
    }
}

/// `OwnerSerializer` backed by the Web Locks API (`navigator.locks.request`).
///
/// The gate is shared by every document of the origin: two messaging tabs resolve the same
/// account one after another, so the read/decide/write window of the sealed profile cannot
/// interleave, and the logout wipe can hold the same gate. The lock name is derived from the
/// normalized owner; different owners do not block each other.
///
/// `navigator.locks` is a secure-context API. When it is missing (a host build, an insecure
/// origin, an old engine) or the owner is not a canonical token, the executor runs the body
/// inline exactly like [`SerialExecutor`]; the fallback is recorded in
/// `documents/known/security.md`.
#[derive(Debug, Default, Clone, Copy)]
pub struct WebLocksExecutor;

impl OwnerSerializer for WebLocksExecutor {
    fn run<'a, T, F, Fut>(&'a self, owner_norm: &'a str, body: F) -> impl Future<Output = T> + 'a
    where
        F: FnOnce() -> Fut + 'a,
        Fut: Future<Output = T> + 'a,
        T: 'a,
    {
        let name = lock_name(owner_norm);
        async move {
            #[cfg(target_arch = "wasm32")]
            {
                if let Some(name) = name.as_deref()
                    && let Some(gate) = acquire(name).await
                {
                    let value = body().await;
                    gate.release();
                    return value;
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            let _ = name;
            body().await
        }
    }
}

/// Web Locks name for one normalized owner, or `None` when the owner cannot be
/// used in a lock name.
#[must_use]
pub fn lock_name(owner_norm: &str) -> Option<String> {
    let owner = owner_norm.trim().to_ascii_lowercase();
    let valid = !owner.is_empty()
        && owner.len() <= 64
        && owner
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    valid.then(|| format!("flora.fscp.profile.{owner}"))
}

/// `OwnerSerializer` for one JS realm.
///
/// Bodies run immediately and in call order; the host cannot interleave them inside one
/// task. Cross-tab exclusion is not claimed (see the module note); browser hosts use
/// [`WebLocksExecutor`].
#[derive(Debug, Default, Clone, Copy)]
pub struct SerialExecutor;

impl OwnerSerializer for SerialExecutor {
    fn run<'a, T, F, Fut>(&'a self, _owner_norm: &'a str, body: F) -> impl Future<Output = T> + 'a
    where
        F: FnOnce() -> Fut + 'a,
        Fut: Future<Output = T> + 'a,
        T: 'a,
    {
        body()
    }
}

/// One granted Web Lock; resolving it releases the lock.
#[cfg(target_arch = "wasm32")]
struct LockGate {
    release: std::rc::Rc<std::cell::RefCell<Option<js_sys::Function>>>,
}

#[cfg(target_arch = "wasm32")]
impl LockGate {
    fn release(self) {
        if let Some(resolve) = self.release.borrow_mut().take() {
            let _ = resolve.call0(&JsValue::UNDEFINED);
        }
    }
}

/// Requests the exclusive lock `name` and waits until the platform grants it.
///
/// Returns `None` when the API is unavailable, the request threw, or the document is not
/// fully active: the caller then runs the body inline (the recorded fallback). A rejected
/// request settles the wait as "no gate" instead of hanging the resolve.
#[cfg(target_arch = "wasm32")]
async fn acquire(name: &str) -> Option<LockGate> {
    use std::cell::RefCell;
    use std::rc::Rc;

    use wasm_bindgen::closure::Closure;

    let window = web_sys::window()?;
    let navigator = window.navigator();
    let locks = js_sys::Reflect::get(navigator.as_ref(), &JsValue::from_str("locks")).ok()?;
    if !locks.is_object() {
        return None;
    }
    let request = js_sys::Reflect::get(&locks, &JsValue::from_str("request")).ok()?;
    let request: js_sys::Function = request.dyn_into().ok()?;

    // The callback runs at acquisition; it resolves `acquired` and hands the
    // platform the promise that keeps the lock until `release()`.
    let mut acquired_resolver = None;
    let mut acquired_rejecter = None;
    let acquired = js_sys::Promise::new(&mut |resolve, reject| {
        acquired_resolver = Some(resolve);
        acquired_rejecter = Some(reject);
    });
    let acquired_resolver = acquired_resolver?;
    let acquired_rejecter = acquired_rejecter?;
    let mut release_resolver = None;
    let release = js_sys::Promise::new(&mut |resolve, _reject| {
        release_resolver = Some(resolve);
    });
    let release_resolver = Rc::new(RefCell::new(release_resolver));

    let acquire_signal = acquired_resolver.clone();
    let callback = Closure::once(move |_lock: JsValue| -> JsValue {
        let _ = acquire_signal.call0(&JsValue::UNDEFINED);
        release.into()
    });
    let callback = callback.into_js_value();
    let pending = request
        .call2(&locks, &JsValue::from_str(name), &callback)
        .ok()?;

    let reject_signal = acquired_rejecter;
    let on_rejected = Closure::once_into_js(move |error: JsValue| -> JsValue {
        // Отказ в локе — это «no gate» (caller идёт в in-realm fallback),
        // а не выданный LockGate: реджектим ожидание, а не резолвим его.
        let _ = reject_signal.call1(&JsValue::undefined(), &error);
        JsValue::UNDEFINED
    });
    if let Ok(catch) = js_sys::Reflect::get(&pending, &JsValue::from_str("catch"))
        && let Ok(catch) = catch.dyn_into::<js_sys::Function>()
    {
        let _ = catch.call1(&pending, &on_rejected);
    }

    JsFuture::from(acquired).await.ok()?;
    Some(LockGate {
        release: release_resolver,
    })
}

/// Runs `body` while holding the exclusive origin-wide Web Lock `name` when the Web Locks API
/// is available; otherwise runs `body` inline like [`SerialExecutor`].
///
/// Shared by the durable FCS-2 v2 slot writer under its own `flora.fscp.v2.<profile>` lock, so the
/// read/check/seal/write window of two documents cannot interleave.
pub(super) async fn with_web_lock<T, F, Fut>(name: &str, body: F) -> T
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = T>,
{
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(gate) = acquire(name).await {
            let value = body().await;
            gate.release();
            return value;
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = name;
    body().await
}

/// Timer port over `window.setTimeout`.
#[derive(Debug, Default, Clone, Copy)]
pub struct WebSleeper;

impl Sleeper for WebSleeper {
    async fn sleep(&self, duration_ms: u64) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let promise = js_sys::Promise::new(&mut |resolve, _reject| {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
                &resolve,
                i32::try_from(duration_ms).unwrap_or(i32::MAX),
            );
        });
        let _ = JsFuture::from(promise).await;
    }
}

/// `SecureRandom` fed by `crypto.getRandomValues`; fails closed without WebCrypto.
///
/// The kernel signature is fallible and this adapter uses it: a missing `window.crypto` or a
/// refused `getRandomValues` is [`CryptoError::RandomSource`], never a clock-derived fallback.
#[derive(Debug, Default, Clone, Copy)]
pub struct WebSecureRandom;

impl SecureRandom for WebSecureRandom {
    fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), CryptoError> {
        #[cfg(target_arch = "wasm32")]
        {
            let crypto = super::state::crypto().map_err(|_| CryptoError::RandomSource)?;
            // `getRandomValues` caps one call at 65536 bytes.
            for chunk in dst.chunks_mut(65536) {
                crypto
                    .get_random_values_with_u8_array(chunk)
                    .map_err(|_| CryptoError::RandomSource)?;
            }
            Ok(())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = dst;
            Err(CryptoError::RandomSource)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Width is a frozen property of the adapter's AEAD choice; `fresh_nonce` itself needs the
    // browser CSPRNG, so its behaviour is checked only under wasm32 below.
    #[test]
    fn aes_gcm_nonce_width_is_pinned() {
        assert_eq!(Aead::Aes256Gcm.nonce_len(), 12);
    }

    // `fresh_nonce` draws from `crypto.getRandomValues`; the imported static is wasm-only.
    #[cfg(target_arch = "wasm32")]
    #[test]
    fn fresh_nonces_are_twelve_bytes_and_distinct() {
        let first = fresh_nonce().expect("platform nonce");
        let second = fresh_nonce().expect("platform nonce");
        assert_eq!(first.len(), Aead::Aes256Gcm.nonce_len());
        assert_ne!(first, second, "two platform nonces must differ");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_secure_random_and_nonce_fail_closed_without_webcrypto() {
        let mut bytes = [0_u8; 32];
        assert_eq!(
            WebSecureRandom.fill_bytes(&mut bytes),
            Err(CryptoError::RandomSource)
        );
        assert_eq!(
            fresh_nonce().expect_err("no WebCrypto on a host build"),
            WebCryptoError::Unavailable
        );
    }

    #[test]
    fn dek_slot_is_namespaced_by_profile_and_kind() {
        assert_eq!(
            profile_dek_slot("messaging.chat.flora-s.net.v1"),
            "messaging.chat.flora-s.net.v1\u{0}fscp.profile\u{0}fscp-profile-dek-v1"
        );
    }

    #[test]
    fn lock_names_follow_the_normalized_owner() {
        assert_eq!(
            lock_name("7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d").as_deref(),
            Some("flora.fscp.profile.7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d")
        );
        assert_eq!(
            lock_name("  7B0C1A2D-3E4F-4A5B-8C9D-0E1F2A3B4C5D  ").as_deref(),
            Some("flora.fscp.profile.7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d")
        );
    }

    #[test]
    fn owners_that_cannot_name_a_lock_fall_back_inline() {
        assert_eq!(lock_name(""), None);
        assert_eq!(lock_name("   "), None);
        assert_eq!(lock_name("owner with spaces"), None);
        assert_eq!(lock_name(&"a".repeat(65)), None);
    }
}
