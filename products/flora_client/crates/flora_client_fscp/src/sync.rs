//! Login-sync server backup — `ensureKeyBackupOnServer` from
//! `products/fscp/ts/src/sync_on_login.ts` (lines 89–263).
//!
//! The login path calls this once per account after a password was just proven current: it creates
//! or heals the server-side password backup from the local material, but only when it is safe to do
//! so. Every side effect is pulled through a port, so the module stays inside the crate's I/O-free
//! contract (`architecture.md` §8.1): the server through [`E2eApi`], timers through
//! [`Sleeper`], randomness through the injected [`Rng`] (`flora_client::Rng`), retry tuning and
//! attempt reporting through [`FscpRetryOptions`] / [`RetryAttemptObserver`].
//!
//! # Control flow (parity with the TS, the order of the guards is the contract)
//!
//! 1. Owner normalisation; an empty owner or a blank password is `Skipped(NoPassword)` with no read.
//! 2. The e2e state — the caller's known value, else one retried `get_e2e_state`.
//! 3. A frozen or `locked` account is `Skipped(LockedOrFrozen)`.
//! 4. Derive the local public key, the backup plaintext and the epoch identity list once.
//! 5. Resolve the existing backup (reusing the caller's known one, else one retried
//!    `get_key_backup`, where `404` is `Missing`): that single read decides both the readability and
//!    the revision the next write builds on.
//! 6. `Healthy` is `Skipped(Unchanged)` — a backup already decrypted during resolve must not run
//!    Argon2id a second time.
//! 7. `KdfFailed` and `Malformed` are skipped *before* the authority check: neither is evidence
//!    about the password, and overwriting could destroy the only recoverable copy.
//! 8. Without an authoritative password the write is refused (`Skipped(NotAuthenticated)`).
//! 9. This device must be the authoritative identity: read the server key, publish it once when it
//!    is absent, and report `Skipped(PubkeyMismatch)` while it stays absent.
//! 10. An undecodable server key is a hard [`FscpEnsureError::MalformedServerPublicKey`].
//! 11. Differing keys and a failing local self-check are soft skips.
//! 12. Build the new payload under a fresh random backup key id.
//! 13. Write it exactly once — a timed-out request may already have consumed the revision, so a
//!     retry would replay a stale revision. `409` is `Skipped(Conflict)`, anything else is `Err`.
//!
//! # Deliberately deferred
//!
//! The TS emits `backup_overwrite_skipped`, `backup_decrypt_failed` and `backup_self_healed`. This
//! crate owns no FSCP telemetry port and will not grow one until a host adapter exists, so those
//! events are not emitted here; the typed [`FscpEnsureOutcome`] carries the same information to the
//! caller that owns telemetry. No dead port is introduced for them.
//!
//! # Login sync — `syncFscpOnLogin`
//!
//! [`sync_fscp_on_login`] is the orchestrator above: the login path calls it once per account to
//! resolve the device material ([`resolve_fscp_material_on_device`]) and then, when the result is
//! usable, heal or create the server backup ([`ensure_key_backup_on_server`]). Its try/catch
//! boundaries are part of the contract:
//!
//! - a *failing resolve* is caught into a hard-coded `transient_error` bootstrap (the TS does not
//!   run `restoreFailureResult` here);
//! - `publishLocalKeyConfirmed` / `retryPendingFscpOperation` are awaited *outside* a `try`, so
//!   their errors become `Err` from the sync;
//! - a *failing ensure* is caught and mapped to a skip reason, never propagated.
//!
//! One [`FscpDeadline`] is created at entry and covers both halves, so a single budget bounds the
//! whole login sync. This is a deliberate, conservative divergence from the TS, whose deferred
//! deadline starts only when the resolve takes the owner gate: starting at the sync entry also
//! charges queue time, which can only make the budget stricter, never longer.

use std::cell::Cell;

use flora_client::{Clock, Rng, TransportError};
use fscp_client::{
    AgreementPublicKeyError, CreateKeyBackupParams, FscpBackupState, FscpBootstrapResult,
    FscpBootstrapStatus, FscpLocalMaterial, FscpTransportFailureClass, KeyBackupBuildError,
    KeyBackupClassification, KeyBackupPlaintext, agreement_pubkeys_equal, classify_key_backup,
    create_key_backup, decode_agreement_public_key_bytes, derive_agreement_public_key_bytes,
    local_material_self_check,
};
use fscp_crypto::CryptoError;
use serde_json::Value;

use crate::bootstrap::{
    FscpBootstrapError, FscpPublishOutcome, non_empty, publish_agreement_public_key,
    publish_local_key_confirmed, read_bundle_public_key, retry_pending_fscp_operation,
};
use crate::key_backup_bootstrap::bootstrap_plaintext_from_local_material;
use crate::keys::normalize_owner;
use crate::port::{E2eApi, KeyStorage, OwnerSerializer, Sleeper};
use crate::resilience::{
    FSCP_RESOLVE_DEADLINE_MS, FscpDeadline, FscpOperationError, FscpRetryContext, FscpRetryOptions,
    RetryAttemptObserver, classify_transport_failure, with_fscp_retry,
};
use crate::resolve::{
    FscpE2eState, FscpKnownBackup, FscpResolveOptions, FscpResolveOutcome, FscpResolvePorts,
    fill_from_rng, resolve_fscp_material_on_device,
};

/// Why a login-sync step did not upload a backup — the TS
/// `SyncFscpOnLoginResult["backupSkippedReason"]` union.
///
/// The vocabulary is frozen and shared: [`ensure_key_backup_on_server`] produces the backup-read
/// and authority members, while the later `syncFscpOnLogin` orchestration adds
/// [`FscpBackupSkipReason::NotReady`], [`FscpBackupSkipReason::UploadError`] and
/// [`FscpBackupSkipReason::TransientError`]. [`FscpBackupSkipReason::as_str`] yields the exact TS
/// strings, so a host adapter can log them unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FscpBackupSkipReason {
    /// The resolve did not reach `ready`, so there is nothing to back up.
    NotReady,
    /// The account is frozen or `locked`.
    LockedOrFrozen,
    /// The server backup already opens with this password.
    Unchanged,
    /// No owner or no account password was supplied.
    NoPassword,
    /// The `PUT` was rejected with `409`: another writer consumed the revision.
    Conflict,
    /// The upload failed for a reason that is not a conflict.
    UploadError,
    /// The password is not proven current, so the write is refused (anti-clobber).
    NotAuthenticated,
    /// The local and server agreement public keys disagree, or the server publishes none.
    PubkeyMismatch,
    /// The local material failed its self-consistency check.
    SelfCheckFailed,
    /// The existing backup is structurally damaged and must not be overwritten.
    Malformed,
    /// Argon2id could not run on this device, which says nothing about the backup.
    KdfFailed,
    /// A retried read exhausted its budget or failed transiently.
    TransientError,
}

impl FscpBackupSkipReason {
    /// The frozen machine-readable label of the TS SoT.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotReady => "not_ready",
            Self::LockedOrFrozen => "locked_or_frozen",
            Self::Unchanged => "unchanged",
            Self::NoPassword => "no_password",
            Self::Conflict => "conflict",
            Self::UploadError => "upload_error",
            Self::NotAuthenticated => "not_authenticated",
            Self::PubkeyMismatch => "pubkey_mismatch",
            Self::SelfCheckFailed => "self_check_failed",
            Self::Malformed => "malformed",
            Self::KdfFailed => "kdf_failed",
            Self::TransientError => "transient_error",
        }
    }
}

/// Result of one ensure attempt — the TS `{ uploaded, skippedReason? }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FscpEnsureOutcome {
    /// The server accepted a freshly built backup.
    Uploaded,
    /// Nothing was written, for a typed reason.
    Skipped(FscpBackupSkipReason),
}

/// Failure of [`ensure_key_backup_on_server`] — the failures the TS *throws*.
///
/// The ensure touches no local storage, so this error is not generic over a store type; it is the
/// subset of [`FscpBootstrapError`] the ensure can produce, with the same [`failure_class`] mapping:
/// a transport/deadline/backup failure is classified through
/// [`classify_transport_failure`], while a malformed server key and a failing backup build are
/// `permanent` (retrying them would spin forever).
///
/// [`failure_class`]: FscpEnsureError::failure_class
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FscpEnsureError {
    /// A retried read failed, or the single `PUT` failed with something other than `409`.
    #[error(transparent)]
    Operation(#[from] FscpOperationError),
    /// The server-published agreement public key is not a valid 32-byte base64 value
    /// (TS: `decodeAgreementPublicKeyBytes` throwing).
    #[error(transparent)]
    MalformedServerPublicKey(#[from] AgreementPublicKeyError),
    /// Building the new password backup failed (the kernel's `create_key_backup`).
    #[error(transparent)]
    Build(#[from] KeyBackupBuildError),
}

impl FscpEnsureError {
    /// The retry class of this failure, through the shared classifier.
    #[must_use]
    pub fn failure_class(&self) -> FscpTransportFailureClass {
        match self {
            Self::Operation(error) => classify_transport_failure(error),
            Self::MalformedServerPublicKey(_) | Self::Build(_) => {
                FscpTransportFailureClass::Permanent
            }
        }
    }
}

/// The inputs of one ensure that are not ports.
#[derive(Clone, Copy)]
pub struct FscpEnsureOptions<'a> {
    /// Owner account id, normalised inside the ensure (`trim().to_lowercase()`, the TS rule).
    pub owner_user_uuid: &'a str,
    /// Account password; blank means "cannot back up yet".
    pub account_password: &'a str,
    /// The material to back up (the caller's local, authoritative-on-this-device material).
    pub material: &'a FscpLocalMaterial,
    /// Allow creating/overwriting the server backup. `true` only where the password was just proven
    /// current (immediately after a login or at registration); restore-only paths pass `false`.
    pub authoritative_overwrite: bool,
    /// The e2e state the resolve already read, so it is not fetched again.
    pub known_e2e_state: Option<&'a FscpE2eState>,
    /// The backup the resolve already read, so the readability is not re-derived (and Argon2id does
    /// not run again).
    pub known_backup: Option<&'a FscpKnownBackup>,
}

impl core::fmt::Debug for FscpEnsureOptions<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpEnsureOptions")
            .field("owner_user_uuid", &self.owner_user_uuid)
            .field("account_password", &&"<redacted>")
            .field("material", &self.material)
            .field("authoritative_overwrite", &self.authoritative_overwrite)
            .field("known_e2e_state", &self.known_e2e_state)
            .field("known_backup", &self.known_backup)
            .finish()
    }
}

/// The ports one ensure pulls its side effects through.
///
/// Bundled into a struct — rather than passed as separate arguments — for the same reason as
/// [`crate::FscpResolvePorts`]: it keeps the call under `clippy::too_many_arguments`.
///
/// The ensure writes nothing locally (it creates the server backup, not the profile), so unlike the
/// resolve ports this bundle carries no [`KeyStorage`] and the ensure is not generic over a store.
pub struct FscpEnsurePorts<'a, A, Sl, R, O> {
    /// Server calls.
    pub api: &'a A,
    /// Timer for retry backoff.
    pub sleeper: &'a Sl,
    /// Entropy for retry jitter, the backup key id and the backup build.
    pub rng: &'a mut R,
    /// Retry tuning (attempts, backoff, jitter).
    pub retry_options: &'a FscpRetryOptions,
    /// Retry-attempt observer (`()` is a no-op).
    pub observer: &'a O,
}

/// `ensureKeyBackupOnServer`: create or heal the server password backup from the local material.
///
/// The ordered guards of the module docs are the contract; the write happens only after every one
/// of them passes. Reads are retried inside `deadline`; the single `PUT` is never retried.
///
/// # Errors
///
/// [`FscpEnsureError`] only for the faults the TS throws: a failed retried read
/// ([`FscpEnsureError::Operation`]), an undecodable server key
/// ([`FscpEnsureError::MalformedServerPublicKey`]), a failing backup build
/// ([`FscpEnsureError::Build`]) and a non-`409` `PUT` failure. Every refusal the TS returns as a
/// skip is `Ok(Skipped(..))`.
pub async fn ensure_key_backup_on_server<A, Sl, R, O>(
    ports: FscpEnsurePorts<'_, A, Sl, R, O>,
    options: FscpEnsureOptions<'_>,
    deadline: FscpDeadline<'_>,
) -> Result<FscpEnsureOutcome, FscpEnsureError>
where
    A: E2eApi,
    Sl: Sleeper,
    R: Rng,
    O: RetryAttemptObserver,
{
    // 1. Owner normalisation and the password guard run before any read.
    let owner_norm = normalize_owner(options.owner_user_uuid);
    let password = options.account_password;
    if owner_norm.is_empty() || password.trim().is_empty() {
        return Ok(FscpEnsureOutcome::Skipped(FscpBackupSkipReason::NoPassword));
    }

    let FscpEnsurePorts {
        api,
        sleeper,
        rng,
        retry_options,
        observer,
    } = ports;
    let owner: &str = &owner_norm;
    let material = options.material;

    // 2. The e2e state: reuse the resolve's read when it is known.
    let e2e_state = match options.known_e2e_state {
        Some(state) => state.clone(),
        None => {
            let raw = with_fscp_retry(
                || async {
                    api.get_e2e_state()
                        .await
                        .map_err(FscpOperationError::Transport)
                },
                sleeper,
                &mut *rng,
                Some(&deadline),
                retry_options,
                observer,
            )
            .await
            .map_err(FscpEnsureError::Operation)?;
            FscpE2eState::from_value(&raw)
        }
    };

    // 3. A frozen or locked account may not be touched.
    if e2e_state.freeze || e2e_state.state == "locked" {
        return Ok(FscpEnsureOutcome::Skipped(
            FscpBackupSkipReason::LockedOrFrozen,
        ));
    }

    // 4. Everything derived from the local material is computed once.
    let local_pub = derive_agreement_public_key_bytes(material);
    let plaintext = bootstrap_plaintext_from_local_material(material);
    let epoch_identity_public_keys = epoch_identity_public_keys_value(&plaintext);

    // 5. The existing backup: one source of truth for readability and revision.
    let known = match options.known_backup {
        Some(known) => known.clone(),
        None => match with_fscp_retry(
            || async {
                api.get_key_backup()
                    .await
                    .map_err(FscpOperationError::Transport)
            },
            sleeper,
            &mut *rng,
            Some(&deadline),
            retry_options,
            observer,
        )
        .await
        {
            Ok(raw) => FscpKnownBackup::Raw(raw),
            Err(error) if is_not_found(&error) => FscpKnownBackup::Missing,
            // A transient network/server error is NOT a password problem; let the caller map it.
            Err(error) => return Err(FscpEnsureError::Operation(error)),
        },
    };
    let (existing_revision, state) = match &known {
        FscpKnownBackup::Missing => (0, FscpBackupState::Missing),
        FscpKnownBackup::Raw(raw) => (
            read_backup_revision(raw),
            classification_state(&classify_key_backup(raw, password)),
        ),
        FscpKnownBackup::Classified { raw, state } => (read_backup_revision(raw), *state),
    };

    // 6. A backup already decrypted during resolve is healthy; never run Argon2id again here.
    if state == FscpBackupState::Healthy {
        return Ok(FscpEnsureOutcome::Skipped(FscpBackupSkipReason::Unchanged));
    }
    // 7. KDF/structural failures are decided before the authority check: neither is safe to
    // overwrite, and neither is evidence about the password.
    if state == FscpBackupState::KdfFailed {
        return Ok(FscpEnsureOutcome::Skipped(FscpBackupSkipReason::KdfFailed));
    }
    if state == FscpBackupState::Malformed {
        return Ok(FscpEnsureOutcome::Skipped(FscpBackupSkipReason::Malformed));
    }
    // 8. From here the state is `missing` or `unreadable`: writing needs a proven-current password.
    if !options.authoritative_overwrite {
        return Ok(FscpEnsureOutcome::Skipped(
            FscpBackupSkipReason::NotAuthenticated,
        ));
    }

    // 9. Confirm this device is the authoritative identity before overwriting the only backup.
    let mut server_pub = server_pub_key(
        read_user_bundle(
            api,
            owner,
            retry_context(sleeper, &mut *rng, &deadline, retry_options, observer),
        )
        .await
        .map_err(FscpEnsureError::Operation)?
        .as_ref(),
    );
    // First registration / healed orphan: publish once, then re-read.
    if server_pub.is_none()
        && let FscpPublishOutcome::Published { .. } =
            publish_agreement_public_key(api, material).await
    {
        server_pub = server_pub_key(
            read_user_bundle(
                api,
                owner,
                retry_context(sleeper, &mut *rng, &deadline, retry_options, observer),
            )
            .await
            .map_err(FscpEnsureError::Operation)?
            .as_ref(),
        );
    }
    let Some(server_pub_str) = server_pub else {
        return Ok(FscpEnsureOutcome::Skipped(
            FscpBackupSkipReason::PubkeyMismatch,
        ));
    };

    // 10. An undecodable server key is a hard error, exactly as the TS throws.
    let server_pub_bytes = decode_agreement_public_key_bytes(&server_pub_str)
        .map_err(FscpEnsureError::MalformedServerPublicKey)?;

    // 11. The keys must agree and the local material must be self-consistent.
    if !agreement_pubkeys_equal(&local_pub, &server_pub_bytes) {
        return Ok(FscpEnsureOutcome::Skipped(
            FscpBackupSkipReason::PubkeyMismatch,
        ));
    }
    if !local_material_self_check(material, &server_pub_bytes) {
        return Ok(FscpEnsureOutcome::Skipped(
            FscpBackupSkipReason::SelfCheckFailed,
        ));
    }

    // 12. Build the new payload under a fresh backup key id, one revision past the existing one.
    let backup_key_id = uuid_v4_from_rng(&mut *rng);
    let build_rng = &mut *rng;
    let mut fill = |dst: &mut [u8]| -> Result<(), CryptoError> {
        fill_from_rng(build_rng, dst);
        Ok(())
    };
    let payload = create_key_backup(
        &mut fill,
        &CreateKeyBackupParams {
            user_uuid: owner,
            password,
            plaintext: &plaintext,
            backup_revision: existing_revision.saturating_add(1),
            epoch_set_revision: 1,
            backup_key_id: &backup_key_id,
            kdf: None,
        },
    )
    .map_err(FscpEnsureError::Build)?;

    let mut body = serde_json::Map::new();
    body.insert(
        "keyBackup".to_owned(),
        serde_json::to_value(&payload).map_err(KeyBackupBuildError::from)?,
    );
    body.insert(
        "epochIdentityPublicKeys".to_owned(),
        epoch_identity_public_keys,
    );

    // 13. Deliberately one write attempt: a timed-out request may already have consumed this
    // revision, so a retry would replay a stale revision.
    match api.put_key_backup(&Value::Object(body)).await {
        Ok(_) => Ok(FscpEnsureOutcome::Uploaded),
        Err(error) if is_conflict(&error) => {
            Ok(FscpEnsureOutcome::Skipped(FscpBackupSkipReason::Conflict))
        }
        Err(error) => Err(FscpEnsureError::Operation(FscpOperationError::Transport(
            error,
        ))),
    }
}

/// The retry plumbing one ensure passes down, rebuilt per retried read because it borrows `rng`
/// mutably and so cannot be held across the ensure.
fn retry_context<'a, 'deadline, Sl, R, O>(
    sleeper: &'a Sl,
    rng: &'a mut R,
    deadline: &'a FscpDeadline<'deadline>,
    options: &'a FscpRetryOptions,
    observer: &'a O,
) -> FscpRetryContext<'a, 'deadline, Sl, R, O> {
    FscpRetryContext {
        sleeper,
        rng,
        deadline: Some(deadline),
        options,
        observer,
    }
}

/// `apiTryGetUserE2ePublicKey(ownerNorm)` under the shared retry budget.
///
/// # Errors
///
/// [`FscpOperationError`] with the last transport failure, or the deadline abort.
async fn read_user_bundle<A, Sl, R, O>(
    api: &A,
    owner_norm: &str,
    retry: FscpRetryContext<'_, '_, Sl, R, O>,
) -> Result<Option<Value>, FscpOperationError>
where
    A: E2eApi,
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
    with_fscp_retry(
        || async {
            api.try_get_user_e2e_public_key(owner_norm)
                .await
                .map_err(FscpOperationError::Transport)
        },
        sleeper,
        rng,
        deadline,
        options,
        observer,
    )
    .await
}

/// `server?.publicKeyBase64?.trim()`: the bundle's public key when it is present and non-blank.
fn server_pub_key(server: Option<&Value>) -> Option<String> {
    non_empty(server.and_then(read_bundle_public_key)).map(str::to_owned)
}

/// The TS `isApiRequestError(e) && e.status === 404` test for a retried backup read.
fn is_not_found(error: &FscpOperationError) -> bool {
    matches!(
        error,
        FscpOperationError::Transport(TransportError::Status { status: 404 })
    )
}

/// The `PUT` conflict test: the TS `isApiRequestError(e) && e.status === 409`.
fn is_conflict(error: &TransportError) -> bool {
    matches!(error, TransportError::Status { status: 409 })
}

/// The [`FscpBackupState`] a classification proves — the TS `cls.state`.
///
/// [`KeyBackupClassification`] is non-exhaustive (the kernel may add a readability later); an
/// unknown one falls back to `Unreadable`, the same default the kernel's own classifier uses for an
/// unexpected decrypt failure.
fn classification_state(classification: &KeyBackupClassification) -> FscpBackupState {
    match classification {
        KeyBackupClassification::Healthy { .. } => FscpBackupState::Healthy,
        KeyBackupClassification::Malformed { .. } => FscpBackupState::Malformed,
        KeyBackupClassification::KdfFailed => FscpBackupState::KdfFailed,
        KeyBackupClassification::Unreadable => FscpBackupState::Unreadable,
        _ => FscpBackupState::Unreadable,
    }
}

/// `readNum(o, ["backupRevision", "BackupRevision"]) ?? 0`: the existing revision, `0` when absent.
///
/// The server writes an integer; a non-negative float is truncated like `Math.max(rev, 0)` would
/// clamp it, and anything else (missing, negative, non-numeric) is `0`.
pub(crate) fn read_backup_revision(raw: &Value) -> u64 {
    read_revision(raw, &["backupRevision", "BackupRevision"])
}

/// `readNum(o, ["epochSetRevision", "EpochSetRevision"]) ?? 0`: the epoch-set revision, `0` when
/// absent. Needed by the recovery flow, which builds the next password backup itself.
pub(crate) fn read_epoch_set_revision(raw: &Value) -> u64 {
    read_revision(raw, &["epochSetRevision", "EpochSetRevision"])
}

fn read_revision(raw: &Value, keys: &[&str]) -> u64 {
    keys.iter()
        .find_map(|key| raw.get(*key).and_then(Value::as_number))
        .map_or(0, |number| {
            number
                .as_u64()
                .or_else(|| {
                    number
                        .as_f64()
                        .filter(|value| *value >= 0.0)
                        .map(|value| value as u64)
                })
                .unwrap_or(0)
        })
}

/// `epochIdentityPublicKeysFromPlaintext`: one `{ keyEpochId, epochAccountIdentityPublicKeyBase64Url }`
/// entry per epoch, in plaintext order (the TS does not sort here).
fn epoch_identity_public_keys_value(plaintext: &KeyBackupPlaintext) -> Value {
    let entries = plaintext
        .key_epochs
        .iter()
        .map(|epoch| {
            let mut entry = serde_json::Map::new();
            entry.insert(
                "keyEpochId".to_owned(),
                Value::String(epoch.key_epoch_id.clone()),
            );
            entry.insert(
                "epochAccountIdentityPublicKeyBase64Url".to_owned(),
                Value::String(epoch.epoch_account_identity_public_key_base64_url.clone()),
            );
            Value::Object(entry)
        })
        .collect();
    Value::Array(entries)
}

/// `floraNewUuid()`: a random RFC 4122 version-4 UUID drawn from the injected [`Rng`].
///
/// The version nibble (`4`) and variant bits (`10`) are set on the 16 random bytes, then the value is
/// formatted as the canonical lowercase `8-4-4-4-12` hyphenated form. Entropy comes only from the
/// port — no `uuid` crate and no ambient randomness.
pub(crate) fn uuid_v4_from_rng<R: Rng>(rng: &mut R) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";

    let mut bytes = [0_u8; 16];
    fill_from_rng(rng, &mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;

    let mut out = String::with_capacity(36);
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

// ---------------------------------------------------------------------------
// Login sync
// ---------------------------------------------------------------------------

/// The ports one login sync pulls its side effects through.
///
/// The union of the resolve and ensure ports — one bundle mirroring [`FscpResolvePorts`], because the
/// resolve needs the owner gate and the clock (its deadline is built here, not inside the gate) while
/// the ensure only reads the server. The login sync destructures it once and reborrows `storage` /
/// `rng` for each half, so a single [`FscpDeadline`] can cover both under one budget.
pub struct FscpSyncPorts<'a, A, S, Ser, C, Sl, R, O> {
    /// Server calls.
    pub api: &'a A,
    /// Profile persistence (the resolve reads and writes it; the ensure does not).
    pub storage: &'a mut S,
    /// Owner-scoped mutex the host implements; the resolve runs inside it.
    pub serializer: &'a Ser,
    /// Wall clock the shared deadline reads once, at the sync entry.
    pub clock: &'a C,
    /// Timer for retry backoff.
    pub sleeper: &'a Sl,
    /// Entropy for a newly created identity, retry jitter, the backup key id and the build.
    pub rng: &'a mut R,
    /// Retry tuning (attempts, backoff, jitter).
    pub retry_options: &'a FscpRetryOptions,
    /// Retry-attempt observer (`()` is a no-op); wrapped to count attempts across the whole sync.
    pub observer: &'a O,
}

/// The inputs of one login sync that are not ports — the TS `syncFscpOnLogin` options.
#[derive(Clone, Copy)]
pub struct FscpSyncOnLoginOptions<'a> {
    /// Owner account id, normalised inside the resolve and the ensure.
    pub owner_user_uuid: &'a str,
    /// Account password; a blank or absent value is `None` for every flow (the TS trims first).
    pub account_password: Option<&'a str>,
    /// Publish the local key when the resolve reports `key_mismatch` (the TS default is `true`).
    pub auto_publish_on_mismatch: bool,
    /// Mobile: adopt the backup when the local keys are stale (web passes `false`).
    pub prefer_backup_over_local: bool,
    /// Mobile login: always restore from the password backup, ignoring local storage.
    pub force_restore_from_backup_on_login: bool,
    /// Mobile restore-only logins never push the backup (`true`); web uploads/heals (`false`).
    pub skip_key_backup_upload: bool,
    /// `true` only where the password was just proven current (after login / at registration).
    pub authoritative_overwrite: bool,
}

impl core::fmt::Debug for FscpSyncOnLoginOptions<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FscpSyncOnLoginOptions")
            .field("owner_user_uuid", &self.owner_user_uuid)
            .field(
                "account_password",
                &self.account_password.map(|_| "<redacted>"),
            )
            .field("auto_publish_on_mismatch", &self.auto_publish_on_mismatch)
            .field("prefer_backup_over_local", &self.prefer_backup_over_local)
            .field(
                "force_restore_from_backup_on_login",
                &self.force_restore_from_backup_on_login,
            )
            .field("skip_key_backup_upload", &self.skip_key_backup_upload)
            .field("authoritative_overwrite", &self.authoritative_overwrite)
            .finish()
    }
}

/// Result of one login sync — the TS `SyncFscpOnLoginResult`.
#[derive(Debug)]
pub struct FscpSyncOnLoginResult {
    /// The bootstrap the resolve (possibly re-published/retried) produced.
    pub bootstrap: FscpBootstrapResult,
    /// Whether a fresh backup was accepted by the server.
    pub backup_uploaded: bool,
    /// Why the backup was not uploaded, when it was not.
    pub backup_skipped_reason: Option<FscpBackupSkipReason>,
    /// Failure class of a caught resolve or ensure failure, when one occurred.
    pub failure: Option<FscpTransportFailureClass>,
    /// Retried attempts counted across the resolve and the ensure.
    pub attempts: u32,
}

/// `syncFscpOnLogin`: resolve the device material, then heal or create the server backup.
///
/// The ordered steps are the contract (the TS try/catch boundaries are part of it):
///
/// 1. A blank or absent password is `None` for every flow below.
/// 2. One [`FscpDeadline`] of [`FSCP_RESOLVE_DEADLINE_MS`] is created at entry and covers both the
///    resolve and the ensure.
/// 3. A failing resolve is caught into a hard-coded `transient_error` bootstrap (never
///    [`restore_failure_result`](crate::restore_failure_result)) and returned as `Ok`.
/// 4. Without a password, the reason is `transient_error` for a transient bootstrap and `no_password`
///    otherwise.
/// 5. `auto_publish_on_mismatch` + `key_mismatch` + material → [`publish_local_key_confirmed`].
/// 6. `registration_pending` + material + a pending operation → [`retry_pending_fscp_operation`].
/// 7. `orphan_local_profile` + material + `authoritative_overwrite` → [`publish_local_key_confirmed`].
/// 8. Anything but `ready` with material stops as `not_ready` (`transient_error` if the status is).
/// 9. `skip_key_backup_upload` stops without a reason.
/// 10. Otherwise [`ensure_key_backup_on_server`] under the same budget, reusing the resolve's reads;
///     an `Uploaded` sets `backup_uploaded`, a `Skipped` carries its reason, and an `Err` becomes a
///     `transient_error` / `upload_error` reason — never an `Err` from the sync.
/// 11. `attempts` counts every retried attempt of the whole sync.
///
/// The publish and retry-pending steps are awaited *outside* any catch (as the TS does), so their
/// failures propagate as [`FscpBootstrapError`]. The ensure's failures are caught and folded into a
/// skip reason.
///
/// This starts the single budget at the sync entry rather than deferring it to the resolve's owner
/// gate (the TS `createDeferredResolveDeadline`): queue time is therefore charged, which only makes
/// the budget stricter, never longer.
///
/// # Errors
///
/// [`FscpBootstrapError`] only from the resolve or from a publish / retry-pending step the TS awaits
/// outside a `try`. Every caught failure — including any ensure failure — is `Ok` with a typed status
/// or reason.
pub async fn sync_fscp_on_login<A, S, Ser, C, Sl, R, O>(
    ports: FscpSyncPorts<'_, A, S, Ser, C, Sl, R, O>,
    options: FscpSyncOnLoginOptions<'_>,
) -> Result<FscpSyncOnLoginResult, FscpBootstrapError<S::Error>>
where
    A: E2eApi,
    S: KeyStorage,
    Ser: OwnerSerializer,
    C: Clock,
    Sl: Sleeper,
    R: Rng,
    O: RetryAttemptObserver,
{
    let FscpSyncPorts {
        api,
        storage,
        serializer,
        clock,
        sleeper,
        rng,
        retry_options,
        observer,
    } = ports;

    // 1. A blank or absent password is "no password" for every flow below.
    let password = options
        .account_password
        .map(str::trim)
        .filter(|password| !password.is_empty());

    // 2. One budget for the whole login sync (see the divergence note in the docs).
    let deadline = FscpDeadline::new(clock, FSCP_RESOLVE_DEADLINE_MS);

    // 11. Count every retried attempt of the whole sync through one adapter.
    let attempts = AttemptCounter::new(observer);

    // 3. Resolve, reusing the caller's ports (storage/clock/serializer/rng) under the shared budget.
    let FscpResolveOutcome { bootstrap, reads } = match resolve_fscp_material_on_device(
        FscpResolvePorts {
            api,
            storage: &mut *storage,
            serializer,
            clock,
            sleeper,
            rng: &mut *rng,
            retry_options,
            observer: &attempts,
        },
        FscpResolveOptions {
            owner_user_uuid: options.owner_user_uuid,
            account_password: password,
            prefer_backup_over_local: options.prefer_backup_over_local,
            force_restore_from_backup_on_login: options.force_restore_from_backup_on_login,
            deadline: Some(deadline),
        },
    )
    .await
    {
        Ok(outcome) => outcome,
        Err(error) => {
            let failure = error.failure_class();
            let bootstrap = FscpBootstrapResult {
                status: FscpBootstrapStatus::TransientError,
                material: None,
                local_pub_key: None,
                server_pub_key: None,
                pending_operation: None,
                failure: Some(failure),
            };
            return Ok(no_upload(
                bootstrap,
                Some(FscpBackupSkipReason::TransientError),
                attempts.attempts(),
            ));
        }
    };
    let mut bootstrap = bootstrap;

    // 4. No password: nothing can be restored or backed up.
    let Some(password) = password else {
        let reason = if bootstrap.status == FscpBootstrapStatus::TransientError {
            FscpBackupSkipReason::TransientError
        } else {
            FscpBackupSkipReason::NoPassword
        };
        return Ok(no_upload(bootstrap, Some(reason), attempts.attempts()));
    };

    // 5. A mismatch may be auto-published when the caller allows it; a failure here propagates.
    if options.auto_publish_on_mismatch
        && bootstrap.status == FscpBootstrapStatus::KeyMismatch
        && let Some(material) = bootstrap.material.take()
    {
        bootstrap =
            publish_local_key_confirmed(api, &mut *storage, options.owner_user_uuid, material)
                .await?;
    }

    // 6. A pending registration retries whichever step previously failed; a failure propagates.
    // A pending *device identity* is never retried here: it has no epoch material to publish, and
    // the target-side recovery owns its next step.
    if bootstrap.status == FscpBootstrapStatus::RegistrationPending {
        match (bootstrap.material.take(), bootstrap.pending_operation) {
            (Some(material), Some(pending_operation))
                if material.pending_device_epoch().is_none() =>
            {
                bootstrap = retry_pending_fscp_operation(
                    api,
                    &mut *storage,
                    options.owner_user_uuid,
                    material,
                    pending_operation,
                )
                .await?;
            }
            (material, _) => bootstrap.material = material,
        }
    }

    // 7. An orphan profile is published once the password is authoritative; a failure propagates.
    if bootstrap.status == FscpBootstrapStatus::OrphanLocalProfile
        && options.authoritative_overwrite
        && let Some(material) = bootstrap.material.take()
    {
        bootstrap =
            publish_local_key_confirmed(api, &mut *storage, options.owner_user_uuid, material)
                .await?;
    }

    // 8. Only a ready bootstrap with material can be backed up.
    if bootstrap.status != FscpBootstrapStatus::Ready || bootstrap.material.is_none() {
        let reason = if bootstrap.status == FscpBootstrapStatus::TransientError {
            FscpBackupSkipReason::TransientError
        } else {
            FscpBackupSkipReason::NotReady
        };
        return Ok(no_upload(bootstrap, Some(reason), attempts.attempts()));
    }

    // 9. Mobile restore-only logins never push the backup.
    if options.skip_key_backup_upload {
        return Ok(no_upload(bootstrap, None, attempts.attempts()));
    }

    // 10. Upload/heal under the same budget, reusing the resolve's reads. The material is moved out
    // and put back so the returned bootstrap stays complete (the TS keeps it too).
    let Some(material) = bootstrap.material.take() else {
        // Unreachable after step 8; keep the status contract instead of panicking.
        return Ok(no_upload(
            bootstrap,
            Some(FscpBackupSkipReason::NotReady),
            attempts.attempts(),
        ));
    };
    let outcome = ensure_key_backup_on_server(
        FscpEnsurePorts {
            api,
            sleeper,
            rng: &mut *rng,
            retry_options,
            observer: &attempts,
        },
        FscpEnsureOptions {
            owner_user_uuid: options.owner_user_uuid,
            account_password: password,
            material: &material,
            authoritative_overwrite: options.authoritative_overwrite,
            known_e2e_state: reads.e2e_state.as_ref(),
            known_backup: reads.backup.as_ref(),
        },
        deadline,
    )
    .await;
    bootstrap.material = Some(material);

    match outcome {
        Ok(FscpEnsureOutcome::Uploaded) => Ok(FscpSyncOnLoginResult {
            bootstrap,
            backup_uploaded: true,
            backup_skipped_reason: None,
            failure: None,
            attempts: attempts.attempts(),
        }),
        Ok(FscpEnsureOutcome::Skipped(reason)) => {
            Ok(no_upload(bootstrap, Some(reason), attempts.attempts()))
        }
        Err(error) => {
            let failure = error.failure_class();
            let reason = if failure == FscpTransportFailureClass::Transient {
                FscpBackupSkipReason::TransientError
            } else {
                FscpBackupSkipReason::UploadError
            };
            Ok(FscpSyncOnLoginResult {
                bootstrap,
                backup_uploaded: false,
                backup_skipped_reason: Some(reason),
                failure: Some(failure),
                attempts: attempts.attempts(),
            })
        }
    }
}

/// Build the "nothing uploaded" result — the bootstrap plus why no write happened.
fn no_upload(
    bootstrap: FscpBootstrapResult,
    reason: Option<FscpBackupSkipReason>,
    attempts: u32,
) -> FscpSyncOnLoginResult {
    let failure = bootstrap.failure;
    FscpSyncOnLoginResult {
        bootstrap,
        backup_uploaded: false,
        backup_skipped_reason: reason,
        failure,
        attempts,
    }
}

/// Counts every `on_attempt_started` across the whole sync and forwards to the caller's observer.
///
/// The TS counts attempts with a closure (`attempts += 1`); this adapter reproduces that for the
/// caller's `RetryAttemptObserver` so `sync_fscp_on_login` can report a single total for the resolve
/// and the ensure together.
struct AttemptCounter<'a, O> {
    inner: &'a O,
    count: Cell<u32>,
}

impl<'a, O> AttemptCounter<'a, O> {
    fn new(inner: &'a O) -> Self {
        Self {
            inner,
            count: Cell::new(0),
        }
    }

    fn attempts(&self) -> u32 {
        self.count.get()
    }
}

impl<O: RetryAttemptObserver> RetryAttemptObserver for AttemptCounter<'_, O> {
    fn on_attempt_started(&self, attempt: u32) {
        self.count.set(self.count.get().saturating_add(1));
        self.inner.on_attempt_started(attempt);
    }

    fn on_attempt_failed(&self, attempt: u32, failure: FscpTransportFailureClass) {
        self.inner.on_attempt_failed(attempt, failure);
    }
}
