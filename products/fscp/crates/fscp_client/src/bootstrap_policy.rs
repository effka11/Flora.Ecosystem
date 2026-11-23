//! FSCP bootstrap policy — the I/O-free half of `products/fscp/ts/src/bootstrap.ts`.
//!
//! Scope boundary. The TS orchestrator mixes four kinds of work: (1) product policy
//! expressed as pure functions over already-read data, (2) reads of the server
//! (`apiGetE2EState`, `apiTryGetUserE2ePublicKey`, `apiGetKeyBackup`), (3) writes
//! (`apiPutMyE2ePublicKey`, backup upload) and storage (`FscpKeyStorageAdapter`), and
//! (4) transport reliability (retry, shared deadline, owner-scoped resolve mutex). Only
//! (1) is in scope here. `resolveFscpMaterialOnDevice`, `syncFscpOnLogin`,
//! `retryPendingFscpOperation`, `publishAgreementPublicKey`, `syncFscpDeviceUuid`,
//! `restoreFromPasswordBackup`, `finalizeWithServerPubkey` and `finalizeRestoredMaterial`
//! stay with the transport layer (`flora-client`, Stage 2A/P3): they own I/O, retries and
//! timers, which this crate must not have (`tools/check_fscp_purity.mjs`).
//!
//! Ported 1:1: the status/pending/failure vocabulary, the bootstrap result shape, and the
//! pure policy helpers `agreementPubkeysEqual`, `decodeAgreementPublicKeyBytes`,
//! `canDecryptFscp`, `canSendFscp`, `accountRequiresKeyRestore`, `hasDecryptMaterial`
//! and `shouldPreferBackupOverLocal`.
//!
//! Invariants kept from the TS header: identity creation only through
//! [`create_initial_fscp_identity`](crate::create_initial_fscp_identity); persist ≠ publish ≠
//! syncDeviceUuid; `can_decrypt_fscp` / `can_send_fscp` are product policy, not crypto
//! limits; an orphan local profile is never auto-published without user confirmation; on
//! `key_mismatch` the account backup may only be restored when its public key equals the
//! server's.

use std::fmt;

use base64::Engine as _;
use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

use fscp_crypto::x25519::X25519_PUBLIC_KEY_BYTES;

use crate::local_material::{FscpLocalMaterial, derive_agreement_public_key_bytes};

/// `MsgE2EState.state` sentinel meaning "this account has no E2E state on the server yet".
pub const E2E_STATE_NOT_INITIALIZED: &str = "not_initialized";

/// Terminal or actionable state of one bootstrap resolve attempt.
///
/// Byte-for-byte parity with the `FscpBootstrapStatus` union in the TS SoT; the strings are
/// frozen by `documents/security/e2e_security.md` §«Статусы и классы отказа».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum FscpBootstrapStatus {
    /// Local material agrees with the server (or was restored successfully).
    Ready,
    /// No E2E state anywhere: a new identity may be created.
    NotInitialized,
    /// The account has E2E state but this device has neither material nor a password.
    NeedsRestore,
    /// Only AEAD authentication of the backup failed — the one case that justifies asking
    /// for the password again.
    WrongPassword,
    /// `GET key-backup` answered 404: a restore scenario, not a network retry.
    BackupNotFound,
    /// Local material disagrees with the server-published public key.
    KeyMismatch,
    /// Local material exists but was never published for this account.
    OrphanLocalProfile,
    /// Identity created locally, server publish not yet acknowledged.
    RegistrationPending,
    /// Network/server failure, exhausted deadline, or a permanent restore-environment error.
    ///
    /// Consumers must inspect [`FscpBootstrapResult::failure`] before retrying: `permanent`
    /// (KDF refused parameters, malformed backup) has no dedicated status and must not be
    /// retried automatically.
    TransientError,
}

impl FscpBootstrapStatus {
    /// The frozen status string used by the TS SoT and by telemetry.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::NotInitialized => "not_initialized",
            Self::NeedsRestore => "needs_restore",
            Self::WrongPassword => "wrong_password",
            Self::BackupNotFound => "backup_not_found",
            Self::KeyMismatch => "key_mismatch",
            Self::OrphanLocalProfile => "orphan_local_profile",
            Self::RegistrationPending => "registration_pending",
            Self::TransientError => "transient_error",
        }
    }
}

impl fmt::Display for FscpBootstrapStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Operation still owed to the server after a non-`ready` resolve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum FscpPendingOperation {
    /// The agreement public key was not accepted by the server yet.
    Publish,
    /// The local material has no server-assigned device id yet.
    SyncDeviceUuid,
}

impl FscpPendingOperation {
    /// The frozen operation string used by the TS SoT.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Publish => "publish",
            Self::SyncDeviceUuid => "sync_device_uuid",
        }
    }
}

impl fmt::Display for FscpPendingOperation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How a restore/login-sync failure must be treated by the caller.
///
/// Parity with `FscpTransportFailureClass` in `products/fscp/ts/src/resilience.ts`. The
/// classification function itself (`classifyTransportFailure`) inspects HTTP/network errors
/// and is therefore transport-layer work; this enum is only the vocabulary it produces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum FscpTransportFailureClass {
    /// Network blip, server hiccup or exhausted deadline — retry, never blame the password.
    Transient,
    /// AEAD authentication failed — the only class that justifies asking for a password.
    WrongPassword,
    /// HTTP 404: the resource genuinely does not exist.
    NotFound,
    /// Everything else, including unrecognised failures (conservative: no retry).
    Permanent,
}

impl FscpTransportFailureClass {
    /// The frozen failure-class string used by the TS SoT and by telemetry.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Transient => "transient",
            Self::WrongPassword => "wrong_password",
            Self::NotFound => "not_found",
            Self::Permanent => "permanent",
        }
    }
}

impl fmt::Display for FscpTransportFailureClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Outcome of one bootstrap resolve, as produced by the transport layer.
///
/// Parity with `FscpBootstrapResult`. The TS object omits absent optional keys; here they
/// are `None`. `material` is `Some` whenever working local material exists, including on
/// `transient_error` — the Web shell keeps decrypting with it while the server is briefly
/// unreachable (`documents/security/e2e_security.md` §«Статусы и классы отказа»).
///
/// Not `Clone`: [`FscpLocalMaterial`] owns zeroizing private keys and is deliberately not
/// copyable. Not `PartialEq` for the same reason.
#[derive(Debug)]
pub struct FscpBootstrapResult {
    /// Terminal status of the resolve.
    pub status: FscpBootstrapStatus,
    /// Local material, if any survived the attempt.
    pub material: Option<FscpLocalMaterial>,
    /// base64url agreement public key derived from `material` (`localPubKey`).
    pub local_pub_key: Option<String>,
    /// Agreement public key published by the server (`serverPubKey`).
    pub server_pub_key: Option<String>,
    /// Operation still owed to the server.
    pub pending_operation: Option<FscpPendingOperation>,
    /// Failure class, set for `wrong_password` / `backup_not_found` / `transient_error`.
    pub failure: Option<FscpTransportFailureClass>,
}

/// Error of [`decode_agreement_public_key_bytes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum AgreementPublicKeyError {
    /// The decoded key is not exactly [`X25519_PUBLIC_KEY_BYTES`] long.
    #[error("FSCP: agreement public key must be 32 bytes.")]
    WrongLength,
    /// The input is not base64 (neither alphabet decodes to whole bytes).
    #[error("FSCP: agreement public key is not valid base64.")]
    NotBase64,
}

/// Decoder for `fromBase64Flexible`: standard *and* URL-safe alphabets, padding optional.
///
/// `Indifferent` padding keeps both `"…"` and `"…=="` valid, and trailing-bit leniency
/// matches `atob`, which ignores the unused low bits of the last symbol. Whitespace inside
/// the value is still rejected: no wire producer emits it, and accepting it would let two
/// different encodings decode to the same key.
const FLEXIBLE_BASE64: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

/// `agreementPubkeysEqual`: 32-byte X25519 public keys are equal.
///
/// Both sides must be exactly [`X25519_PUBLIC_KEY_BYTES`]; any other length is `false`
/// rather than a panic. The comparison itself is constant-time: a caller may be comparing a
/// server-supplied key against local material, and an early exit would leak how many leading
/// bytes match.
#[must_use]
pub fn agreement_pubkeys_equal(a: &[u8], b: &[u8]) -> bool {
    if a.len() != X25519_PUBLIC_KEY_BYTES || b.len() != X25519_PUBLIC_KEY_BYTES {
        return false;
    }
    bool::from(a.ct_eq(b))
}

/// `decodeAgreementPublicKeyBytes`: base64 (URL-safe or standard, padded or not) → 32 bytes.
///
/// # Errors
///
/// [`AgreementPublicKeyError::NotBase64`] when the value does not decode, and
/// [`AgreementPublicKeyError::WrongLength`] when it decodes to anything other than a 32-byte
/// X25519 public key.
pub fn decode_agreement_public_key_bytes(
    encoded: &str,
) -> Result<[u8; X25519_PUBLIC_KEY_BYTES], AgreementPublicKeyError> {
    let trimmed = encoded.trim();
    // `atob` treats both alphabets alike; normalise URL-safe input onto the standard one.
    let normalized: String = trimmed
        .chars()
        .map(|ch| match ch {
            '-' => '+',
            '_' => '/',
            other => other,
        })
        .collect();

    let bytes = FLEXIBLE_BASE64
        .decode(normalized.as_bytes())
        .map_err(|_| AgreementPublicKeyError::NotBase64)?;

    <[u8; X25519_PUBLIC_KEY_BYTES]>::try_from(bytes.as_slice())
        .map_err(|_| AgreementPublicKeyError::WrongLength)
}

/// `canDecryptFscp`: block decryption until the publish/sync state is `ready`.
///
/// SECURITY/UX: the check is product policy (the local key may exist while its public half
/// is not yet published), never a crypto limit.
#[must_use]
pub fn can_decrypt_fscp(result: &FscpBootstrapResult) -> bool {
    result.status == FscpBootstrapStatus::Ready && result.material.is_some()
}

/// `canSendFscp`: sending has exactly the same gate as decrypting.
#[must_use]
pub fn can_send_fscp(result: &FscpBootstrapResult) -> bool {
    can_decrypt_fscp(result)
}

/// Inputs of [`account_requires_key_restore`] — parity with the TS object parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountRequiresKeyRestoreParams<'a> {
    /// The server already publishes an agreement public key for this account.
    pub has_server_pub_key: bool,
    /// `MsgE2EState.state`, compared against [`E2E_STATE_NOT_INITIALIZED`].
    pub e2e_state: &'a str,
    /// A key backup exists on the server (`state != "missing"`).
    pub has_key_backup: bool,
}

/// `accountRequiresKeyRestore`: the account already has E2E on the server, so a new identity
/// must never be created automatically.
///
/// Any server-side evidence — a published public key, a non-`not_initialized` messaging
/// state, or a key backup — forces restore. Only a completely fresh account may create one.
#[must_use]
pub fn account_requires_key_restore(params: AccountRequiresKeyRestoreParams<'_>) -> bool {
    if params.has_server_pub_key {
        return true;
    }
    if params.e2e_state != E2E_STATE_NOT_INITIALIZED {
        return true;
    }
    params.has_key_backup
}

/// `hasDecryptMaterial`: diagnostics and future recovery tooling only — not the production
/// UI gate (that is [`can_decrypt_fscp`]).
#[must_use]
pub fn has_decrypt_material(result: &FscpBootstrapResult) -> bool {
    result.material.is_some()
}

/// `shouldPreferBackupOverLocal`: when the backup and the server agree but the local keys do
/// not, the mobile path should adopt the restored material instead of republishing local.
///
/// Both public keys are derived from private material, never read from the caller. The answer
/// is `false` when the two materials are the same keys — there is nothing to prefer — and
/// `true` when no server key is known (local material is then untrusted by definition).
/// With a server key, exactly one of the two must match it; a server key that matches
/// neither (e.g. the account rotated on another device) yields `false` so the caller keeps
/// the current local material rather than clobbering it.
///
/// # Errors
///
/// [`AgreementPublicKeyError`] when the supplied server key is not a 32-byte base64 value;
/// comparing against a key that cannot be parsed would silently pick a side.
pub fn should_prefer_backup_over_local(
    local: &FscpLocalMaterial,
    restored: &FscpLocalMaterial,
    server_public_key: Option<&str>,
) -> Result<bool, AgreementPublicKeyError> {
    let local_public = derive_agreement_public_key_bytes(local);
    let restored_public = derive_agreement_public_key_bytes(restored);
    if agreement_pubkeys_equal(&local_public, &restored_public) {
        return Ok(false);
    }

    let Some(server_key) = server_public_key
        .map(str::trim)
        .filter(|key| !key.is_empty())
    else {
        return Ok(true);
    };

    let server_public = decode_agreement_public_key_bytes(server_key)?;
    let local_matches_server = agreement_pubkeys_equal(&local_public, &server_public);
    let restored_matches_server = agreement_pubkeys_equal(&restored_public, &server_public);

    Ok(local_matches_server != restored_matches_server)
}
