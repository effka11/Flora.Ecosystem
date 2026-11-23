//! The I/O-free ports the FSCP orchestration pulls every side effect through.
//!
//! `next_architecture.md` §8.1 fixes `flora-client-fscp` as I/O-free: it *defines* the ports and
//! *uses* them; platform adapters (`flora-client-web` `fscp` profile, `flora-client-ffi`, a BFF
//! shell) implement them. `Clock`, `Rng` and `Telemetry` are reused unchanged from `flora-client`;
//! this crate adds only the FSCP-specific seams.

use std::error::Error;
use std::future::Future;

use flora_client::TransportError;
use flora_client_fscp_state::FscpStateKind;
use flora_client_state::StateKind;
use fscp_client::FscpProfileRecord;
use serde_json::Value;

/// The `flora-client-state` kind the FSCP profile is persisted under (`fscp.profile`).
///
/// The mapping is owned by `flora-client-fscp-state`; this crate only reads it so a
/// [`KeyStorage`] adapter and the orchestration agree on where the profile lives.
pub const FSCP_PROFILE_STATE_KIND: StateKind = FscpStateKind::Profile.state_kind();

/// The five server calls of the FSCP e2e surface.
///
/// Port of the calls `bootstrap.ts` / `messaging.ts` make — `apiGetE2EState`, `apiGetKeyBackup`,
/// `apiPutMyE2ePublicKey`, `apiPutKeyBackup` and `apiTryGetUserE2ePublicKey` — plus the epoch check
/// of `client_state_envelope.md` §6. Payloads are
/// [`Value`] because these routes have no generated DTO; the kernel's `key_backup` codecs parse
/// `&Value` directly.
///
/// Failures are the transport taxonomy ([`TransportError`]) so the retry driver can classify them
/// without a new error type. `try_get_user_e2e_public_key` reports the missing-user case as
/// `Ok(None)` rather than an error, mirroring the TS helper that returns `null` on `404`.
pub trait E2eApi {
    /// `GET` own e2e state (`apiGetE2EState`).
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError`] when the call fails.
    fn get_e2e_state(&self) -> impl Future<Output = Result<Value, TransportError>>;

    /// `GET` own key backup payload (`apiGetKeyBackup`).
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError`] when the call fails, including `404` when no backup exists.
    fn get_key_backup(&self) -> impl Future<Output = Result<Value, TransportError>>;

    /// `POST` own agreement public key (`apiPutMyE2ePublicKey`).
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError`] when the call fails.
    fn put_my_e2e_public_key(
        &self,
        payload: &Value,
    ) -> impl Future<Output = Result<Value, TransportError>>;

    /// `PUT` own key backup (`apiPutKeyBackup`).
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError`] when the call fails.
    fn put_key_backup(
        &self,
        payload: &Value,
    ) -> impl Future<Output = Result<Value, TransportError>>;

    /// `GET` another user's agreement public key, `None` when the user has none
    /// (`apiTryGetUserE2ePublicKey`).
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError`] when the call fails for a reason other than a missing user.
    fn try_get_user_e2e_public_key(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<Value>, TransportError>>;

    /// `POST` the FSCP epoch check (`client_state_envelope.md` §6).
    ///
    /// The host adapter calls the shell route `/api/fscp/epoch-check` (auth, CSRF, rate limit)
    /// with the generated `FscpEpochCheckRequest` body; the route forwards to the `flora-api`
    /// internal route, which the browser never reaches directly. The payload stays a [`Value`]
    /// because the caller already builds it from the generated contract.
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError`] when the call fails.
    fn check_fscp_epoch(
        &self,
        payload: &Value,
    ) -> impl Future<Output = Result<Value, TransportError>>;
}

/// Profile-record persistence: the port behind `loadFscpLocalMaterial`,
/// `persistFscpLocalMaterial` and the store clearers.
///
/// The record is [`FscpProfileRecord`] (unpadded base64url halves plus an optional device id), so
/// no bytes-level codec lives here. Implementations are the host adapters (IndexedDB in
/// `flora-client-web`, a native secure store in `flora-client-ffi`, a BFF); this crate never
/// touches storage itself. The record is persisted under [`FSCP_PROFILE_STATE_KIND`].
pub trait KeyStorage {
    /// Error returned by the backing store.
    type Error: Error + 'static;

    /// Read the stored profile for `owner_norm`, or `None` when nothing is stored.
    ///
    /// # Errors
    ///
    /// Returns [`KeyStorage::Error`] when the store cannot be read.
    fn get_profile(
        &self,
        owner_norm: &str,
    ) -> impl Future<Output = Result<Option<FscpProfileRecord>, Self::Error>>;

    /// Overwrite the stored profile for `owner_norm`.
    ///
    /// # Errors
    ///
    /// Returns [`KeyStorage::Error`] when the store cannot be written.
    fn set_profile(
        &mut self,
        owner_norm: &str,
        record: &FscpProfileRecord,
    ) -> impl Future<Output = Result<(), Self::Error>>;

    /// Remove the stored profile for `owner_norm`.
    ///
    /// # Errors
    ///
    /// Returns [`KeyStorage::Error`] when the store cannot be cleared.
    fn clear_profile(&mut self, owner_norm: &str) -> impl Future<Output = Result<(), Self::Error>>;

    /// Remove every stored profile (logout / account switch).
    ///
    /// # Errors
    ///
    /// Returns [`KeyStorage::Error`] when the store cannot be cleared.
    fn clear_all_profiles(&mut self) -> impl Future<Output = Result<(), Self::Error>>;
}

/// Timer seam.
///
/// The one awaitable side effect of the retry/deadline machinery, so a test injects a fake that
/// records the requested durations and completes at once, keeping retry and deadline outcomes
/// deterministic. There is no ambient timer and no async runtime in this crate.
pub trait Sleeper {
    /// Wait `duration_ms` milliseconds.
    fn sleep(&self, duration_ms: u64) -> impl Future<Output = ()>;
}

/// Owner-scoped serialization of the resolve critical section (`serializeResolveForOwner`).
///
/// The TS keeps a module-level `Map<string, Promise<void>>` of per-owner promise tails: every
/// waiter re-runs the resolve after the previous call, so it observes the latest storage state.
/// That is a process-wide global — and a global protects exactly one JS realm, leaving two browser
/// tabs racing through shared `localStorage` anyway. This crate owns no globals, so the seam is a
/// port instead: the *host* decides what "one owner at a time" means on its platform
/// (`navigator.locks.request` in `flora-client-web`, a `tokio` mutex map or an OS lock in
/// `flora-client-ffi`).
///
/// Contract:
///
/// - [`OwnerSerializer::run`] must run the bodies of all calls carrying the same `owner_norm`
///   strictly one after another: a body starts only when no earlier body for that owner is still
///   running, and bodies of different owners may overlap freely.
/// - The crate never queues on its own and keeps no owner-keyed state: it calls `run` once per
///   resolve and relies on the contract above.
/// - The caller-side deadline therefore starts *inside* the body, so time spent waiting for the
///   gate is not charged against the resolve's budget.
///
/// A `run` that merely executes the body is a legal implementation for a single-threaded platform
/// or a test: it weakens cross-call exclusion, never the correctness of one call. `flora-client-fscp`
/// stays free of ambient state because of that split (`next_architecture.md` §8.1).
pub trait OwnerSerializer {
    /// Run `body` while holding the gate for `owner_norm`.
    fn run<'a, T, F, Fut>(&'a self, owner_norm: &'a str, body: F) -> impl Future<Output = T> + 'a
    where
        F: FnOnce() -> Fut + 'a,
        Fut: Future<Output = T> + 'a,
        T: 'a;
}
