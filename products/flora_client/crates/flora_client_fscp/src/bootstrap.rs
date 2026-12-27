//! Bootstrap orchestration — `products/fscp/ts/src/bootstrap.ts` ported onto the I/O-free ports.
//!
//! Ports the publish/sync/restore primitives (`publishAgreementPublicKey`, `syncFscpDeviceUuid`,
//! `restoreFromPasswordBackup`) and the finalize/retry layer that builds a kernel
//! [`FscpBootstrapResult`]: `finalizeWithServerPubkey`, `finalizeRestoredMaterial`,
//! `publishLocalKeyConfirmed`, `retryPendingFscpOperation` and the pure `restoreFailureResult`
//! mapper. Every side effect is pulled through a port: the server through [`E2eApi`], profile
//! storage through [`crate::KeyStorage`], timers through [`Sleeper`]. Nothing here reads a clock, a
//! timer, the network, the filesystem or an ambient RNG, so the module stays inside the crate's
//! I/O-free contract (`architecture.md` §8.1).
//!
//! SoT asymmetries are preserved on purpose and shape the signatures:
//!
//! - `publishAgreementPublicKey` swallows *every* failure into a soft result; its twin returns
//!   [`FscpPublishOutcome`] and never `Err`.
//! - `syncFscpDeviceUuid` is asymmetric: a missing server key and a public-key mismatch are soft
//!   failures, while a *malformed* server key and a store failure are `Err` ([`FscpSyncError`]).
//! - The TS throws on a store fault, a malformed server key and a failed retried read; those are
//!   [`FscpBootstrapError`] in Rust, while soft skips stay `Ok`.
//! - `restoreFromPasswordBackup` reuses the shared [`FscpOperationError`], so the login-sync
//!   classifier ([`crate::classify_transport_failure`]) works on its failure unchanged; the same
//!   classifier drives [`FscpBootstrapError::failure_class`].
//!
//! Argon2id is not a port: the kernel's [`decrypt_key_backup`] derives it internally, so no KDF seam
//! is defined here.

use std::fmt;

use flora_client::{Rng, TransportError};
use fscp_client::{
    AgreementPublicKeyError, FscpBackupError, FscpBackupErrorKind, FscpBootstrapResult,
    FscpBootstrapStatus, FscpLocalMaterial, FscpPendingOperation, FscpTransportFailureClass,
    KeyBackupBuildError, agreement_pubkeys_equal, agreement_public_key_base64_url,
    decode_agreement_public_key_bytes, decrypt_key_backup, derive_agreement_public_key_bytes,
    parse_key_backup_payload,
};
use fscp_crypto::CryptoError;
use serde_json::Value;

use crate::key_backup_bootstrap::{
    FscpKeyBackupBootstrapError, restore_local_material_from_backup_plaintext,
};
use crate::keys::{FscpKeyMaterialError, normalize_owner, persist_fscp_local_material};
use crate::port::{E2eApi, KeyStorage, Sleeper};
use crate::resilience::{
    FscpOperationError, FscpRetryContext, RetryAttemptObserver, classify_transport_failure,
    with_fscp_retry,
};

/// Outcome of one publish/sync attempt — parity with the TS `PublishResult`.
///
/// The TS unions `{ ok: true; deviceUuid }` with `{ ok: false; error }`. Here the failure cause
/// keeps its type ([`FscpPublishFailure`]) instead of a message string, so a caller can branch
/// without matching text; the success id is read back from the server response.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpPublishOutcome {
    /// The server accepted the agreement public key; this is the device id it returned.
    Published {
        /// Device id read from the response's `deviceUuid` field (`""` when the server omitted it).
        device_uuid: String,
    },
    /// The attempt did not publish, for a typed soft reason.
    Failed(FscpPublishFailure),
}

/// Typed cause of a soft publish/sync failure.
///
/// TS collapses these into one `error: string`; here each cause is its own variant. [`fmt::Display`]
/// still yields the TS text, so telemetry that logs the message keeps matching the SoT.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpPublishFailure {
    /// The publish `PUT` failed at the transport layer (TS: the caught `e.message`).
    Transport(TransportError),
    /// `sync_fscp_device_uuid`: the server publishes no agreement public key for this owner
    /// (TS: `"server pubkey not found"`).
    ServerPublicKeyMissing,
    /// `sync_fscp_device_uuid`: the local material disagrees with the server-published key
    /// (TS: `"pubkey mismatch"`).
    PublicKeyMismatch,
}

impl fmt::Display for FscpPublishFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Transport(error) => error.fmt(f),
            Self::ServerPublicKeyMissing => f.write_str("server pubkey not found"),
            Self::PublicKeyMismatch => f.write_str("pubkey mismatch"),
        }
    }
}

impl std::error::Error for FscpPublishFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Transport(error) => Some(error),
            Self::ServerPublicKeyMissing | Self::PublicKeyMismatch => None,
        }
    }
}

/// Failure of [`sync_fscp_device_uuid`] that is deliberately *not* a soft outcome.
///
/// The TS function reads the server key and decodes it outside its write `try` block, so those two
/// failures reject the promise; only the write half is caught. This enum preserves that split:
///
/// - [`FscpSyncError::Transport`] is the server-key *read* failing;
/// - [`FscpSyncError::MalformedServerPublicKey`] is a server key that is not a 32-byte base64
///   agreement public key;
/// - [`FscpSyncError::Storage`] is the write half's storage step failing (an empty owner or a store
///   fault). The TS caught it into `{ ok: false }`; it is typed `Err` here so a store fault can
///   never be mistaken for "the server declined", which a retry loop would keep re-driving. The name
///   matches [`FscpBootstrapError::Storage`], which carries the same `read+write` payload.
///
/// The `PUT`'s own transport failure stays soft ([`FscpPublishFailure::Transport`]), matching the
/// TS's caught write branch.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpSyncError<E> {
    /// The server-key read (`try_get_user_e2e_public_key`) failed at the transport layer.
    #[error(transparent)]
    Transport(TransportError),
    /// The server-published key is not a valid 32-byte base64 agreement public key.
    #[error(transparent)]
    MalformedServerPublicKey(AgreementPublicKeyError),
    /// Reading or persisting the synced material failed: an empty owner (the store guard) or a store
    /// fault. One variant covers both read and write, exactly as [`FscpBootstrapError::Storage`].
    #[error(transparent)]
    Storage(FscpKeyMaterialError<E>),
}

/// `publishAgreementPublicKey`: derive the agreement public key and `POST` it to the server.
///
/// Parity with the TS: *every* failure is swallowed into a soft [`FscpPublishOutcome::Failed`], so
/// this function never returns `Err`. The `PUT` body is `{ "publicKeyBase64": <b64url> }` with the
/// device id passed as `null`, so no `deviceUuid` key is sent; the assigned id is read back from
/// the response's `deviceUuid` field.
///
/// PRECONDITION (backend contract, MVP): a `PUT` that repeats an unchanged `publicKeyBase64` is
/// idempotent for routing and may only assign `deviceUuid`.
pub async fn publish_agreement_public_key<A>(
    api: &A,
    material: &FscpLocalMaterial,
) -> FscpPublishOutcome
where
    A: E2eApi,
{
    match api
        .put_my_e2e_public_key(&put_public_key_body(material))
        .await
    {
        Ok(response) => FscpPublishOutcome::Published {
            device_uuid: read_device_uuid(&response),
        },
        Err(error) => FscpPublishOutcome::Failed(FscpPublishFailure::Transport(error)),
    }
}

/// `syncFscpDeviceUuid`: publish the local key, then record the server-assigned device id.
///
/// Asymmetric on purpose, matching the TS:
///
/// - a missing server public key or a public-key mismatch is a soft
///   [`FscpPublishOutcome::Failed`] and performs no `PUT`;
/// - a malformed server key ([`decode_agreement_public_key_bytes`] failing) is
///   [`FscpSyncError::MalformedServerPublicKey`], and a failing server-key read is
///   [`FscpSyncError::Transport`] — both are `Err`, because in the TS they throw outside the write
///   `try` block;
/// - the write half (`PUT` + persist) collapses into a soft `Transport` failure, except that a
///   store fault surfaces as [`FscpSyncError::Storage`].
///
/// On success the freshly assigned id is written into the persisted profile before returning, so
/// the stored material carries the new `deviceUuidFromServer`.
///
/// # Errors
///
/// [`FscpSyncError`] as described above.
pub async fn sync_fscp_device_uuid<A, S>(
    api: &A,
    storage: &mut S,
    owner_user_uuid: &str,
    material: &FscpLocalMaterial,
    server_pub_key: Option<&str>,
) -> Result<FscpPublishOutcome, FscpSyncError<S::Error>>
where
    A: E2eApi,
    S: KeyStorage,
{
    let owner_norm = owner_user_uuid.trim().to_lowercase();

    let server_public_key: String = match non_empty(server_pub_key) {
        Some(key) => key.to_owned(),
        None => {
            let bundle = api
                .try_get_user_e2e_public_key(&owner_norm)
                .await
                .map_err(FscpSyncError::Transport)?;
            match non_empty(bundle.as_ref().and_then(read_bundle_public_key)) {
                Some(key) => key.to_owned(),
                None => {
                    return Ok(FscpPublishOutcome::Failed(
                        FscpPublishFailure::ServerPublicKeyMissing,
                    ));
                }
            }
        }
    };

    let local_bytes = derive_agreement_public_key_bytes(material);
    let server_bytes = decode_agreement_public_key_bytes(&server_public_key)
        .map_err(FscpSyncError::MalformedServerPublicKey)?;
    if !agreement_pubkeys_equal(&local_bytes, &server_bytes) {
        return Ok(FscpPublishOutcome::Failed(
            FscpPublishFailure::PublicKeyMismatch,
        ));
    }

    let response = match api
        .put_my_e2e_public_key(&put_public_key_body(material))
        .await
    {
        Ok(response) => response,
        Err(error) => {
            return Ok(FscpPublishOutcome::Failed(FscpPublishFailure::Transport(
                error,
            )));
        }
    };

    let device_uuid = read_device_uuid(&response);
    let updated = material.with_device_uuid_from_server(Some(device_uuid.clone()));
    persist_fscp_local_material(storage, &owner_norm, &updated)
        .await
        .map_err(FscpSyncError::Storage)?;

    Ok(FscpPublishOutcome::Published { device_uuid })
}

/// `restoreFromPasswordBackup`: decrypt the account key backup, returning its local material.
///
/// When `known_backup` is `Some`, that payload is used and the server is not read (TS:
/// `knownBackup === undefined ? await apiGetKeyBackup() : knownBackup`); when it is `None`, the
/// backup is fetched through [`E2eApi::get_key_backup`].
///
/// Failures reuse the shared [`FscpOperationError`] so [`crate::classify_transport_failure`] works
/// on the result: the fetch failure is [`FscpOperationError::Transport`] (a `404` included, which
/// classifies as `not_found`); the parse, the Argon2id-internal decrypt (a wrong password is
/// `aead_auth_failed`) and the restore step are [`FscpOperationError::Backup`]. A restore-step
/// failure ([`restore_local_material_from_backup_plaintext`]) is wrapped as kind `Malformed`,
/// exactly as the TS wraps it. The returned material carries no device id.
///
/// # Errors
///
/// [`FscpOperationError::Transport`] when the fetch fails, and [`FscpOperationError::Backup`] when
/// the payload is malformed, the password is wrong, or the decrypted plaintext is inconsistent.
pub async fn restore_from_password_backup<A>(
    api: &A,
    owner_user_uuid: &str,
    password: &str,
    known_backup: Option<&Value>,
) -> Result<FscpLocalMaterial, FscpOperationError>
where
    A: E2eApi,
{
    let fetched;
    let raw = match known_backup {
        Some(value) => value,
        None => {
            fetched = api
                .get_key_backup()
                .await
                .map_err(FscpOperationError::Transport)?;
            &fetched
        }
    };

    let payload = parse_key_backup_payload(raw).map_err(FscpOperationError::Backup)?;
    let owner_norm = normalize_owner(owner_user_uuid);
    if owner_norm.is_empty() || payload.user_uuid.trim().to_lowercase() != owner_norm {
        return Err(FscpOperationError::Backup(FscpBackupError::new(
            FscpBackupErrorKind::Malformed,
            "Резервная копия принадлежит другому аккаунту.",
        )));
    }
    let plaintext = decrypt_key_backup(&payload, password).map_err(FscpOperationError::Backup)?;
    let restored =
        restore_local_material_from_backup_plaintext(&plaintext).map_err(malformed_restore)?;
    Ok(restored)
}

/// Failure of one finalize/retry step that the TS *throws* (never a soft outcome).
///
/// The TS orchestrator rejects the promise on four kinds of fault — a failed store write, a
/// server-published key that will not decode, a retried read that exhausted its budget or failed
/// permanently, and a refused entropy source while creating an identity — while it *returns* soft
/// `registration_pending` / `orphan_local_profile` results for the rest. This is the one typed error
/// of that throw channel.
///
/// [`FscpBootstrapError::failure_class`] maps it onto the shared [`FscpTransportFailureClass`], so
/// [`restore_failure_result`] — and any future login-sync classifier — can decide retry vs password
/// vs terminal without string matching.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpBootstrapError<E> {
    /// A transport / deadline / backup failure, either from a retried read or from a direct server
    /// call that the TS awaits outside a `try`.
    #[error(transparent)]
    Operation(#[from] FscpOperationError),
    /// The server-published agreement public key is not a valid 32-byte base64 value
    /// (TS: `decodeAgreementPublicKeyBytes` throwing).
    #[error(transparent)]
    MalformedServerPublicKey(#[from] AgreementPublicKeyError),
    /// Reading or persisting the local material failed: an empty owner (the store guard) or a
    /// store fault.
    ///
    /// One variant covers both directions — [`load_fscp_local_material`] reads the profile and
    /// [`persist_fscp_local_material`] writes it — because [`FscpKeyMaterialError`] is the single
    /// type for either.
    #[error(transparent)]
    Storage(#[from] FscpKeyMaterialError<E>),
    /// Building the new password backup failed (the kernel's `create_key_backup`).
    ///
    /// Covers a refused entropy source, out-of-contract KDF parameters, a failing AEAD and a
    /// plaintext that will not serialize; none is evidence about the password or the server, so a
    /// retry cannot help.
    #[error(transparent)]
    Build(#[from] KeyBackupBuildError),
    /// The injected [`Rng`] refused to produce bytes while a new identity was being created
    /// (TS: `createInitialFscpIdentity` rejecting).
    ///
    /// Unreachable through this crate's adapter — `flora_client::Rng::next_u64` cannot fail — but
    /// the kernel's `SecureRandom` signature is fallible, so the branch exists and is typed instead
    /// of being hidden behind an "impossible" unwrap.
    #[error(transparent)]
    RandomSource(CryptoError),
}

impl<E> FscpBootstrapError<E> {
    /// The retry class of this failure, through the shared classifier.
    ///
    /// A malformed server key, a store fault and a refused entropy source are `permanent`: none is
    /// evidence about the password, and retrying an undecodable key, a broken store or a dead RNG
    /// would spin forever.
    #[must_use]
    pub fn failure_class(&self) -> FscpTransportFailureClass {
        match self {
            Self::Operation(error) => classify_transport_failure(error),
            Self::MalformedServerPublicKey(_)
            | Self::Storage(_)
            | Self::Build(_)
            | Self::RandomSource(_) => FscpTransportFailureClass::Permanent,
        }
    }

    /// Whether this is a backup AEAD tag mismatch — the one failure that justifies re-asking for
    /// the password (parity with the first clause of the TS `restoreFailureResult`).
    #[must_use]
    pub fn is_aead_auth_failed(&self) -> bool {
        matches!(
            self,
            Self::Operation(FscpOperationError::Backup(backup))
                if backup.kind() == FscpBackupErrorKind::AeadAuthFailed
        )
    }
}

impl<E> From<FscpSyncError<E>> for FscpBootstrapError<E> {
    fn from(error: FscpSyncError<E>) -> Self {
        match error {
            FscpSyncError::Transport(error) => {
                Self::Operation(FscpOperationError::Transport(error))
            }
            FscpSyncError::MalformedServerPublicKey(error) => Self::MalformedServerPublicKey(error),
            FscpSyncError::Storage(error) => Self::Storage(error),
        }
    }
}

/// How [`finalize_restored_material`] obtains the server bundle.
///
/// The TS parameter is `server?: UserE2eKeyBundle | null`, whose three cases are distinct:
/// `undefined` triggers the retried read, while an explicit `null` skips the read and yields
/// `orphan_local_profile`. `Option<&Value>` cannot express that, so the tri-state is explicit.
#[derive(Debug, Clone, Copy, Default)]
pub enum FscpServerBundle<'a> {
    /// The caller already holds the bundle (or knows there is none: `Supplied(None)`); no read.
    Supplied(Option<&'a Value>),
    /// Read the bundle from the server through the retry helper.
    #[default]
    Read,
}

/// `finalizeWithServerPubkey`: reconcile `material` with the server-published agreement key.
///
/// Derives the local public key and decodes the server key; a mismatch returns `key_mismatch`
/// carrying both keys and persists nothing. On a match it records the device id and persists, then
/// — when still no device id is known — runs [`sync_fscp_device_uuid`]: a soft failure yields
/// `registration_pending{sync_device_uuid}`, success yields `ready` with the freshly assigned id.
/// A profile with its own device keypair keeps its stored registry id and only falls back to the
/// bundle's id (the shared legacy binding) when it has none; a legacy profile takes the bundle's id
/// first, exactly as the TS did.
///
/// # Errors
///
/// [`FscpBootstrapError::MalformedServerPublicKey`] when the bundle's `publicKeyBase64` is not a
/// 32-byte base64 value, [`FscpBootstrapError::Storage`] when a store write fails, and
/// [`FscpBootstrapError::Operation`] when the nested sync read fails — every path the TS throws.
pub async fn finalize_with_server_pubkey<A, S>(
    api: &A,
    storage: &mut S,
    owner_user_uuid: &str,
    material: FscpLocalMaterial,
    server: &Value,
) -> Result<FscpBootstrapResult, FscpBootstrapError<S::Error>>
where
    A: E2eApi,
    S: KeyStorage,
{
    let owner_norm = normalize_owner(owner_user_uuid);
    let server_key = read_bundle_public_key(server).unwrap_or_default();
    let server_bytes = decode_agreement_public_key_bytes(server_key)
        .map_err(FscpBootstrapError::MalformedServerPublicKey)?;

    let local_bytes = derive_agreement_public_key_bytes(&material);
    if !agreement_pubkeys_equal(&local_bytes, &server_bytes) {
        return Ok(key_mismatch_result(material, server_key));
    }

    let device = match material.device_keys() {
        // The bundle names the account's shared legacy `user_e2e_keys` binding. A profile with its
        // own device keypair has a separate registry row, and pointing its approvals and D2D
        // signatures at the shared binding would attest another device, so its stored id wins.
        Some(_) => material
            .device_uuid_from_server()
            .map(str::to_owned)
            .or_else(|| read_bundle_device_uuid(server)),
        None => read_bundle_device_uuid(server)
            .or_else(|| material.device_uuid_from_server().map(str::to_owned)),
    };
    let mut final_material = material.with_device_uuid_from_server(device);
    persist_fscp_local_material(storage, &owner_norm, &final_material)
        .await
        .map_err(FscpBootstrapError::Storage)?;

    if !has_device_id(final_material.device_uuid_from_server()) {
        match sync_fscp_device_uuid(api, storage, &owner_norm, &final_material, Some(server_key))
            .await?
        {
            FscpPublishOutcome::Published { device_uuid } => {
                final_material = final_material.with_device_uuid_from_server(Some(device_uuid));
            }
            FscpPublishOutcome::Failed(_) => {
                return Ok(registration_pending_result(
                    final_material,
                    Some(server_key.to_owned()),
                    FscpPendingOperation::SyncDeviceUuid,
                ));
            }
        }
    }

    Ok(ready_result(final_material, Some(server_key.to_owned())))
}

/// `finalizeRestoredMaterial`: persist the restored material, then reconcile it with the server.
///
/// Persists `material` first, then uses the supplied bundle or reads it through the retry helper.
/// No server public key (absent, empty, or an explicit `Supplied(None)`) yields
/// `orphan_local_profile`; otherwise it delegates to [`finalize_with_server_pubkey`], so the
/// mismatch/sync/ready logic lives in exactly one place.
///
/// # Errors
///
/// [`FscpBootstrapError::Storage`] when the initial store write fails, and
/// [`FscpBootstrapError::Operation`] when the retried server read exhausts its budget or fails
/// permanently; any error from the delegated finalize propagates unchanged.
pub async fn finalize_restored_material<A, S, Sl, R, O>(
    api: &A,
    storage: &mut S,
    owner_user_uuid: &str,
    material: FscpLocalMaterial,
    server: FscpServerBundle<'_>,
    retry: FscpRetryContext<'_, '_, Sl, R, O>,
) -> Result<FscpBootstrapResult, FscpBootstrapError<S::Error>>
where
    A: E2eApi,
    S: KeyStorage,
    Sl: Sleeper,
    R: Rng,
    O: RetryAttemptObserver,
{
    let FscpRetryContext {
        sleeper,
        rng,
        deadline,
        options,
        observer,
    } = retry;

    let owner_norm = normalize_owner(owner_user_uuid);
    persist_fscp_local_material(storage, &owner_norm, &material)
        .await
        .map_err(FscpBootstrapError::Storage)?;

    let read_bundle: Option<Value>;
    let bundle: Option<&Value> = match server {
        FscpServerBundle::Supplied(value) => value,
        FscpServerBundle::Read => {
            read_bundle = with_fscp_retry(
                || async {
                    api.try_get_user_e2e_public_key(&owner_norm)
                        .await
                        .map_err(FscpOperationError::Transport)
                },
                sleeper,
                rng,
                deadline,
                options,
                observer,
            )
            .await?;
            read_bundle.as_ref()
        }
    };

    let has_key = matches!(bundle.and_then(read_bundle_public_key), Some(key) if !key.is_empty());
    match bundle {
        Some(bundle) if has_key => {
            finalize_with_server_pubkey(api, storage, &owner_norm, material, bundle).await
        }
        _ => Ok(orphan_local_profile_result(material)),
    }
}

/// `publishLocalKeyConfirmed`: publish, then persist and read back the server key.
///
/// # Errors
///
/// [`FscpBootstrapError::Storage`] when the store write fails and
/// [`FscpBootstrapError::Operation`] when the post-publish read fails.
pub async fn publish_local_key_confirmed<A, S>(
    api: &A,
    storage: &mut S,
    owner_user_uuid: &str,
    material: FscpLocalMaterial,
) -> Result<FscpBootstrapResult, FscpBootstrapError<S::Error>>
where
    A: E2eApi,
    S: KeyStorage,
{
    publish_local_key_core(api, storage, owner_user_uuid, material).await
}

/// `retryPendingFscpOperation`: finish whichever publish/sync step previously failed.
///
/// The `publish` branch is the *same* sequence as [`publish_local_key_confirmed`] and delegates to
/// the shared core; the `sync_device_uuid` branch re-runs [`sync_fscp_device_uuid`], filling
/// `server_pub_key` on its soft-failure path.
///
/// # Errors
///
/// [`FscpBootstrapError`] whenever the TS throws: a failed post-step read, or a hard sync failure.
pub async fn retry_pending_fscp_operation<A, S>(
    api: &A,
    storage: &mut S,
    owner_user_uuid: &str,
    material: FscpLocalMaterial,
    pending_operation: FscpPendingOperation,
) -> Result<FscpBootstrapResult, FscpBootstrapError<S::Error>>
where
    A: E2eApi,
    S: KeyStorage,
{
    // A pending device identity has no epoch material to publish: retrying would upload the device
    // key as the account's epoch agreement key. Its next step belongs to the target-side recovery.
    if material.pending_device_epoch().is_some() {
        return Ok(registration_pending_result(
            material,
            None,
            pending_operation,
        ));
    }
    if pending_operation == FscpPendingOperation::Publish {
        return publish_local_key_core(api, storage, owner_user_uuid, material).await;
    }

    let owner_norm = normalize_owner(owner_user_uuid);
    match sync_fscp_device_uuid(api, storage, &owner_norm, &material, None).await? {
        FscpPublishOutcome::Failed(_) => {
            let server = read_server_bundle(api, &owner_norm).await?;
            Ok(registration_pending_result(
                material,
                server_pub_key_of(server.as_ref()),
                FscpPendingOperation::SyncDeviceUuid,
            ))
        }
        FscpPublishOutcome::Published { device_uuid } => {
            let ready_material = material.with_device_uuid_from_server(Some(device_uuid));
            let server = read_server_bundle(api, &owner_norm).await?;
            Ok(ready_result(
                ready_material,
                server_pub_key_of(server.as_ref()),
            ))
        }
    }
}

/// `restoreFailureResult`: map a thrown restore/verify failure onto a terminal status.
///
/// `wrong_password` for a backup AEAD tag mismatch (or a `wrong_password` class);
/// `backup_not_found` for `not_found`; `transient_error` otherwise. The passed `material` and
/// `server_pub_key` are carried through unchanged and `pending_operation` is always cleared.
#[must_use]
pub fn restore_failure_result<E>(
    error: &FscpBootstrapError<E>,
    material: Option<FscpLocalMaterial>,
    server_pub_key: Option<String>,
) -> FscpBootstrapResult {
    let failure = error.failure_class();
    let status =
        if error.is_aead_auth_failed() || failure == FscpTransportFailureClass::WrongPassword {
            FscpBootstrapStatus::WrongPassword
        } else if failure == FscpTransportFailureClass::NotFound {
            FscpBootstrapStatus::BackupNotFound
        } else {
            FscpBootstrapStatus::TransientError
        };

    FscpBootstrapResult {
        status,
        material,
        local_pub_key: None,
        server_pub_key,
        pending_operation: None,
        failure: Some(failure),
    }
}

/// Shared publish sequence behind [`publish_local_key_confirmed`] and the `publish` branch of
/// [`retry_pending_fscp_operation`]: publish, persist with the returned device id, read the server
/// key, then report `ready`. A soft publish failure is `registration_pending{publish}` and reads
/// nothing.
///
/// # Errors
///
/// [`FscpBootstrapError::Storage`] when the store write fails and
/// [`FscpBootstrapError::Operation`] when the post-publish read fails.
async fn publish_local_key_core<A, S>(
    api: &A,
    storage: &mut S,
    owner_user_uuid: &str,
    material: FscpLocalMaterial,
) -> Result<FscpBootstrapResult, FscpBootstrapError<S::Error>>
where
    A: E2eApi,
    S: KeyStorage,
{
    let owner_norm = normalize_owner(owner_user_uuid);
    match publish_agreement_public_key(api, &material).await {
        FscpPublishOutcome::Failed(_) => Ok(registration_pending_result(
            material,
            None,
            FscpPendingOperation::Publish,
        )),
        FscpPublishOutcome::Published { device_uuid } => {
            let ready_material = material.with_device_uuid_from_server(Some(device_uuid));
            persist_fscp_local_material(storage, &owner_norm, &ready_material)
                .await
                .map_err(FscpBootstrapError::Storage)?;
            let server = read_server_bundle(api, &owner_norm).await?;
            Ok(ready_result(
                ready_material,
                server_pub_key_of(server.as_ref()),
            ))
        }
    }
}

/// `apiTryGetUserE2ePublicKey`, surfacing a transport failure as an [`FscpBootstrapError`].
///
/// The TS awaits this outside a `try` in the retry layer, so an error rejects the promise.
async fn read_server_bundle<A, E>(
    api: &A,
    owner_norm: &str,
) -> Result<Option<Value>, FscpBootstrapError<E>>
where
    A: E2eApi,
{
    api.try_get_user_e2e_public_key(owner_norm)
        .await
        .map_err(|error| FscpBootstrapError::Operation(FscpOperationError::Transport(error)))
}

/// `server?.publicKeyBase64` as an owned optional string, for a result's `server_pub_key`.
fn server_pub_key_of(server: Option<&Value>) -> Option<String> {
    server.and_then(read_bundle_public_key).map(str::to_owned)
}

/// `buildMismatchResult`: the local and server public keys disagreed (`key_mismatch`).
fn key_mismatch_result(material: FscpLocalMaterial, server_key: &str) -> FscpBootstrapResult {
    FscpBootstrapResult {
        status: FscpBootstrapStatus::KeyMismatch,
        local_pub_key: Some(agreement_public_key_base64_url(&material)),
        material: Some(material),
        server_pub_key: Some(server_key.to_owned()),
        pending_operation: None,
        failure: None,
    }
}

/// A `transient_error`-free soft skip: the operation is still owed to the server.
pub(crate) fn registration_pending_result(
    material: FscpLocalMaterial,
    server_pub_key: Option<String>,
    pending_operation: FscpPendingOperation,
) -> FscpBootstrapResult {
    FscpBootstrapResult {
        status: FscpBootstrapStatus::RegistrationPending,
        local_pub_key: Some(agreement_public_key_base64_url(&material)),
        material: Some(material),
        server_pub_key,
        pending_operation: Some(pending_operation),
        failure: None,
    }
}

/// A `ready` result: material agreed with the server, or was just restored.
pub(crate) fn ready_result(
    material: FscpLocalMaterial,
    server_pub_key: Option<String>,
) -> FscpBootstrapResult {
    FscpBootstrapResult {
        status: FscpBootstrapStatus::Ready,
        local_pub_key: Some(agreement_public_key_base64_url(&material)),
        material: Some(material),
        server_pub_key,
        pending_operation: None,
        failure: None,
    }
}

/// `orphan_local_profile`: local material exists but is not published for this account.
pub(crate) fn orphan_local_profile_result(material: FscpLocalMaterial) -> FscpBootstrapResult {
    FscpBootstrapResult {
        status: FscpBootstrapStatus::OrphanLocalProfile,
        local_pub_key: Some(agreement_public_key_base64_url(&material)),
        material: Some(material),
        server_pub_key: None,
        pending_operation: None,
        failure: None,
    }
}

/// Whether a device id is present and non-empty (the TS `if (!material.deviceUuidFromServer)` test).
fn has_device_id(device: Option<&str>) -> bool {
    matches!(device, Some(id) if !id.is_empty())
}

/// `apiPutMyE2ePublicKey(publicKeyBase64, null)` request body.
///
/// Frozen by the TS: `{ "publicKeyBase64": <b64url> }` and, because the device id is `null`, no
/// `deviceUuid` key at all.
fn put_public_key_body(material: &FscpLocalMaterial) -> Value {
    serde_json::json!({ "publicKeyBase64": agreement_public_key_base64_url(material) })
}

/// `readStr(o, ["deviceUuid", "DeviceUuid"])`: the first string value, `None` when absent.
///
/// Shared by the `PUT` response (which treats absence as `""`) and the server bundle (which keeps
/// the material's own device id when the field is absent).
fn read_bundle_device_uuid(value: &Value) -> Option<String> {
    for key in ["deviceUuid", "DeviceUuid"] {
        if let Some(text) = value.get(key).and_then(Value::as_str) {
            return Some(text.to_owned());
        }
    }
    None
}

/// `readStr(o, ["deviceUuid", "DeviceUuid"])`: the first string value, `""` when absent.
fn read_device_uuid(response: &Value) -> String {
    read_bundle_device_uuid(response).unwrap_or_default()
}

/// `server?.publicKeyBase64`: the camelCase field of the `UserE2eKeyBundle`.
pub(crate) fn read_bundle_public_key(bundle: &Value) -> Option<&str> {
    bundle.get("publicKeyBase64").and_then(Value::as_str)
}

/// `value?.trim()` with the TS falsy test folded in: `None` for a missing or blank value.
pub(crate) fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|trimmed| !trimmed.is_empty())
}

/// The TS wraps a restore-step failure as `FscpBackupError("malformed", message)`.
fn malformed_restore(error: FscpKeyBackupBootstrapError) -> FscpOperationError {
    FscpOperationError::Backup(FscpBackupError::new(
        FscpBackupErrorKind::Malformed,
        error.to_string(),
    ))
}
