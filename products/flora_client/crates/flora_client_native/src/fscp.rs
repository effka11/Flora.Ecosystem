//! Native FSCP facade — the `flora-client-fscp` orchestration composed over native seams.
//!
//! Owner: `Flora.Client`. Placement and dependency rule: `next_architecture.md` §8.1 (the native
//! compositor is what the FFI reaches; `flora-client-ffi` does not see the FSCP crate directly).
//!
//! The orchestration crate is deliberately I/O-free: it *defines* the ports and every side effect
//! is pulled through them. This module supplies the platform half:
//!
//! - [`NativeProfileStore`] — the [`KeyStorage`] adapter. In-process only; the OS keystore
//!   (Android Keystore/StrongBox, iOS keychain) is host glue and replaces it behind the same port.
//! - [`NativeSleeper`] — the OS timer for retry backoff. It blocks the polling thread on purpose:
//!   the facade carries no async runtime, and `ffi_abi.md` §2 already forbids running commands on
//!   the UI thread, so the FFI host polls it on its worker.
//! - [`NativeOwnerGate`] — the [`OwnerSerializer`] for the single-threaded worker.
//! - [`NativeCryptoRng`] — OS entropy for key material; a failed OS read stops the operation
//!   instead of deriving predictable keys.
//!
//! The server half — [`E2eApi`] — stays a type parameter: the FFI host implements it over HTTP
//! through the bridge and the facade never learns the transport.
//!
//! # No secrets on this surface
//!
//! The store never hands out the profile record (it carries private key halves). Callers see a
//! token-free [`NativeProfileSummary`] or a plain "material is present" flag; material itself is
//! only returned to the code that feeds the FSCP orchestration.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use flora_client_fscp::{
    E2eApi, FscpBootstrapError, FscpClientEpoch, FscpEnsureError, FscpEnsureOptions,
    FscpEnsureOutcome, FscpEnsurePorts, FscpEpochError, FscpEpochOutcome, FscpKeyMaterialError,
    FscpLocalMaterial, FscpProfileRecord, FscpResolveOptions, FscpResolveOutcome, FscpResolvePorts,
    FscpRetryOptions, FscpSyncOnLoginOptions, FscpSyncOnLoginResult, FscpSyncPorts, KeyStorage,
    OwnerSerializer, Sleeper, check_fscp_epoch, clear_fscp_material_for_user, create_fscp_deadline,
    ensure_key_backup_on_server, load_fscp_local_material, normalize_owner,
    persist_fscp_local_material, resolve_fscp_material_on_device, sync_fscp_on_login,
};

use crate::{NativeClock, NativeCryptoRng};

/// Why the in-process profile store refused an operation.
#[derive(Debug, thiserror::Error)]
pub enum NativeProfileStoreError {
    /// Another thread panicked while holding the lock; the store cannot be trusted afterwards.
    #[error("native FSCP profile store is poisoned")]
    Poisoned,
}

/// Token-free view of one stored profile.
///
/// The private halves never leave [`NativeProfileStore`]; this summary is what a snapshot or a host
/// screen may show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeProfileSummary {
    /// Normalized owner the record is stored under.
    pub owner_norm: String,
    /// Server-assigned device id, when the profile carries one.
    pub device_uuid_from_server: Option<String>,
    /// Whether the record carries its own device pair instead of the legacy shared pair.
    pub has_device_pair: bool,
}

/// [`KeyStorage`] adapter over a process-local map.
///
/// This is the seam, not the production store: the profile record survives only the process, so a
/// restart is "no local material" and never a silent plaintext write. The OS keystore adapter is
/// host glue (W9a) and implements the same port.
#[derive(Default)]
pub struct NativeProfileStore {
    profiles: Mutex<BTreeMap<String, FscpProfileRecord>>,
}

impl NativeProfileStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Normalized owners the store currently holds, sorted.
    ///
    /// # Errors
    ///
    /// [`NativeProfileStoreError::Poisoned`] when another thread panicked under the lock.
    pub fn owners(&self) -> Result<Vec<String>, NativeProfileStoreError> {
        Ok(self.lock()?.keys().cloned().collect())
    }

    /// Token-free summary of the profile stored for `owner_user_uuid`, if any.
    ///
    /// # Errors
    ///
    /// [`NativeProfileStoreError::Poisoned`] when another thread panicked under the lock.
    pub fn summary(
        &self,
        owner_user_uuid: &str,
    ) -> Result<Option<NativeProfileSummary>, NativeProfileStoreError> {
        let owner_norm = normalize_owner(owner_user_uuid);
        let profiles = self.lock()?;
        Ok(profiles
            .get(&owner_norm)
            .map(|record| NativeProfileSummary {
                owner_norm,
                device_uuid_from_server: record.device_uuid_from_server.clone(),
                has_device_pair: record.device_agreement_private_b64.is_some()
                    && record.device_signing_private_b64.is_some(),
            }))
    }

    fn lock(
        &self,
    ) -> Result<MutexGuard<'_, BTreeMap<String, FscpProfileRecord>>, NativeProfileStoreError> {
        self.profiles
            .lock()
            .map_err(|_| NativeProfileStoreError::Poisoned)
    }
}

impl KeyStorage for NativeProfileStore {
    type Error = NativeProfileStoreError;

    async fn get_profile(
        &self,
        owner_norm: &str,
    ) -> Result<Option<FscpProfileRecord>, Self::Error> {
        Ok(self.lock()?.get(owner_norm).cloned())
    }

    async fn set_profile(
        &mut self,
        owner_norm: &str,
        record: &FscpProfileRecord,
    ) -> Result<(), Self::Error> {
        self.lock()?.insert(owner_norm.to_owned(), record.clone());
        Ok(())
    }

    async fn clear_profile(&mut self, owner_norm: &str) -> Result<(), Self::Error> {
        self.lock()?.remove(owner_norm);
        Ok(())
    }

    async fn clear_all_profiles(&mut self) -> Result<(), Self::Error> {
        self.lock()?.clear();
        Ok(())
    }
}

/// OS timer for retry backoff.
///
/// `Sleeper` is the one awaitable side effect of the retry machinery, and this adapter has no
/// reactor to hand the wait to: it sleeps the polling thread. That is safe only on the FFI worker
/// (commands never run on the UI thread, `ffi_abi.md` §2); a host that polls the facade on a shared
/// executor supplies its own [`Sleeper`].
#[derive(Debug, Default, Clone, Copy)]
pub struct NativeSleeper;

impl Sleeper for NativeSleeper {
    async fn sleep(&self, duration_ms: u64) {
        std::thread::sleep(Duration::from_millis(duration_ms));
    }
}

/// Owner gate for a single-threaded native host.
///
/// [`OwnerSerializer`] documents that a `run` which executes the body directly is a legal
/// implementation for a single-threaded platform. The FFI runtime serializes commands on one
/// worker thread, so this is exactly that case. A multi-threaded host supplies a real gate (one
/// mutex per owner) on the same port; the orchestration then observes the same contract.
#[derive(Debug, Default, Clone, Copy)]
pub struct NativeOwnerGate;

impl OwnerSerializer for NativeOwnerGate {
    fn run<'a, T, F, Fut>(&'a self, _owner_norm: &'a str, body: F) -> impl Future<Output = T> + 'a
    where
        F: FnOnce() -> Fut + 'a,
        Fut: Future<Output = T> + 'a,
        T: 'a,
    {
        body()
    }
}

/// The FSCP orchestrations of `flora-client-fscp` composed over the native adapters.
///
/// `A` is the host-side [`E2eApi`]: the FFI host implements the six server calls over HTTP and the
/// facade supplies storage, time, entropy and the owner gate. Options borrow the caller's strings,
/// so the host glue copies a command payload in and never keeps a buffer alive across the call.
pub struct NativeFscpFacade<A> {
    api: A,
    storage: NativeProfileStore,
    serializer: NativeOwnerGate,
    clock: NativeClock,
    sleeper: NativeSleeper,
    rng: NativeCryptoRng,
    retry: FscpRetryOptions,
}

impl<A: E2eApi> NativeFscpFacade<A> {
    /// A facade with the FSCP defaults: empty store, OS clock and entropy, default retry policy.
    #[must_use]
    pub fn new(api: A) -> Self {
        Self::with_retry_policy(api, FscpRetryOptions::default())
    }

    /// A facade with an explicit retry policy (attempts/backoff), which the host may tune.
    #[must_use]
    pub fn with_retry_policy(api: A, retry: FscpRetryOptions) -> Self {
        Self {
            api,
            storage: NativeProfileStore::new(),
            serializer: NativeOwnerGate,
            clock: NativeClock,
            sleeper: NativeSleeper,
            rng: NativeCryptoRng,
            retry,
        }
    }

    /// Read-only access to the profile store (summaries, owner list).
    #[must_use]
    pub fn storage(&self) -> &NativeProfileStore {
        &self.storage
    }

    /// Read-only access to the host transport the facade drives.
    #[must_use]
    pub fn api(&self) -> &A {
        &self.api
    }

    /// Resolve the account's FSCP material on this device (`resolveFscpMaterialOnDevice`).
    ///
    /// # Errors
    ///
    /// `FscpBootstrapError` for an empty owner, a store fault, a malformed server key or a failed
    /// operation; the typed refusal of the orchestration is returned as-is.
    pub async fn resolve(
        &mut self,
        options: FscpResolveOptions<'_>,
    ) -> Result<FscpResolveOutcome, FscpBootstrapError<NativeProfileStoreError>> {
        let Self {
            api,
            storage,
            serializer,
            clock,
            sleeper,
            rng,
            retry,
            ..
        } = self;
        resolve_fscp_material_on_device(
            FscpResolvePorts {
                api: &*api,
                storage,
                serializer,
                clock,
                sleeper,
                rng,
                retry_options: retry,
                observer: &(),
            },
            options,
        )
        .await
    }

    /// Login-time resolve + key-backup ensure (`syncFscpOnLogin`).
    ///
    /// # Errors
    ///
    /// `FscpBootstrapError` for an unreadable local profile or an empty owner; resolve/ensure
    /// failures are caught by the orchestrator and reported in the result.
    pub async fn sync_on_login(
        &mut self,
        options: FscpSyncOnLoginOptions<'_>,
    ) -> Result<FscpSyncOnLoginResult, FscpBootstrapError<NativeProfileStoreError>> {
        let Self {
            api,
            storage,
            serializer,
            clock,
            sleeper,
            rng,
            retry,
            ..
        } = self;
        sync_fscp_on_login(
            FscpSyncPorts {
                api: &*api,
                storage,
                serializer,
                clock,
                sleeper,
                rng,
                retry_options: retry,
                observer: &(),
            },
            options,
        )
        .await
    }

    /// Create or heal the server-side password backup (`ensureKeyBackupOnServer`).
    ///
    /// # Errors
    ///
    /// `FscpEnsureError` for a failed read/write or a backup that cannot be built; the typed skip
    /// of the orchestration is returned as an outcome, not an error.
    pub async fn ensure_key_backup(
        &mut self,
        options: FscpEnsureOptions<'_>,
    ) -> Result<FscpEnsureOutcome, FscpEnsureError> {
        let Self {
            api,
            sleeper,
            rng,
            retry,
            clock,
            ..
        } = self;
        let deadline = create_fscp_deadline(&*clock);
        ensure_key_backup_on_server(
            FscpEnsurePorts {
                api: &*api,
                sleeper,
                rng,
                retry_options: retry,
                observer: &(),
            },
            options,
            deadline,
        )
        .await
    }

    /// Ask the server whether this device's epoch/sequence is current (`client_state_envelope.md` §6).
    ///
    /// # Errors
    ///
    /// [`FscpEpochError`] when the call fails or the response is off-contract; a required
    /// re-unlock is an outcome, never an error.
    pub async fn check_epoch(
        &self,
        applied: FscpClientEpoch,
    ) -> Result<FscpEpochOutcome, FscpEpochError> {
        check_fscp_epoch(&self.api, applied).await
    }

    /// Load the locally stored material, if any.
    ///
    /// # Errors
    ///
    /// [`FscpKeyMaterialError`] when the store fails or the record cannot be decoded.
    pub async fn load_local_material(
        &self,
        owner_user_uuid: &str,
    ) -> Result<Option<FscpLocalMaterial>, FscpKeyMaterialError<NativeProfileStoreError>> {
        load_fscp_local_material(&self.storage, owner_user_uuid).await
    }

    /// Whether local material exists for `owner_user_uuid`, without handing it out.
    ///
    /// # Errors
    ///
    /// [`FscpKeyMaterialError`] when the store fails or the record cannot be decoded.
    pub async fn has_local_material(
        &self,
        owner_user_uuid: &str,
    ) -> Result<bool, FscpKeyMaterialError<NativeProfileStoreError>> {
        Ok(self.load_local_material(owner_user_uuid).await?.is_some())
    }

    /// Persist material for `owner_user_uuid` (registration/recovery writes the profile directly).
    ///
    /// # Errors
    ///
    /// [`FscpKeyMaterialError`] for an empty owner or a store fault.
    pub async fn persist_local_material(
        &mut self,
        owner_user_uuid: &str,
        material: &FscpLocalMaterial,
    ) -> Result<(), FscpKeyMaterialError<NativeProfileStoreError>> {
        persist_fscp_local_material(&mut self.storage, owner_user_uuid, material).await
    }

    /// Remove the profile of one owner (logout/account switch).
    ///
    /// # Errors
    ///
    /// [`FscpKeyMaterialError`] when the store fails.
    pub async fn clear_local_material(
        &mut self,
        owner_user_uuid: &str,
    ) -> Result<(), FscpKeyMaterialError<NativeProfileStoreError>> {
        clear_fscp_material_for_user(&mut self.storage, owner_user_uuid).await
    }

    /// Remove every stored profile (forced sign-out, "clear site data" equivalent).
    ///
    /// # Errors
    ///
    /// [`NativeProfileStoreError`] when the store fails.
    pub async fn clear_all_local_material(&mut self) -> Result<(), NativeProfileStoreError> {
        self.storage.clear_all_profiles().await
    }
}
