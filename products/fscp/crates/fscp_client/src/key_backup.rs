//! Password and recovery key backups — byte parity with
//! `products/fscp/ts/src/key_backup.ts`.
//!
//! A backup wraps the full epoch-aware E2E material (`UserE2EKeyBackup` in
//! `documents/security/e2e_security.md`) in a single Argon2id →
//! XChaCha20-Poly1305 envelope. Two properties are load-bearing and therefore
//! mirrored exactly:
//!
//! - the AEAD additional data is a `" | "`-joined **string** line (the React
//!   Native client feeds the same bytes as libsodium AAD), binding user, revision,
//!   backup key id, primary epoch, epoch-set revision, epoch-set hash and KDF salt;
//! - the outer `epochSetHashBase64Url` is a commitment over the plaintext epoch
//!   set, verified *after* the AEAD opens. AEAD success only proves the password
//!   matched; a plaintext that no longer matches the commitment is structural
//!   damage ([`FscpBackupErrorKind::Malformed`]), never evidence about the
//!   password.
//!
//! Everything ambient in the TS SoT is injected here: `rng` is a
//! [`SecureRandom`], ids/revisions come from the caller as plain strings, and no
//! clock is read.
//!
//! Deferred to later plan parts (not implemented here): the local-material
//! bootstrap helpers `bootstrapPlaintextFromLocalMaterial` /
//! `restoreLocalMaterialFromBackupPlaintext` belong to the bootstrap flow
//! (P2-F2c3), and the device-recovery / d2d surfaces belong to P2-F2c2.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use fscp_crypto::aead::{
    AeadKey, AeadNonce, XCHACHA20_POLY1305_KEY_BYTES, XCHACHA20_POLY1305_NONCE_BYTES,
    decrypt as aead_decrypt, encrypt as aead_encrypt,
};
use fscp_crypto::base64url;
use fscp_crypto::pwhash::{PWHASH_ALG_ARGON2ID13, PWHASH_SALT_BYTES, crypto_pwhash};
use fscp_crypto::random::{SecureRandom, random_bytes};

use crate::envelope::FscpAead;
use crate::notification_preview::is_js_trim_whitespace;
use crate::resilience::{FscpBackupError, FscpBackupErrorKind};

// ── Frozen constants ─────────────────────────────────────────────────────────

/// Version of the key-backup and recovery-backup payload (`version: 1`).
pub const KEY_BACKUP_VERSION: u8 = 1;
/// AAD domain of the password backup.
pub const KEY_BACKUP_AAD_DOMAIN_V1: &str = "flora.messaging.key-backup.v1";
/// AAD domain of the recovery backup.
pub const RECOVERY_BACKUP_AAD_DOMAIN_V1: &str = "flora.messaging.recovery-backup.v1";
/// `kdf.name` of every FSCP backup (Argon2id13 through libsodium `crypto_pwhash`).
pub const KEY_BACKUP_KDF_NAME: &str = "argon2id";
/// `aead.name` of every FSCP backup body.
pub const KEY_BACKUP_AEAD_NAME: &str = "xchacha20-poly1305";
/// Default Argon2id memory cost of a backup, in KiB (`65536`).
pub const KEY_BACKUP_KDF_MEMORY_KIB: u64 = 65_536;
/// Default Argon2id pass count of a password backup.
pub const KEY_BACKUP_KDF_ITERATIONS: u64 = 3;
/// Default Argon2id pass count of a recovery backup (stricter than a password).
pub const RECOVERY_BACKUP_KDF_ITERATIONS: u64 = 4;
/// Upper bound of `kdf.memoryKiB` accepted from a backup record (256 MiB).
pub const KEY_BACKUP_KDF_MAX_MEMORY_KIB: u64 = 262_144;
/// Upper bound of `kdf.iterations` accepted from a backup record.
pub const KEY_BACKUP_KDF_MAX_ITERATIONS: u64 = 16;
/// Minimum Argon2id memory cost of a new v1 backup, in KiB: an entry point exposed to untrusted
/// overrides must not drop a freshly sealed backup below the production floor.
pub const KEY_BACKUP_KDF_MIN_MEMORY_KIB: u64 = KEY_BACKUP_KDF_MEMORY_KIB;
/// Minimum Argon2id pass count of a new v1 password backup.
pub const KEY_BACKUP_KDF_MIN_ITERATIONS: u64 = KEY_BACKUP_KDF_ITERATIONS;
/// Minimum Argon2id pass count of a new v1 recovery backup.
pub const KEY_BACKUP_KDF_MIN_RECOVERY_ITERATIONS: u64 = RECOVERY_BACKUP_KDF_ITERATIONS;
/// Default `wordlist.id` of a recovery backup, shared with the wordlist module.
pub const RECOVERY_BACKUP_WORDLIST_ID: &str = crate::recovery_wordlist_en_v1::RECOVERY_WORDLIST_ID;
/// Default `wordlist.wordsCount` of a recovery backup, shared with the wordlist module.
pub const RECOVERY_BACKUP_WORDS_COUNT: u64 =
    crate::recovery_wordlist_en_v1::RECOVERY_WORDS_COUNT as u64;

/// `Некорректный payload` — prefix every parse rejection carries, so consumers
/// that still classify the TS way keep matching.
const MALFORMED_PAYLOAD: &str = "Некорректный payload key-backup.";
const MALFORMED_PAYLOAD_NO_KDF: &str = "Некорректный payload key-backup: отсутствуют kdf/aead.";
const MALFORMED_PAYLOAD_INCOMPLETE: &str = "Некорректный payload key-backup: неполные поля.";
const MALFORMED_PRIMARY_EPOCH: &str =
    "Резервная копия повреждена: primaryKeyEpochId не совпадает с plaintext.";
const MALFORMED_NO_EPOCHS: &str =
    "Резервная копия повреждена: keyEpochs отсутствует или не массив.";
const MALFORMED_EPOCH_ENTRY: &str =
    "Резервная копия повреждена: keyEpochs содержит некорректный элемент.";
const MALFORMED_HASH: &str = "Резервная копия повреждена: epochSetHash не совпадает с plaintext.";
const MALFORMED_PLAINTEXT_JSON: &str =
    "Расшифрованные данные резервной копии повреждены: не JSON key-backup.";
const AUTH_FAILED_KEY_BACKUP: &str = "Неверный пароль или повреждённые данные резервной копии.";
const AUTH_FAILED_RECOVERY: &str = "Неверная фраза восстановления или повреждённые данные.";

// ── Models (exact camelCase JSON shape and field order) ──────────────────────

/// `status` of a key epoch in the backup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyEpochStatus {
    /// The epoch messages are currently sealed with.
    Active,
    /// The epoch cannot be opened until it is recovered.
    Locked,
    /// The epoch was restored from a backup.
    Recovered,
    /// The epoch is kept for history only.
    Retired,
}

/// One conversation key (and ratchet state) inside an epoch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationKeyBackup {
    pub conversation_uuid: String,
    pub conversation_key_base64_url: String,
    pub ratchet_state_base64_url: String,
}

/// One epoch of E2E material inside the encrypted plaintext.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyEpochBackupEntry {
    pub key_epoch_id: String,
    pub status: KeyEpochStatus,
    pub root_key_base64_url: String,
    pub epoch_account_identity_private_key_base64_url: String,
    pub epoch_account_identity_public_key_base64_url: String,
    pub conversation_key_backups: Vec<ConversationKeyBackup>,
}

/// The encrypted plaintext of a backup (`KeyBackupPlaintext`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyBackupPlaintext {
    pub primary_key_epoch_id: String,
    pub key_epochs: Vec<KeyEpochBackupEntry>,
}

/// Argon2id parameters carried by a backup payload (`KdfParamsOut`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KdfParams {
    pub name: String,
    /// `memoryKiB` — the acronym keeps its capital `B`, which `camelCase` would flatten.
    #[serde(rename = "memoryKiB")]
    pub memory_kib: u64,
    pub iterations: u64,
    pub parallelism: u64,
    pub salt_base64_url: String,
}

/// `UserE2EKeyBackup` payload — the TS `KeyBackupPayloadOut`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyBackupPayload {
    pub version: u8,
    pub backup_revision: u64,
    pub backup_key_id: String,
    pub user_uuid: String,
    pub primary_key_epoch_id: String,
    pub epoch_set_revision: u64,
    pub epoch_set_hash_base64_url: String,
    pub kdf: KdfParams,
    pub aead: FscpAead,
    pub ciphertext_base64_url: String,
}

/// `wordlist` of a recovery backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryWordlist {
    pub id: String,
    pub words_count: u64,
}

/// `UserE2ERecoveryBackup` payload — the TS `RecoveryBackupPayloadOut`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryBackupPayload {
    pub version: u8,
    pub recovery_revision: u64,
    pub recovery_key_id: String,
    pub user_uuid: String,
    pub primary_key_epoch_id: String,
    pub epoch_set_revision: u64,
    pub epoch_set_hash_base64_url: String,
    pub wordlist: RecoveryWordlist,
    pub kdf: KdfParams,
    pub aead: FscpAead,
    pub ciphertext_base64_url: String,
}

/// Readability of a server key backup (`FscpBackupState`).
///
/// `missing` is assigned by whoever performs the `GET` (HTTP 404), never by
/// [`classify_key_backup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FscpBackupState {
    /// Opens cleanly with the supplied password.
    Healthy,
    /// No backup exists on the server.
    Missing,
    /// AEAD authentication failed: wrong password or corrupted ciphertext, which
    /// are cryptographically indistinguishable.
    Unreadable,
    /// Structural damage — must never be silently overwritten.
    Malformed,
    /// Argon2id could not run on this device; says nothing about the backup.
    KdfFailed,
}

impl FscpBackupState {
    /// The frozen state string of the TS SoT.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Missing => "missing",
            Self::Unreadable => "unreadable",
            Self::Malformed => "malformed",
            Self::KdfFailed => "kdf_failed",
        }
    }
}

/// Result of [`classify_key_backup`] (`KeyBackupClassification`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeyBackupClassification {
    /// Decrypted and integrity-checked.
    Healthy {
        /// The parsed payload the plaintext was opened from.
        payload: Box<KeyBackupPayload>,
        /// The authenticated plaintext.
        plaintext: KeyBackupPlaintext,
    },
    /// Structural damage, with the SoT's reason text.
    Malformed {
        /// Reason text (same as the thrown error's message).
        reason: String,
    },
    /// Argon2id refused to run on this device.
    KdfFailed,
    /// Wrong password or corrupted ciphertext.
    Unreadable,
}

// ── Errors ───────────────────────────────────────────────────────────────────

/// Failure building a backup payload.
#[derive(Debug, thiserror::Error)]
pub enum KeyBackupBuildError {
    /// A crypto primitive refused the input (entropy source, key material,
    /// Argon2id parameters, AEAD encryption).
    #[error("key backup: crypto primitive failed: {0}")]
    Crypto(#[from] fscp_crypto::CryptoError),
    /// The plaintext could not be serialized.
    #[error("key backup: serialization failed: {0}")]
    Serialize(#[from] serde_json::Error),
}

/// Argon2id cost overrides of [`create_key_backup`] / [`create_recovery_backup`].
///
/// The create functions pass an override straight to Argon2id so test vectors can run at the
/// libsodium minimum; an entry point that accepts overrides from callers must enforce the
/// production floor ([`KEY_BACKUP_KDF_MIN_MEMORY_KIB`], [`KEY_BACKUP_KDF_MIN_ITERATIONS`],
/// [`KEY_BACKUP_KDF_MIN_RECOVERY_ITERATIONS`]) before building a backup.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KdfOverrides {
    /// Memory cost in KiB; defaults to [`KEY_BACKUP_KDF_MEMORY_KIB`].
    pub memory_kib: Option<u64>,
    /// Pass count; defaults to [`KEY_BACKUP_KDF_ITERATIONS`] or
    /// [`RECOVERY_BACKUP_KDF_ITERATIONS`].
    pub iterations: Option<u64>,
}

/// Inputs of [`create_key_backup`].
#[derive(Debug, Clone)]
pub struct CreateKeyBackupParams<'a> {
    pub user_uuid: &'a str,
    pub password: &'a str,
    pub plaintext: &'a KeyBackupPlaintext,
    pub backup_revision: u64,
    pub epoch_set_revision: u64,
    pub backup_key_id: &'a str,
    pub kdf: Option<KdfOverrides>,
}

/// Inputs of [`create_recovery_backup`].
#[derive(Debug, Clone)]
pub struct CreateRecoveryBackupParams<'a> {
    pub user_uuid: &'a str,
    /// Recovery phrase; trimmed like `recoveryPhrase.trim()` in the SoT.
    pub recovery_phrase: &'a str,
    pub plaintext: &'a KeyBackupPlaintext,
    pub recovery_revision: u64,
    pub epoch_set_revision: u64,
    pub recovery_key_id: &'a str,
    /// `wordlist.id`; defaults to [`RECOVERY_BACKUP_WORDLIST_ID`].
    pub wordlist_id: Option<&'a str>,
    /// `wordlist.wordsCount`; defaults to [`RECOVERY_BACKUP_WORDS_COUNT`].
    pub words_count: Option<u64>,
    pub kdf: Option<KdfOverrides>,
}

// ── AAD lines ────────────────────────────────────────────────────────────────

/// Fields of the key-backup AAD line, in the order the SoT joins them.
#[derive(Debug, Clone, Copy)]
pub struct KeyBackupAadFields<'a> {
    pub user_uuid: &'a str,
    pub backup_revision: u64,
    pub backup_key_id: &'a str,
    pub primary_key_epoch_id: &'a str,
    pub epoch_set_revision: u64,
    pub epoch_set_hash_base64_url: &'a str,
    pub kdf_salt_base64_url: &'a str,
}

/// Fields of the recovery-backup AAD line, in the order the SoT joins them.
///
/// The wordlist is intentionally absent: the TS SoT does not bind it.
#[derive(Debug, Clone, Copy)]
pub struct RecoveryAadFields<'a> {
    pub user_uuid: &'a str,
    pub recovery_revision: u64,
    pub recovery_key_id: &'a str,
    pub primary_key_epoch_id: &'a str,
    pub epoch_set_revision: u64,
    pub epoch_set_hash_base64_url: &'a str,
    pub kdf_salt_base64_url: &'a str,
}

/// `buildKeyBackupAad`: the `" | "`-joined string fed to XChaCha20-Poly1305 as AAD.
#[must_use]
pub fn build_key_backup_aad(fields: &KeyBackupAadFields<'_>) -> String {
    [
        KEY_BACKUP_AAD_DOMAIN_V1.to_string(),
        fields.user_uuid.to_string(),
        fields.backup_revision.to_string(),
        fields.backup_key_id.to_string(),
        fields.primary_key_epoch_id.to_string(),
        fields.epoch_set_revision.to_string(),
        fields.epoch_set_hash_base64_url.to_string(),
        fields.kdf_salt_base64_url.to_string(),
    ]
    .join(" | ")
}

/// `buildRecoveryAad`: the `" | "`-joined string fed to XChaCha20-Poly1305 as AAD.
#[must_use]
pub fn build_recovery_aad(fields: &RecoveryAadFields<'_>) -> String {
    [
        RECOVERY_BACKUP_AAD_DOMAIN_V1.to_string(),
        fields.user_uuid.to_string(),
        fields.recovery_revision.to_string(),
        fields.recovery_key_id.to_string(),
        fields.primary_key_epoch_id.to_string(),
        fields.epoch_set_revision.to_string(),
        fields.epoch_set_hash_base64_url.to_string(),
        fields.kdf_salt_base64_url.to_string(),
    ]
    .join(" | ")
}

// ── Parsing ──────────────────────────────────────────────────────────────────

fn malformed(message: impl Into<String>) -> FscpBackupError {
    FscpBackupError::new(FscpBackupErrorKind::Malformed, message)
}

/// First string value among `keys` (`readStr`): no trimming, empty when absent.
fn read_str<'a>(map: &'a Map<String, Value>, keys: &[&str]) -> &'a str {
    for key in keys {
        if let Some(text) = map.get(*key).and_then(Value::as_str) {
            return text;
        }
    }
    ""
}

/// `readUuidField`: the first string value among `keys`, trimmed.
fn read_id<'a>(map: &'a Map<String, Value>, keys: &[&str]) -> &'a str {
    read_str(map, keys).trim_matches(is_js_trim_whitespace)
}

/// `readNum`: the first non-negative integer among `keys`.
///
/// The TS reader accepts any finite number; a fractional or negative value would
/// only ever reach Argon2id and fail there, so it is treated as absent here.
fn read_number(map: &Map<String, Value>, keys: &[&str]) -> Option<u64> {
    for key in keys {
        if let Some(number) = map.get(*key).and_then(Value::as_u64) {
            return Some(number);
        }
    }
    None
}

/// `o.kdf ?? o.Kdf` followed by `asRecord`.
fn read_record<'a>(map: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Map<String, Value>> {
    for key in keys {
        match map.get(*key) {
            Some(Value::Null) | None => {}
            Some(value) => return value.as_object(),
        }
    }
    None
}

/// `parseKeyBackupPayload`: tolerant camelCase/PascalCase normalisation of the
/// `GET key-backup` response.
///
/// # Errors
///
/// [`FscpBackupErrorKind::Malformed`] when the value is not an object, `kdf`/
/// `aead` are missing or not objects, or any required field is empty. `Display`
/// always contains `Некорректный payload` so string-based consumers keep working.
pub fn parse_key_backup_payload(raw: &Value) -> Result<KeyBackupPayload, FscpBackupError> {
    let Some(o) = raw.as_object() else {
        return Err(malformed(MALFORMED_PAYLOAD));
    };
    let kdf = read_record(o, &["kdf", "Kdf"]).ok_or_else(|| malformed(MALFORMED_PAYLOAD_NO_KDF))?;
    let aead =
        read_record(o, &["aead", "Aead"]).ok_or_else(|| malformed(MALFORMED_PAYLOAD_NO_KDF))?;

    let user_uuid = read_id(o, &["userUuid", "UserUuid"]);
    let backup_key_id = read_id(o, &["backupKeyId", "BackupKeyId"]);
    let primary_key_epoch_id = read_id(o, &["primaryKeyEpochId", "PrimaryKeyEpochId"]);
    let salt_base64_url = read_str(kdf, &["saltBase64Url", "SaltBase64Url"]);
    let nonce_base64_url = read_str(aead, &["nonceBase64Url", "NonceBase64Url"]);
    let ciphertext_base64_url = read_str(o, &["ciphertextBase64Url", "CiphertextBase64Url"]);
    let epoch_set_hash_base64_url =
        read_str(o, &["epochSetHashBase64Url", "EpochSetHashBase64Url"]);

    let backup_revision = read_number(o, &["backupRevision", "BackupRevision"]).unwrap_or(0);
    let epoch_set_revision = read_number(o, &["epochSetRevision", "EpochSetRevision"]).unwrap_or(0);
    let memory_kib = read_number(kdf, &["memoryKiB", "MemoryKiB"]).unwrap_or(0);
    let iterations = read_number(kdf, &["iterations", "Iterations"]).unwrap_or(0);
    let parallelism = read_number(kdf, &["parallelism", "Parallelism"]).unwrap_or(1);

    if user_uuid.is_empty()
        || backup_key_id.is_empty()
        || primary_key_epoch_id.is_empty()
        || salt_base64_url.is_empty()
        || nonce_base64_url.is_empty()
        || ciphertext_base64_url.is_empty()
        || epoch_set_hash_base64_url.is_empty()
    {
        return Err(malformed(MALFORMED_PAYLOAD_INCOMPLETE));
    }

    Ok(KeyBackupPayload {
        // The SoT pins `version` to 1 regardless of what the server sent.
        version: KEY_BACKUP_VERSION,
        backup_revision,
        backup_key_id: backup_key_id.to_string(),
        user_uuid: user_uuid.to_string(),
        primary_key_epoch_id: primary_key_epoch_id.to_string(),
        epoch_set_revision,
        epoch_set_hash_base64_url: epoch_set_hash_base64_url.to_string(),
        kdf: KdfParams {
            name: KEY_BACKUP_KDF_NAME.to_string(),
            memory_kib,
            iterations,
            parallelism,
            salt_base64_url: salt_base64_url.to_string(),
        },
        aead: FscpAead {
            name: KEY_BACKUP_AEAD_NAME.to_string(),
            nonce_base64_url: nonce_base64_url.to_string(),
        },
        ciphertext_base64_url: ciphertext_base64_url.to_string(),
    })
}

/// Parse the decrypted backup plaintext.
///
/// Stricter than the TS cast in two respects, both ending in the same
/// [`FscpBackupErrorKind::Malformed`] answer:
///
/// - `keyEpochs` must be an array, which the SoT only discovers later inside
///   [`assert_epoch_set_integrity`];
/// - every entry must have the frozen shape, so `status` is one of the four
///   statuses instead of an arbitrary string the SoT would happily hash.
///
/// Unknown *extra* keys are still ignored, as the TS cast does.
///
/// # Errors
///
/// [`FscpBackupErrorKind::Malformed`] when the value is not an object, `keyEpochs`
/// is missing or not an array, or an entry does not have the frozen shape.
pub fn parse_key_backup_plaintext(raw: &Value) -> Result<KeyBackupPlaintext, FscpBackupError> {
    let Some(o) = raw.as_object() else {
        return Err(malformed(MALFORMED_PLAINTEXT_JSON));
    };
    let primary_key_epoch_id = read_id(o, &["primaryKeyEpochId"]);
    let Some(epochs) = o.get("keyEpochs") else {
        return Err(malformed(MALFORMED_NO_EPOCHS));
    };
    if !epochs.is_array() {
        return Err(malformed(MALFORMED_NO_EPOCHS));
    }
    let key_epochs: Vec<KeyEpochBackupEntry> =
        serde_json::from_value(epochs.clone()).map_err(|_| malformed(MALFORMED_EPOCH_ENTRY))?;
    Ok(KeyBackupPlaintext {
        primary_key_epoch_id: primary_key_epoch_id.to_string(),
        key_epochs,
    })
}

// ── Epoch-set commitment ─────────────────────────────────────────────────────

/// The three fields the epoch-set hash covers, in `JSON.stringify` order.
#[derive(Serialize)]
struct EpochCommitmentEntry<'a> {
    #[serde(rename = "keyEpochId")]
    key_epoch_id: &'a str,
    #[serde(rename = "status")]
    status: KeyEpochStatus,
    #[serde(rename = "epochAccountIdentityPublicKeyBase64Url")]
    epoch_account_identity_public_key_base64_url: &'a str,
}

/// `computeEpochSetHash`: SHA-256 of the compact, **not** key-sorted JSON array of
/// `{keyEpochId, status, epochAccountIdentityPublicKeyBase64Url}`, base64url
/// without padding.
///
/// # Errors
///
/// [`serde_json::Error`] if the (string-only) commitment array cannot be
/// serialized — structurally impossible, propagated instead of panicking.
pub fn compute_epoch_set_hash(epochs: &[KeyEpochBackupEntry]) -> Result<String, serde_json::Error> {
    let commitment: Vec<EpochCommitmentEntry<'_>> = epochs
        .iter()
        .map(|entry| EpochCommitmentEntry {
            key_epoch_id: &entry.key_epoch_id,
            status: entry.status,
            epoch_account_identity_public_key_base64_url: &entry
                .epoch_account_identity_public_key_base64_url,
        })
        .collect();
    let canonical = serde_json::to_string(&commitment)?;
    Ok(base64url::encode(
        Sha256::digest(canonical.as_bytes()).as_slice(),
    ))
}

/// Length-checked, branch-free byte comparison (`constantTimeEqual`).
pub(crate) fn constant_time_equal(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

/// `assertEpochSetIntegrity`: the post-decrypt commitment check of
/// `documents/security/e2e_security.md` (`UserE2EKeyBackup`).
///
/// AEAD success only proves the password matched `wrapKey` and the AAD; the outer
/// `epochSetHashBase64Url` and `primaryKeyEpochId` must still bind the plaintext.
/// Every mismatch is structural tamper and therefore `malformed` — never
/// `aead_auth_failed`, so no caller mistakes it for a wrong password.
///
/// # Errors
///
/// [`FscpBackupErrorKind::Malformed`] when `primaryKeyEpochId` differs, the epoch
/// set cannot be hashed, or the recomputed hash differs from `expected_hash`.
pub fn assert_epoch_set_integrity(
    plaintext: &KeyBackupPlaintext,
    expected_hash: &str,
    expected_primary_epoch_id: &str,
) -> Result<(), FscpBackupError> {
    if plaintext.primary_key_epoch_id != expected_primary_epoch_id {
        return Err(malformed(MALFORMED_PRIMARY_EPOCH));
    }
    let actual_hash = compute_epoch_set_hash(&plaintext.key_epochs)
        .map_err(|error| malformed(format!("{MALFORMED_HASH} ({error})")))?;
    if !constant_time_equal(actual_hash.as_bytes(), expected_hash.as_bytes()) {
        return Err(malformed(MALFORMED_HASH));
    }
    Ok(())
}

// ── Create ───────────────────────────────────────────────────────────────────

fn kdf_parameters(overrides: Option<KdfOverrides>, iterations: u64) -> (u64, u64) {
    let memory_kib = overrides
        .and_then(|overrides| overrides.memory_kib)
        .unwrap_or(KEY_BACKUP_KDF_MEMORY_KIB);
    let iterations = overrides
        .and_then(|overrides| overrides.iterations)
        .unwrap_or(iterations);
    (memory_kib, iterations)
}

/// Derive the 32-byte wrap key from a password (`deriveKeyArgon2id`).
fn derive_wrap_key(
    password: &[u8],
    salt: &[u8],
    memory_kib: u64,
    iterations: u64,
) -> Result<AeadKey, KeyBackupBuildError> {
    let wrap_key = crypto_pwhash(
        XCHACHA20_POLY1305_KEY_BYTES,
        password,
        salt,
        iterations,
        memory_kib.saturating_mul(1024),
        PWHASH_ALG_ARGON2ID13,
    )?;
    Ok(AeadKey::from_slice(&wrap_key)?)
}

/// `createKeyBackup`: Argon2id(password) → XChaCha20-Poly1305 over the plaintext.
///
/// The salt and nonce are drawn from `rng`; the edit does not read an ambient
/// entropy source.
///
/// # Errors
///
/// [`KeyBackupBuildError::Crypto`] for a failing entropy source, out-of-contract
/// KDF parameters or a failing AEAD; [`KeyBackupBuildError::Serialize`] when the
/// plaintext cannot be serialized.
pub fn create_key_backup<R>(
    rng: &mut R,
    params: &CreateKeyBackupParams<'_>,
) -> Result<KeyBackupPayload, KeyBackupBuildError>
where
    R: SecureRandom + ?Sized,
{
    let (memory_kib, iterations) = kdf_parameters(params.kdf, KEY_BACKUP_KDF_ITERATIONS);
    let salt: [u8; PWHASH_SALT_BYTES] = random_bytes(rng)?;
    let wrap_key = derive_wrap_key(params.password.as_bytes(), &salt, memory_kib, iterations)?;
    let epoch_set_hash_base64_url = compute_epoch_set_hash(&params.plaintext.key_epochs)?;
    let nonce: [u8; XCHACHA20_POLY1305_NONCE_BYTES] = random_bytes(rng)?;
    let nonce_base64_url = base64url::encode(&nonce);
    let salt_base64_url = base64url::encode(&salt);
    let aad = build_key_backup_aad(&KeyBackupAadFields {
        user_uuid: params.user_uuid,
        backup_revision: params.backup_revision,
        backup_key_id: params.backup_key_id,
        primary_key_epoch_id: &params.plaintext.primary_key_epoch_id,
        epoch_set_revision: params.epoch_set_revision,
        epoch_set_hash_base64_url: &epoch_set_hash_base64_url,
        kdf_salt_base64_url: &salt_base64_url,
    });
    let plaintext_json = serde_json::to_vec(params.plaintext)?;
    let ciphertext = aead_encrypt(
        &wrap_key,
        &AeadNonce::from_bytes(nonce),
        Some(aad.as_bytes()),
        &plaintext_json,
    )?;

    Ok(KeyBackupPayload {
        version: KEY_BACKUP_VERSION,
        backup_revision: params.backup_revision,
        backup_key_id: params.backup_key_id.to_string(),
        user_uuid: params.user_uuid.to_string(),
        primary_key_epoch_id: params.plaintext.primary_key_epoch_id.clone(),
        epoch_set_revision: params.epoch_set_revision,
        epoch_set_hash_base64_url,
        kdf: KdfParams {
            name: KEY_BACKUP_KDF_NAME.to_string(),
            memory_kib,
            iterations,
            parallelism: 1,
            salt_base64_url,
        },
        aead: FscpAead {
            name: KEY_BACKUP_AEAD_NAME.to_string(),
            nonce_base64_url,
        },
        ciphertext_base64_url: base64url::encode(&ciphertext),
    })
}

/// `createRecoveryBackup`: the same envelope under the recovery phrase, with the
/// stricter default pass count ([`RECOVERY_BACKUP_KDF_ITERATIONS`]).
///
/// # Errors
///
/// [`KeyBackupBuildError::Crypto`] for a failing entropy source, out-of-contract
/// KDF parameters or a failing AEAD; [`KeyBackupBuildError::Serialize`] when the
/// plaintext cannot be serialized.
pub fn create_recovery_backup<R>(
    rng: &mut R,
    params: &CreateRecoveryBackupParams<'_>,
) -> Result<RecoveryBackupPayload, KeyBackupBuildError>
where
    R: SecureRandom + ?Sized,
{
    let (memory_kib, iterations) = kdf_parameters(params.kdf, RECOVERY_BACKUP_KDF_ITERATIONS);
    let phrase = params.recovery_phrase.trim_matches(is_js_trim_whitespace);
    let salt: [u8; PWHASH_SALT_BYTES] = random_bytes(rng)?;
    let wrap_key = derive_wrap_key(phrase.as_bytes(), &salt, memory_kib, iterations)?;
    let epoch_set_hash_base64_url = compute_epoch_set_hash(&params.plaintext.key_epochs)?;
    let nonce: [u8; XCHACHA20_POLY1305_NONCE_BYTES] = random_bytes(rng)?;
    let nonce_base64_url = base64url::encode(&nonce);
    let salt_base64_url = base64url::encode(&salt);
    let aad = build_recovery_aad(&RecoveryAadFields {
        user_uuid: params.user_uuid,
        recovery_revision: params.recovery_revision,
        recovery_key_id: params.recovery_key_id,
        primary_key_epoch_id: &params.plaintext.primary_key_epoch_id,
        epoch_set_revision: params.epoch_set_revision,
        epoch_set_hash_base64_url: &epoch_set_hash_base64_url,
        kdf_salt_base64_url: &salt_base64_url,
    });
    let plaintext_json = serde_json::to_vec(params.plaintext)?;
    let ciphertext = aead_encrypt(
        &wrap_key,
        &AeadNonce::from_bytes(nonce),
        Some(aad.as_bytes()),
        &plaintext_json,
    )?;

    Ok(RecoveryBackupPayload {
        version: KEY_BACKUP_VERSION,
        recovery_revision: params.recovery_revision,
        recovery_key_id: params.recovery_key_id.to_string(),
        user_uuid: params.user_uuid.to_string(),
        primary_key_epoch_id: params.plaintext.primary_key_epoch_id.clone(),
        epoch_set_revision: params.epoch_set_revision,
        epoch_set_hash_base64_url,
        wordlist: RecoveryWordlist {
            id: params
                .wordlist_id
                .unwrap_or(RECOVERY_BACKUP_WORDLIST_ID)
                .to_string(),
            words_count: params.words_count.unwrap_or(RECOVERY_BACKUP_WORDS_COUNT),
        },
        kdf: KdfParams {
            name: KEY_BACKUP_KDF_NAME.to_string(),
            memory_kib,
            iterations,
            parallelism: 1,
            salt_base64_url,
        },
        aead: FscpAead {
            name: KEY_BACKUP_AEAD_NAME.to_string(),
            nonce_base64_url,
        },
        ciphertext_base64_url: base64url::encode(&ciphertext),
    })
}

// ── Decrypt ──────────────────────────────────────────────────────────────────

fn kdf_failure(error: fscp_crypto::CryptoError) -> FscpBackupError {
    FscpBackupError::new(
        FscpBackupErrorKind::KdfFailed,
        format!("KDF резервной копии не выполнен: {error}"),
    )
}

/// One sealed backup body: the parts decryption needs, independent of whether it
/// is a password or a recovery backup.
struct SealedBackup<'a> {
    kdf: &'a KdfParams,
    aad: &'a str,
    nonce_base64_url: &'a str,
    ciphertext_base64_url: &'a str,
    epoch_set_hash_base64_url: &'a str,
    primary_key_epoch_id: &'a str,
    password: &'a [u8],
    auth_failure_message: &'a str,
}

impl SealedBackup<'_> {
    fn open(&self) -> Result<KeyBackupPlaintext, FscpBackupError> {
        let salt = base64url::decode(&self.kdf.salt_base64_url).map_err(kdf_failure)?;
        let wrap_key = crypto_pwhash(
            XCHACHA20_POLY1305_KEY_BYTES,
            self.password,
            &salt,
            self.kdf.iterations,
            self.kdf.memory_kib.saturating_mul(1024),
            PWHASH_ALG_ARGON2ID13,
        )
        .map_err(kdf_failure)?;
        let key = AeadKey::from_slice(&wrap_key).map_err(kdf_failure)?;
        let auth_failed = || {
            FscpBackupError::new(
                FscpBackupErrorKind::AeadAuthFailed,
                self.auth_failure_message,
            )
        };
        let nonce = base64url::decode(self.nonce_base64_url)
            .ok()
            .and_then(|bytes| AeadNonce::from_slice(&bytes).ok())
            .ok_or_else(auth_failed)?;
        let ciphertext =
            base64url::decode(self.ciphertext_base64_url).map_err(|_| auth_failed())?;
        let plain = aead_decrypt(&key, &nonce, Some(self.aad.as_bytes()), &ciphertext)
            .map_err(|_| auth_failed())?;
        // AEAD authenticated, so the password was right — anything broken below is
        // the plaintext itself.
        let value: Value =
            serde_json::from_slice(&plain).map_err(|_| malformed(MALFORMED_PLAINTEXT_JSON))?;
        let plaintext = parse_key_backup_plaintext(&value)?;
        assert_epoch_set_integrity(
            &plaintext,
            self.epoch_set_hash_base64_url,
            self.primary_key_epoch_id,
        )?;
        Ok(plaintext)
    }
}

/// `decryptKeyBackup`: KDF → AEAD → plaintext → epoch-set commitment.
///
/// # Errors
///
/// [`FscpBackupErrorKind::KdfFailed`] when Argon2id cannot run here,
/// [`FscpBackupErrorKind::AeadAuthFailed`] for a wrong password or a corrupted
/// body, and [`FscpBackupErrorKind::Malformed`] for structural damage — including
/// a plaintext that no longer matches `epochSetHashBase64Url` or names another
/// `primaryKeyEpochId`.
pub fn decrypt_key_backup(
    payload: &KeyBackupPayload,
    password: &str,
) -> Result<KeyBackupPlaintext, FscpBackupError> {
    let aad = build_key_backup_aad(&KeyBackupAadFields {
        user_uuid: &payload.user_uuid,
        backup_revision: payload.backup_revision,
        backup_key_id: &payload.backup_key_id,
        primary_key_epoch_id: &payload.primary_key_epoch_id,
        epoch_set_revision: payload.epoch_set_revision,
        epoch_set_hash_base64_url: &payload.epoch_set_hash_base64_url,
        kdf_salt_base64_url: &payload.kdf.salt_base64_url,
    });
    SealedBackup {
        kdf: &payload.kdf,
        aad: &aad,
        nonce_base64_url: &payload.aead.nonce_base64_url,
        ciphertext_base64_url: &payload.ciphertext_base64_url,
        epoch_set_hash_base64_url: &payload.epoch_set_hash_base64_url,
        primary_key_epoch_id: &payload.primary_key_epoch_id,
        password: password.as_bytes(),
        auth_failure_message: AUTH_FAILED_KEY_BACKUP,
    }
    .open()
}

/// `decryptRecoveryBackup`: the recovery-phrase counterpart of
/// [`decrypt_key_backup`], with the phrase trimmed like `recoveryPhrase.trim()`.
///
/// # Errors
///
/// Same taxonomy as [`decrypt_key_backup`].
pub fn decrypt_recovery_backup(
    payload: &RecoveryBackupPayload,
    recovery_phrase: &str,
) -> Result<KeyBackupPlaintext, FscpBackupError> {
    let aad = build_recovery_aad(&RecoveryAadFields {
        user_uuid: &payload.user_uuid,
        recovery_revision: payload.recovery_revision,
        recovery_key_id: &payload.recovery_key_id,
        primary_key_epoch_id: &payload.primary_key_epoch_id,
        epoch_set_revision: payload.epoch_set_revision,
        epoch_set_hash_base64_url: &payload.epoch_set_hash_base64_url,
        kdf_salt_base64_url: &payload.kdf.salt_base64_url,
    });
    let phrase = recovery_phrase.trim_matches(is_js_trim_whitespace);
    SealedBackup {
        kdf: &payload.kdf,
        aad: &aad,
        nonce_base64_url: &payload.aead.nonce_base64_url,
        ciphertext_base64_url: &payload.ciphertext_base64_url,
        epoch_set_hash_base64_url: &payload.epoch_set_hash_base64_url,
        primary_key_epoch_id: &payload.primary_key_epoch_id,
        password: phrase.as_bytes(),
        auth_failure_message: AUTH_FAILED_RECOVERY,
    }
    .open()
}

/// `classifyKeyBackup`: classify a fetched payload without throwing on
/// password/corruption failures.
///
/// `missing` (HTTP 404) is decided by whoever performs the `GET`.
#[must_use]
pub fn classify_key_backup(raw: &Value, password: &str) -> KeyBackupClassification {
    let payload = match parse_key_backup_payload(raw) {
        Ok(payload) => payload,
        Err(error) => {
            return KeyBackupClassification::Malformed {
                reason: error.message().to_string(),
            };
        }
    };
    match decrypt_key_backup(&payload, password) {
        Ok(plaintext) => KeyBackupClassification::Healthy {
            payload: Box::new(payload),
            plaintext,
        },
        Err(error) => match error.kind() {
            FscpBackupErrorKind::KdfFailed => KeyBackupClassification::KdfFailed,
            FscpBackupErrorKind::Malformed => KeyBackupClassification::Malformed {
                reason: error.message().to_string(),
            },
            _ => KeyBackupClassification::Unreadable,
        },
    }
}
