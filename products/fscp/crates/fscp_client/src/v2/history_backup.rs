//! Encrypted history backup v2 client primitives (`fscp_v2.md` §10.5, D73).
//!
//! One opaque, password-sealed record per account: the server stores it and never decrypts it.
//! This module owns the exact client-side byte layout:
//!
//! - the outer record (`HistoryBackupRecordV2`) with its strict JSON shape and canonical size cap;
//! - the §10.5 AAD line (`flora.messaging.history-backup.v2 | ...`);
//! - the deterministic default KDF of a brand-new record (`flora.fscp.v2.history-backup.default-kdf.v1`)
//!   so every device of one account derives the same key before the first upload;
//! - the decrypted plaintext (`{ version, userUuid, primaryKeyEpochId, entries[] }`) with entry
//!   dedup/sort/prune and `wireHashBase64Url = b64u(SHA-256(UTF8(exact wire)))`;
//! - the `FscpMessagePlaintext` normalization port (`normalizeFscpMessagePlaintext`) used by every
//!   client (Kotlin `normalizeFscpMessagePlaintextV2`, TS `@flora/fscp`).
//!
//! Storage, transport, clocks and randomness are owned by the caller.

use std::fmt;

use fscp_core::v2::canonical::canonical_json_v2_bytes;
use fscp_crypto::base64url;
use fscp_crypto::v2::{aead_decrypt_v2, aead_encrypt_v2, derive_backup_key_v2};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

/// AAD domain of the history backup v2 outer record (§10.5).
pub const HISTORY_BACKUP_DOMAIN_V2: &str = "flora.messaging.history-backup.v2";
/// `version` / `historyFormatVersion` of the outer record and of the decrypted plaintext.
pub const HISTORY_BACKUP_FORMAT_VERSION_V2: u64 = 2;
/// Outer record cap in canonical JSON UTF-8 bytes (`FSCP_V2_MAX_HISTORY_BACKUP_BYTES`).
pub const HISTORY_BACKUP_MAX_BYTES_V2: usize = 8 * 1024 * 1024;
/// Decrypted plaintext cap in canonical JSON UTF-8 bytes (`FSCP_V2_MAX_HISTORY_PLAINTEXT_BYTES`).
pub const HISTORY_PLAINTEXT_MAX_BYTES_V2: usize = 4 * 1024 * 1024;
/// `entries` cap of one plaintext (`FSCP_V2_MAX_HISTORY_ENTRIES`).
pub const HISTORY_MAX_ENTRIES_V2: usize = 4096;
/// History KDF bounds (§10.5).
pub const HISTORY_KDF_MIN_MEMORY_KIB_V2: u32 = 65_536;
/// History KDF minimum iterations (§10.5).
pub const HISTORY_KDF_MIN_ITERATIONS_V2: u32 = 3;
/// History KDF maximum memory (§10.5).
pub const HISTORY_KDF_MAX_MEMORY_KIB_V2: u32 = 262_144;
/// History KDF maximum iterations (§10.5).
pub const HISTORY_KDF_MAX_ITERATIONS_V2: u32 = 16;
/// Fixed Argon2id parallelism (§10.5).
pub const HISTORY_KDF_PARALLELISM_V2: u32 = 1;
/// Salt length of the history KDF.
pub const HISTORY_SALT_BYTES_V2: usize = 16;
/// Derived history key length.
pub const HISTORY_KEY_BYTES_V2: usize = 32;
/// XChaCha20-Poly1305 nonce length.
pub const HISTORY_NONCE_BYTES_V2: usize = 24;
/// `kdf.name` of the only allowed KDF.
pub const HISTORY_KDF_NAME_V2: &str = "argon2id";
/// `aead.name` of the only allowed AEAD.
pub const HISTORY_AEAD_NAME_V2: &str = "xchacha20-poly1305";
/// Domain prefix of the deterministic default KDF salt (§10.5).
pub const HISTORY_DEFAULT_KDF_DOMAIN_V2: &str = "flora.fscp.v2.history-backup.default-kdf.v1";

const MAX_SAFE_INTEGER_V2: u64 = 9_007_199_254_740_991;
const MEDIA_STREAM_CHUNK_SIZE_V2: u64 = 65_536;
const MEDIA_IMAGE_CONTENT_TYPE_V2: &str = "image/x-flora-frc-i";
const MEDIA_BINARY_CONTENT_TYPE_V2: &str = "application/octet-stream";

/// Closed failure codes of history-backup sealing/opening/validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryBackupErrorCodeV2 {
    /// The outer record is structurally invalid or not canonical.
    MalformedRecord,
    /// The record/plaintext carries another format version.
    UnsupportedVersion,
    /// The KDF/AEAD block or the key does not match the allowed window.
    KdfNotAllowed,
    /// A canonical size or entry-count cap is exceeded.
    TooLarge,
    /// AEAD authentication failed (wrong key, tampered record, wrong AAD).
    DecryptFailed,
    /// The decrypted plaintext or a plaintext block is malformed.
    MalformedPlaintext,
    /// The entry count or plaintext size cap is exceeded.
    LimitExceeded,
    /// The record/plaintext belongs to another account.
    OwnerMismatch,
    /// The record/plaintext belongs to another primary epoch.
    EpochMismatch,
}

impl HistoryBackupErrorCodeV2 {
    /// Stable wire code, same values as the Android/TS ports.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::MalformedRecord => "malformed_record",
            Self::UnsupportedVersion => "unsupported_version",
            Self::KdfNotAllowed => "kdf_not_allowed",
            Self::TooLarge => "too_large",
            Self::DecryptFailed => "decrypt_failed",
            Self::MalformedPlaintext => "malformed_plaintext",
            Self::LimitExceeded => "limit_exceeded",
            Self::OwnerMismatch => "owner_mismatch",
            Self::EpochMismatch => "epoch_mismatch",
        }
    }
}

/// Closed failure of history-backup sealing/opening/validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryBackupErrorV2 {
    code: HistoryBackupErrorCodeV2,
    message: String,
}

impl HistoryBackupErrorV2 {
    fn new(code: HistoryBackupErrorCodeV2, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    /// Closed error code.
    #[must_use]
    pub fn code(&self) -> HistoryBackupErrorCodeV2 {
        self.code
    }
}

impl fmt::Display for HistoryBackupErrorV2 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code.code(), self.message)
    }
}

impl std::error::Error for HistoryBackupErrorV2 {}

/// `kdf` block of the history backup outer record (strict field names).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryKdfParamsV2 {
    /// Always `argon2id`.
    pub name: String,
    /// Argon2id memory in KiB.
    pub memory_ki_b: u32,
    /// Argon2id iterations.
    pub iterations: u32,
    /// Argon2id parallelism (always 1).
    pub parallelism: u32,
    /// Canonical unpadded base64url of the 16-byte salt.
    pub salt_base64_url: String,
}

/// `aead` block of the history backup outer record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryAeadParamsV2 {
    /// Always `xchacha20-poly1305`.
    pub name: String,
    /// Canonical unpadded base64url of the 24-byte nonce.
    pub nonce_base64_url: String,
}

/// One history entry: the wire identity plus its `FscpMessagePlaintext`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryBackupEntryV2 {
    /// `b64u(SHA-256(UTF8(exact wire)))`.
    pub wire_hash_base64_url: String,
    /// Creation timestamp of the entry (`createdAt`/`clientCreatedAt`).
    pub created_at: String,
    /// Normalized `FscpMessagePlaintext` object.
    pub plaintext: Value,
}

/// Decrypted history backup plaintext (§10.5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryBackupPlaintextV2 {
    /// Always 2.
    pub version: u64,
    /// Lowercase owner user UUID.
    pub user_uuid: String,
    /// Lowercase primary key epoch UUID.
    pub primary_key_epoch_id: String,
    /// Ordered, deduplicated entries.
    pub entries: Vec<HistoryBackupEntryV2>,
}

/// Opaque history backup record stored by the server (§10.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryBackupRecordV2 {
    /// Always 2.
    pub version: u64,
    /// Always 2.
    pub history_format_version: u64,
    /// Revision of the single account record (CAS `stored + 1`).
    pub history_revision: u64,
    /// Id of the history backup key (lowercase UUID).
    pub history_backup_key_id: String,
    /// Lowercase owner user UUID.
    pub user_uuid: String,
    /// Lowercase primary key epoch UUID.
    pub primary_key_epoch_id: String,
    /// Seal KDF parameters.
    pub kdf: HistoryKdfParamsV2,
    /// Seal AEAD parameters.
    pub aead: HistoryAeadParamsV2,
    /// Canonical unpadded base64url of the sealed plaintext.
    pub ciphertext_base64_url: String,
    /// Creation timestamp (preserved across revisions).
    pub created_at: String,
    /// Last write timestamp.
    pub updated_at: String,
}

/// Derived key material cached by a device that proved the account password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryBackupKeyMaterialV2 {
    /// Canonical unpadded base64url of the 32-byte derived key.
    pub key_base64_url: String,
    /// KDF block the key was derived with.
    pub kdf: HistoryKdfParamsV2,
}

impl fmt::Debug for HistoryBackupKeyMaterialV2Debug<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HistoryBackupKeyMaterialV2(<redacted>)")
    }
}

/// Redacting debug helper of [`HistoryBackupKeyMaterialV2`].
pub struct HistoryBackupKeyMaterialV2Debug<'a>(pub &'a HistoryBackupKeyMaterialV2);

/// Opened record: the parsed outer record and its validated plaintext.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenedHistoryBackupV2 {
    /// Parsed outer record.
    pub record: HistoryBackupRecordV2,
    /// Validated decrypted plaintext.
    pub plaintext: HistoryBackupPlaintextV2,
}

/// Input of one [`seal_history_backup_record_v2`] call.
#[derive(Debug, Clone)]
pub struct SealHistoryBackupInputV2<'a> {
    /// Plaintext to seal.
    pub plaintext: &'a HistoryBackupPlaintextV2,
    /// 32-byte history key.
    pub key: &'a [u8; HISTORY_KEY_BYTES_V2],
    /// Revision of this record.
    pub history_revision: u64,
    /// Id of the history backup key.
    pub history_backup_key_id: &'a str,
    /// Creation timestamp.
    pub created_at: &'a str,
    /// Last write timestamp.
    pub updated_at: &'a str,
    /// KDF block the key was derived with.
    pub kdf: &'a HistoryKdfParamsV2,
    /// 24-byte AEAD nonce (host CSPRNG for production, fixed in tests).
    pub nonce: &'a [u8; HISTORY_NONCE_BYTES_V2],
}

fn err(code: HistoryBackupErrorCodeV2, message: &str) -> HistoryBackupErrorV2 {
    HistoryBackupErrorV2::new(code, message)
}

fn is_canonical_lower_uuid(value: &str) -> bool {
    Uuid::parse_str(value).is_ok_and(|parsed| parsed.hyphenated().to_string() == value)
}

fn require_lower_uuid(
    value: &Value,
    field: &str,
    code: HistoryBackupErrorCodeV2,
) -> Result<String, HistoryBackupErrorV2> {
    let Some(text) = value.as_str() else {
        return Err(err(code, &format!("{field} must be a lowercase UUID.")));
    };
    if !is_canonical_lower_uuid(text) {
        return Err(err(code, &format!("{field} must be a lowercase UUID.")));
    }
    Ok(text.to_string())
}

fn require_timestamp(
    value: &Value,
    field: &str,
    code: HistoryBackupErrorCodeV2,
) -> Result<String, HistoryBackupErrorV2> {
    let Some(text) = value.as_str() else {
        return Err(err(
            code,
            &format!("{field} must be a non-empty timestamp string."),
        ));
    };
    if text.is_empty() || text.len() > 64 || text.trim() != text {
        return Err(err(
            code,
            &format!("{field} must be a non-empty timestamp string."),
        ));
    }
    Ok(text.to_string())
}

fn decode_strict_base64url(
    text: &str,
    code: HistoryBackupErrorCodeV2,
    field: &str,
) -> Result<Vec<u8>, HistoryBackupErrorV2> {
    let valid_alphabet = !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !valid_alphabet || text.len() % 4 == 1 {
        return Err(err(code, &format!("{field} must be unpadded base64url.")));
    }
    base64url::decode(text).map_err(|_| err(code, &format!("{field} must be unpadded base64url.")))
}

/// Strict canonical unpadded base64url of exactly `expected_bytes` bytes.
pub fn decode_strict_base64url_exact_v2(
    value: &Value,
    expected_bytes: usize,
    canonical: bool,
) -> Option<Vec<u8>> {
    let text = value.as_str()?;
    if text.is_empty() || text.len() % 4 == 1 {
        return None;
    }
    let bytes = base64url::decode(text).ok()?;
    if bytes.len() != expected_bytes {
        return None;
    }
    if canonical && base64url::encode(&bytes) != text {
        return None;
    }
    Some(bytes)
}

fn canonical_bytes(value: &Value) -> Result<Vec<u8>, HistoryBackupErrorV2> {
    canonical_json_v2_bytes(value).map_err(|_| {
        err(
            HistoryBackupErrorCodeV2::MalformedRecord,
            "value is not canonical-encodable.",
        )
    })
}

fn require_canonical_size(
    value: &Value,
    max_bytes: usize,
    code: HistoryBackupErrorCodeV2,
    what: &str,
) -> Result<usize, HistoryBackupErrorV2> {
    let bytes = canonical_bytes(value)?;
    if bytes.len() > max_bytes {
        return Err(err(code, &format!("{what} exceeds the size limit.")));
    }
    Ok(bytes.len())
}

fn exact_keys(
    obj: &Map<String, Value>,
    expected: &[&str],
    code: HistoryBackupErrorCodeV2,
    what: &str,
) -> Result<(), HistoryBackupErrorV2> {
    let keys = obj.keys().map(String::as_str);
    let mut count = 0_usize;
    for key in keys {
        count += 1;
        if !expected.contains(&key) {
            return Err(err(code, &format!("{what} has unexpected fields.")));
        }
    }
    if count != expected.len() {
        return Err(err(code, &format!("{what} has unexpected fields.")));
    }
    Ok(())
}

fn string_field<'a>(obj: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    obj.get(name).and_then(Value::as_str)
}

/// Validates one `kdf` block against the §10.5 window.
pub fn validate_history_kdf_v2(raw: &Value) -> Result<HistoryKdfParamsV2, HistoryBackupErrorV2> {
    let Some(obj) = raw.as_object() else {
        return Err(err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "kdf must be an object.",
        ));
    };
    exact_keys(
        obj,
        &[
            "name",
            "memoryKiB",
            "iterations",
            "parallelism",
            "saltBase64Url",
        ],
        HistoryBackupErrorCodeV2::KdfNotAllowed,
        "kdf",
    )?;
    if string_field(obj, "name") != Some(HISTORY_KDF_NAME_V2) {
        return Err(err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "kdf.name must be argon2id.",
        ));
    }
    let Some(memory_kib) = obj.get("memoryKiB").and_then(Value::as_u64) else {
        return Err(err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "kdf.memoryKiB is outside the allowed window.",
        ));
    };
    if memory_kib < u64::from(HISTORY_KDF_MIN_MEMORY_KIB_V2)
        || memory_kib > u64::from(HISTORY_KDF_MAX_MEMORY_KIB_V2)
    {
        return Err(err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "kdf.memoryKiB is outside the allowed window.",
        ));
    }
    let Some(iterations) = obj.get("iterations").and_then(Value::as_u64) else {
        return Err(err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "kdf.iterations is outside the allowed window.",
        ));
    };
    if iterations < u64::from(HISTORY_KDF_MIN_ITERATIONS_V2)
        || iterations > u64::from(HISTORY_KDF_MAX_ITERATIONS_V2)
    {
        return Err(err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "kdf.iterations is outside the allowed window.",
        ));
    }
    let Some(parallelism) = obj.get("parallelism").and_then(Value::as_u64) else {
        return Err(err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "kdf.parallelism must be 1.",
        ));
    };
    if parallelism != u64::from(HISTORY_KDF_PARALLELISM_V2) {
        return Err(err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "kdf.parallelism must be 1.",
        ));
    }
    let Some(salt_text) = string_field(obj, "saltBase64Url") else {
        return Err(err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "kdf.saltBase64Url must be 16 bytes.",
        ));
    };
    let salt = decode_strict_base64url(
        salt_text,
        HistoryBackupErrorCodeV2::KdfNotAllowed,
        "kdf.saltBase64Url",
    )?;
    if salt.len() != HISTORY_SALT_BYTES_V2 {
        return Err(err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "kdf.saltBase64Url must be 16 bytes.",
        ));
    }
    if base64url::encode(&salt) != salt_text {
        return Err(err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "kdf.saltBase64Url must be canonical unpadded base64url.",
        ));
    }
    Ok(HistoryKdfParamsV2 {
        name: HISTORY_KDF_NAME_V2.to_string(),
        memory_ki_b: u32::try_from(memory_kib).map_err(|_| {
            err(
                HistoryBackupErrorCodeV2::KdfNotAllowed,
                "kdf.memoryKiB is outside the allowed window.",
            )
        })?,
        iterations: u32::try_from(iterations).map_err(|_| {
            err(
                HistoryBackupErrorCodeV2::KdfNotAllowed,
                "kdf.iterations is outside the allowed window.",
            )
        })?,
        parallelism: u32::try_from(parallelism).map_err(|_| {
            err(
                HistoryBackupErrorCodeV2::KdfNotAllowed,
                "kdf.parallelism must be 1.",
            )
        })?,
        salt_base64_url: salt_text.to_string(),
    })
}

fn validate_aead_v2(raw: &Value) -> Result<HistoryAeadParamsV2, HistoryBackupErrorV2> {
    let Some(obj) = raw.as_object() else {
        return Err(err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "aead must be an object.",
        ));
    };
    exact_keys(
        obj,
        &["name", "nonceBase64Url"],
        HistoryBackupErrorCodeV2::KdfNotAllowed,
        "aead",
    )?;
    if string_field(obj, "name") != Some(HISTORY_AEAD_NAME_V2) {
        return Err(err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "aead.name must be xchacha20-poly1305.",
        ));
    }
    let Some(nonce_text) = string_field(obj, "nonceBase64Url") else {
        return Err(err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "aead.nonceBase64Url must be 24 bytes.",
        ));
    };
    let nonce = decode_strict_base64url(
        nonce_text,
        HistoryBackupErrorCodeV2::KdfNotAllowed,
        "aead.nonceBase64Url",
    )?;
    if nonce.len() != HISTORY_NONCE_BYTES_V2 {
        return Err(err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "aead.nonceBase64Url must be 24 bytes.",
        ));
    }
    if base64url::encode(&nonce) != nonce_text {
        return Err(err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "aead.nonceBase64Url must be canonical unpadded base64url.",
        ));
    }
    Ok(HistoryAeadParamsV2 {
        name: HISTORY_AEAD_NAME_V2.to_string(),
        nonce_base64_url: nonce_text.to_string(),
    })
}

/// AAD line of a history backup v2 record (§10.5).
pub fn build_history_backup_aad_v2(
    user_uuid: &str,
    history_revision: u64,
    history_backup_key_id: &str,
    primary_key_epoch_id: &str,
    kdf: &HistoryKdfParamsV2,
    aead_name: &str,
) -> String {
    [
        HISTORY_BACKUP_DOMAIN_V2.to_string(),
        user_uuid.to_string(),
        history_revision.to_string(),
        history_backup_key_id.to_string(),
        primary_key_epoch_id.to_string(),
        kdf.name.clone(),
        kdf.memory_ki_b.to_string(),
        kdf.iterations.to_string(),
        kdf.parallelism.to_string(),
        kdf.salt_base64_url.clone(),
        aead_name.to_string(),
    ]
    .join(" | ")
}

/// `b64u(SHA-256(UTF8(exact wire)))` — cross-device identity of one message.
pub fn history_wire_hash_v2(wire: &str) -> Result<String, HistoryBackupErrorV2> {
    let trimmed = wire.trim();
    if trimmed.is_empty() {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedPlaintext,
            "wire is empty.",
        ));
    }
    let digest = Sha256::digest(trimmed.as_bytes());
    Ok(base64url::encode(&digest))
}

/// Deterministic default KDF of a brand-new history record (§10.5).
pub fn default_history_backup_kdf_v2(
    owner_user_uuid: &str,
) -> Result<HistoryKdfParamsV2, HistoryBackupErrorV2> {
    let owner = owner_user_uuid.trim().to_ascii_lowercase();
    if !is_canonical_lower_uuid(&owner) {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedRecord,
            "userUuid must be a lowercase UUID.",
        ));
    }
    let input = format!("{HISTORY_DEFAULT_KDF_DOMAIN_V2} | {owner}");
    let digest = Sha256::digest(input.as_bytes());
    Ok(HistoryKdfParamsV2 {
        name: HISTORY_KDF_NAME_V2.to_string(),
        memory_ki_b: HISTORY_KDF_MIN_MEMORY_KIB_V2,
        iterations: HISTORY_KDF_MIN_ITERATIONS_V2,
        parallelism: HISTORY_KDF_PARALLELISM_V2,
        salt_base64_url: base64url::encode(&digest[..HISTORY_SALT_BYTES_V2]),
    })
}

/// Derives the 32-byte history key from the account password and a validated KDF block.
pub fn derive_history_backup_key_v2(
    password: &str,
    kdf: &HistoryKdfParamsV2,
) -> Result<Zeroizing<[u8; HISTORY_KEY_BYTES_V2]>, HistoryBackupErrorV2> {
    if password.is_empty() {
        return Err(err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "account password is required.",
        ));
    }
    let validated = validate_history_kdf_v2(&json!({
        "name": kdf.name,
        "memoryKiB": kdf.memory_ki_b,
        "iterations": kdf.iterations,
        "parallelism": kdf.parallelism,
        "saltBase64Url": kdf.salt_base64_url,
    }))?;
    let salt = decode_strict_base64url(
        &validated.salt_base64_url,
        HistoryBackupErrorCodeV2::KdfNotAllowed,
        "kdf.saltBase64Url",
    )?;
    derive_backup_key_v2(
        password,
        &salt,
        validated.memory_ki_b,
        validated.iterations,
        validated.parallelism,
    )
    .map_err(|_| {
        err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "history key derivation failed.",
        )
    })
}

fn json_string_or_none(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_string)
}

fn json_number_or_none(value: Option<&Value>) -> Option<Value> {
    match value {
        Some(Value::Number(number)) => Some(Value::Number(number.clone())),
        _ => None,
    }
}

fn media_content_type_or(block: &Map<String, Value>, default: &str) -> String {
    string_field(block, "contentType")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(default)
        .to_string()
}

fn normalize_reply_ref(raw: Option<&Value>) -> Option<Value> {
    let obj = raw?.as_object()?;
    let message_uuid = string_field(obj, "messageUuid")?;
    let author_display_name = string_field(obj, "authorDisplayName")?;
    let preview = string_field(obj, "preview")?;
    Some(json!({
        "messageUuid": message_uuid,
        "authorDisplayName": author_display_name,
        "preview": preview,
    }))
}

fn normalize_media_encryption(raw: Option<&Value>) -> Option<Value> {
    let obj = raw?.as_object()?;
    match string_field(obj, "algorithm")? {
        "aes-gcm" => {
            let key = string_field(obj, "keyBase64Url")?;
            let nonce = string_field(obj, "nonceBase64Url")?;
            Some(json!({
                "algorithm": "aes-gcm",
                "keyBase64Url": key,
                "nonceBase64Url": nonce,
            }))
        }
        "xchacha20-poly1305-stream" => {
            if obj.get("version").and_then(Value::as_u64) != Some(2) {
                return None;
            }
            let key = string_field(obj, "keyBase64Url")?;
            let header = string_field(obj, "headerBase64Url")?;
            if obj.get("chunkSize").and_then(Value::as_u64) != Some(MEDIA_STREAM_CHUNK_SIZE_V2) {
                return None;
            }
            let size = obj.get("size").and_then(Value::as_u64)?;
            Some(json!({
                "version": 2,
                "algorithm": "xchacha20-poly1305-stream",
                "keyBase64Url": key,
                "headerBase64Url": header,
                "chunkSize": MEDIA_STREAM_CHUNK_SIZE_V2,
                "size": size,
            }))
        }
        _ => None,
    }
}

/// Port of `normalizeFscpMessagePlaintext` (`products/fscp/ts/src/envelope.ts`).
///
/// Returns the closed `type: "blocks", version: 1` shape used by the history backup; `now_iso`
/// replaces a missing `clientCreatedAt`.
pub fn normalize_fscp_message_plaintext_v2(
    raw: &Value,
    now_iso: &str,
) -> Result<Value, HistoryBackupErrorV2> {
    let Some(obj) = raw.as_object() else {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedPlaintext,
            "plaintext is malformed.",
        ));
    };
    let kind = string_field(obj, "type");
    if kind == Some("text") && string_field(obj, "body").is_some() {
        let reply_to = normalize_reply_ref(obj.get("replyTo"));
        let client_created_at =
            json_string_or_none(obj.get("clientCreatedAt")).unwrap_or_else(|| now_iso.to_string());
        let mut out = Map::new();
        out.insert("type".to_string(), json!("blocks"));
        out.insert("version".to_string(), json!(1));
        out.insert(
            "blocks".to_string(),
            json!([{ "kind": "text", "body": string_field(obj, "body").unwrap_or_default() }]),
        );
        out.insert("clientCreatedAt".to_string(), json!(client_created_at));
        if let Some(reply_to) = reply_to {
            out.insert("replyTo".to_string(), reply_to);
        }
        return Ok(Value::Object(out));
    }
    if kind != Some("blocks") {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedPlaintext,
            "plaintext is malformed.",
        ));
    }
    let Some(raw_blocks) = obj.get("blocks").and_then(Value::as_array) else {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedPlaintext,
            "plaintext is malformed.",
        ));
    };
    let mut blocks: Vec<Value> = Vec::with_capacity(raw_blocks.len());
    for item in raw_blocks {
        let Some(block) = item.as_object() else {
            continue;
        };
        let block_kind = string_field(block, "kind");
        let body = string_field(block, "body");
        if block_kind == Some("text")
            && let Some(body) = body
        {
            blocks.push(json!({ "kind": "text", "body": body }));
            continue;
        }
        let encryption = normalize_media_encryption(block.get("encryption"));
        let asset_uuid = string_field(block, "assetUuid");
        if block_kind == Some("voice")
            && let (Some(encryption), Some(asset_uuid)) = (encryption.as_ref(), asset_uuid)
        {
            let waveform: Vec<Value> = block
                .get("waveform")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| json_number_or_none(Some(item)))
                        .collect()
                })
                .unwrap_or_default();
            blocks.push(json!({
                "kind": "voice",
                "assetUuid": asset_uuid,
                "durationMs": json_number_or_none(block.get("durationMs")).unwrap_or_else(|| json!(0)),
                "waveform": waveform,
                "contentType": media_content_type_or(block, MEDIA_BINARY_CONTENT_TYPE_V2),
                "encryption": encryption.clone(),
            }));
            continue;
        }
        if block_kind == Some("image")
            && let (Some(encryption), Some(asset_uuid)) = (encryption.as_ref(), asset_uuid)
        {
            blocks.push(json!({
                "kind": "image",
                "assetUuid": asset_uuid,
                "contentType": media_content_type_or(block, MEDIA_IMAGE_CONTENT_TYPE_V2),
                "encryption": encryption.clone(),
            }));
            continue;
        }
        if block_kind == Some("video")
            && let (Some(encryption), Some(asset_uuid)) = (encryption.as_ref(), asset_uuid)
        {
            blocks.push(json!({
                "kind": "video",
                "assetUuid": asset_uuid,
                "contentType": media_content_type_or(block, MEDIA_BINARY_CONTENT_TYPE_V2),
                "durationMs": json_number_or_none(block.get("durationMs")).unwrap_or_else(|| json!(0)),
                "width": json_number_or_none(block.get("width")).unwrap_or_else(|| json!(0)),
                "height": json_number_or_none(block.get("height")).unwrap_or_else(|| json!(0)),
                "encryption": encryption.clone(),
            }));
            continue;
        }
        if let Some(block_kind) = block_kind
            && !block_kind.is_empty()
        {
            blocks.push(json!({ "kind": "unknown", "originalKind": block_kind }));
        }
    }
    let reply_to = normalize_reply_ref(obj.get("replyTo"));
    let client_created_at =
        json_string_or_none(obj.get("clientCreatedAt")).unwrap_or_else(|| now_iso.to_string());
    let mut out = Map::new();
    out.insert("type".to_string(), json!("blocks"));
    out.insert("version".to_string(), json!(1));
    out.insert("blocks".to_string(), Value::Array(blocks));
    out.insert("clientCreatedAt".to_string(), json!(client_created_at));
    if let Some(reply_to) = reply_to {
        out.insert("replyTo".to_string(), reply_to);
    }
    Ok(Value::Object(out))
}

fn parse_history_entry(
    raw: &Value,
    now_iso: &str,
) -> Result<HistoryBackupEntryV2, HistoryBackupErrorV2> {
    let Some(obj) = raw.as_object() else {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedPlaintext,
            "entry must be an object.",
        ));
    };
    exact_keys(
        obj,
        &["wireHashBase64Url", "createdAt", "plaintext"],
        HistoryBackupErrorCodeV2::MalformedPlaintext,
        "entry",
    )?;
    let Some(wire_hash_text) = string_field(obj, "wireHashBase64Url") else {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedPlaintext,
            "entry.wireHashBase64Url must be 32 bytes.",
        ));
    };
    let wire_hash = decode_strict_base64url(
        wire_hash_text,
        HistoryBackupErrorCodeV2::MalformedPlaintext,
        "entry.wireHashBase64Url",
    )?;
    if wire_hash.len() != 32 {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedPlaintext,
            "entry.wireHashBase64Url must be 32 bytes.",
        ));
    }
    if base64url::encode(&wire_hash) != wire_hash_text {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedPlaintext,
            "entry.wireHashBase64Url is not canonical.",
        ));
    }
    let created_at = require_timestamp(
        obj.get("createdAt").unwrap_or(&Value::Null),
        "entry.createdAt",
        HistoryBackupErrorCodeV2::MalformedPlaintext,
    )?;
    let plaintext =
        normalize_fscp_message_plaintext_v2(obj.get("plaintext").unwrap_or(&Value::Null), now_iso)?;
    Ok(HistoryBackupEntryV2 {
        wire_hash_base64_url: wire_hash_text.to_string(),
        created_at,
        plaintext,
    })
}

/// Validates a decrypted history backup plaintext against the closed §10.5 shape.
pub fn validate_history_backup_plaintext_v2(
    raw: &Value,
    expected_user_uuid: Option<&str>,
    expected_primary_key_epoch_id: Option<&str>,
    now_iso: &str,
) -> Result<HistoryBackupPlaintextV2, HistoryBackupErrorV2> {
    let Some(obj) = raw.as_object() else {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedPlaintext,
            "history plaintext must be an object.",
        ));
    };
    exact_keys(
        obj,
        &["version", "userUuid", "primaryKeyEpochId", "entries"],
        HistoryBackupErrorCodeV2::MalformedPlaintext,
        "history plaintext",
    )?;
    if obj.get("version").and_then(Value::as_u64) != Some(HISTORY_BACKUP_FORMAT_VERSION_V2) {
        return Err(err(
            HistoryBackupErrorCodeV2::UnsupportedVersion,
            "history plaintext version must be 2.",
        ));
    }
    let user_uuid = require_lower_uuid(
        obj.get("userUuid").unwrap_or(&Value::Null),
        "userUuid",
        HistoryBackupErrorCodeV2::MalformedPlaintext,
    )?;
    let primary_key_epoch_id = require_lower_uuid(
        obj.get("primaryKeyEpochId").unwrap_or(&Value::Null),
        "primaryKeyEpochId",
        HistoryBackupErrorCodeV2::MalformedPlaintext,
    )?;
    if let Some(expected) = expected_user_uuid
        && user_uuid != expected.to_ascii_lowercase()
    {
        return Err(err(
            HistoryBackupErrorCodeV2::OwnerMismatch,
            "history backup belongs to another account.",
        ));
    }
    if let Some(expected) = expected_primary_key_epoch_id
        && primary_key_epoch_id != expected.to_ascii_lowercase()
    {
        return Err(err(
            HistoryBackupErrorCodeV2::EpochMismatch,
            "history backup belongs to another primary epoch.",
        ));
    }
    let Some(raw_entries) = obj.get("entries").and_then(Value::as_array) else {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedPlaintext,
            "entries must be an array.",
        ));
    };
    if raw_entries.len() > HISTORY_MAX_ENTRIES_V2 {
        return Err(err(
            HistoryBackupErrorCodeV2::LimitExceeded,
            "history entry count exceeds the limit.",
        ));
    }
    let mut entries = Vec::with_capacity(raw_entries.len());
    let mut seen = std::collections::HashSet::with_capacity(raw_entries.len());
    for item in raw_entries {
        let entry = parse_history_entry(item, now_iso)?;
        if !seen.insert(entry.wire_hash_base64_url.clone()) {
            return Err(err(
                HistoryBackupErrorCodeV2::MalformedPlaintext,
                "duplicate history entry.",
            ));
        }
        entries.push(entry);
    }
    Ok(HistoryBackupPlaintextV2 {
        version: HISTORY_BACKUP_FORMAT_VERSION_V2,
        user_uuid,
        primary_key_epoch_id,
        entries,
    })
}

/// Parses and validates one outer record (`deny_unknown_fields`, canonical size cap).
pub fn parse_history_backup_record_v2(
    raw: &Value,
) -> Result<HistoryBackupRecordV2, HistoryBackupErrorV2> {
    let Some(obj) = raw.as_object() else {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedRecord,
            "history record must be an object.",
        ));
    };
    exact_keys(
        obj,
        &[
            "version",
            "historyFormatVersion",
            "historyRevision",
            "historyBackupKeyId",
            "userUuid",
            "primaryKeyEpochId",
            "kdf",
            "aead",
            "ciphertextBase64Url",
            "createdAt",
            "updatedAt",
        ],
        HistoryBackupErrorCodeV2::MalformedRecord,
        "history record",
    )?;
    if obj.get("version").and_then(Value::as_u64) != Some(HISTORY_BACKUP_FORMAT_VERSION_V2) {
        return Err(err(
            HistoryBackupErrorCodeV2::UnsupportedVersion,
            "history record version must be 2.",
        ));
    }
    if obj.get("historyFormatVersion").and_then(Value::as_u64)
        != Some(HISTORY_BACKUP_FORMAT_VERSION_V2)
    {
        return Err(err(
            HistoryBackupErrorCodeV2::UnsupportedVersion,
            "historyFormatVersion must be 2.",
        ));
    }
    let Some(history_revision) = obj.get("historyRevision").and_then(Value::as_u64) else {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedRecord,
            "historyRevision must be a positive integer.",
        ));
    };
    if history_revision < 1 || history_revision > MAX_SAFE_INTEGER_V2 {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedRecord,
            "historyRevision must be a positive integer.",
        ));
    }
    let history_backup_key_id = require_lower_uuid(
        obj.get("historyBackupKeyId").unwrap_or(&Value::Null),
        "historyBackupKeyId",
        HistoryBackupErrorCodeV2::MalformedRecord,
    )?;
    let user_uuid = require_lower_uuid(
        obj.get("userUuid").unwrap_or(&Value::Null),
        "userUuid",
        HistoryBackupErrorCodeV2::MalformedRecord,
    )?;
    let primary_key_epoch_id = require_lower_uuid(
        obj.get("primaryKeyEpochId").unwrap_or(&Value::Null),
        "primaryKeyEpochId",
        HistoryBackupErrorCodeV2::MalformedRecord,
    )?;
    let kdf = validate_history_kdf_v2(obj.get("kdf").unwrap_or(&Value::Null))?;
    let aead = validate_aead_v2(obj.get("aead").unwrap_or(&Value::Null))?;
    let Some(ciphertext_text) = string_field(obj, "ciphertextBase64Url") else {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedRecord,
            "ciphertextBase64Url must be unpadded base64url.",
        ));
    };
    decode_strict_base64url(
        ciphertext_text,
        HistoryBackupErrorCodeV2::MalformedRecord,
        "ciphertextBase64Url",
    )?;
    let created_at = require_timestamp(
        obj.get("createdAt").unwrap_or(&Value::Null),
        "createdAt",
        HistoryBackupErrorCodeV2::MalformedRecord,
    )?;
    let updated_at = require_timestamp(
        obj.get("updatedAt").unwrap_or(&Value::Null),
        "updatedAt",
        HistoryBackupErrorCodeV2::MalformedRecord,
    )?;
    require_canonical_size(
        raw,
        HISTORY_BACKUP_MAX_BYTES_V2,
        HistoryBackupErrorCodeV2::TooLarge,
        "history record",
    )?;
    Ok(HistoryBackupRecordV2 {
        version: HISTORY_BACKUP_FORMAT_VERSION_V2,
        history_format_version: HISTORY_BACKUP_FORMAT_VERSION_V2,
        history_revision,
        history_backup_key_id,
        user_uuid,
        primary_key_epoch_id,
        kdf,
        aead,
        ciphertext_base64_url: ciphertext_text.to_string(),
        created_at,
        updated_at,
    })
}

/// Parses persisted/rotated key material; `None` outside the closed shape.
#[must_use]
pub fn parse_history_backup_key_material_v2(raw: &Value) -> Option<HistoryBackupKeyMaterialV2> {
    let obj = raw.as_object()?;
    let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
    keys.sort_unstable();
    if keys != ["kdf", "keyBase64Url"] {
        return None;
    }
    let key_text = string_field(obj, "keyBase64Url")?;
    let key_bytes =
        decode_strict_base64url_exact_v2(obj.get("keyBase64Url")?, HISTORY_KEY_BYTES_V2, true)?;
    if base64url::encode(&key_bytes) != key_text {
        return None;
    }
    let kdf = validate_history_kdf_v2(obj.get("kdf")?).ok()?;
    Some(HistoryBackupKeyMaterialV2 {
        key_base64_url: key_text.to_string(),
        kdf,
    })
}

/// Builds one validated history entry from an exact wire and its plaintext.
pub fn build_history_backup_entry_v2(
    wire: &str,
    plaintext: &Value,
    created_at: Option<&str>,
    now_iso: &str,
) -> Result<HistoryBackupEntryV2, HistoryBackupErrorV2> {
    let normalized = normalize_fscp_message_plaintext_v2(plaintext, now_iso)?;
    let explicit = created_at.map(str::trim).unwrap_or("");
    let plaintext_created_at = normalized
        .as_object()
        .and_then(|obj| string_field(obj, "clientCreatedAt"))
        .map(str::trim)
        .unwrap_or("");
    let stamp = if !explicit.is_empty() {
        explicit.to_string()
    } else if !plaintext_created_at.is_empty() {
        plaintext_created_at.to_string()
    } else {
        now_iso.to_string()
    };
    if stamp.is_empty() || stamp.len() > 64 || stamp.trim() != stamp {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedPlaintext,
            "createdAt must be a non-empty timestamp string.",
        ));
    }
    Ok(HistoryBackupEntryV2 {
        wire_hash_base64_url: history_wire_hash_v2(wire)?,
        created_at: stamp,
        plaintext: normalized,
    })
}

/// Merges entries by wire hash (existing wins), sorts by `(createdAt, wireHash)`, prunes the
/// oldest to the entry-count and plaintext-byte caps.
pub fn merge_history_backup_plaintext_v2(
    user_uuid: &str,
    primary_key_epoch_id: &str,
    existing: &[HistoryBackupEntryV2],
    incoming: &[HistoryBackupEntryV2],
) -> Result<HistoryBackupPlaintextV2, HistoryBackupErrorV2> {
    let owner = user_uuid.trim().to_ascii_lowercase();
    let epoch = primary_key_epoch_id.trim().to_ascii_lowercase();
    if !is_canonical_lower_uuid(&owner) {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedRecord,
            "userUuid must be a lowercase UUID.",
        ));
    }
    if !is_canonical_lower_uuid(&epoch) {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedRecord,
            "primaryKeyEpochId must be a lowercase UUID.",
        ));
    }
    let mut by_hash: std::collections::BTreeMap<String, HistoryBackupEntryV2> =
        std::collections::BTreeMap::new();
    for entry in existing {
        by_hash.insert(entry.wire_hash_base64_url.clone(), entry.clone());
    }
    for entry in incoming {
        by_hash
            .entry(entry.wire_hash_base64_url.clone())
            .or_insert_with(|| entry.clone());
    }
    let mut ordered: Vec<HistoryBackupEntryV2> = by_hash.into_values().collect();
    ordered.sort_by(|left, right| {
        left.created_at
            .cmp(&right.created_at)
            .then_with(|| left.wire_hash_base64_url.cmp(&right.wire_hash_base64_url))
    });
    if ordered.len() > HISTORY_MAX_ENTRIES_V2 {
        let excess = ordered.len() - HISTORY_MAX_ENTRIES_V2;
        ordered.drain(..excess);
    }
    let build = |entries: Vec<HistoryBackupEntryV2>| HistoryBackupPlaintextV2 {
        version: HISTORY_BACKUP_FORMAT_VERSION_V2,
        user_uuid: owner.clone(),
        primary_key_epoch_id: epoch.clone(),
        entries,
    };
    let mut kept = ordered;
    while !kept.is_empty() {
        let value = serde_json::to_value(build(kept.clone())).map_err(|_| {
            err(
                HistoryBackupErrorCodeV2::MalformedPlaintext,
                "history plaintext is not encodable.",
            )
        })?;
        let size = canonical_bytes(&value)?.len();
        if size <= HISTORY_PLAINTEXT_MAX_BYTES_V2 {
            break;
        }
        kept.remove(0);
    }
    Ok(build(kept))
}

/// Seals one validated plaintext into a history backup outer record.
pub fn seal_history_backup_record_v2(
    input: &SealHistoryBackupInputV2<'_>,
) -> Result<HistoryBackupRecordV2, HistoryBackupErrorV2> {
    if input.history_revision < 1 || input.history_revision > MAX_SAFE_INTEGER_V2 {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedRecord,
            "historyRevision must be a positive integer.",
        ));
    }
    if !is_canonical_lower_uuid(input.history_backup_key_id) {
        return Err(err(
            HistoryBackupErrorCodeV2::MalformedRecord,
            "historyBackupKeyId must be a lowercase UUID.",
        ));
    }
    let created_at = require_timestamp(
        &json!(input.created_at),
        "createdAt",
        HistoryBackupErrorCodeV2::MalformedRecord,
    )?;
    let updated_at = require_timestamp(
        &json!(input.updated_at),
        "updatedAt",
        HistoryBackupErrorCodeV2::MalformedRecord,
    )?;
    let kdf = validate_history_kdf_v2(&serde_json::to_value(input.kdf).map_err(|_| {
        err(
            HistoryBackupErrorCodeV2::KdfNotAllowed,
            "kdf is not encodable.",
        )
    })?)?;
    let plaintext_value = serde_json::to_value(input.plaintext).map_err(|_| {
        err(
            HistoryBackupErrorCodeV2::MalformedPlaintext,
            "history plaintext is not encodable.",
        )
    })?;
    let validated_plaintext = validate_history_backup_plaintext_v2(
        &plaintext_value,
        Some(&input.plaintext.user_uuid),
        Some(&input.plaintext.primary_key_epoch_id),
        input.updated_at,
    )?;
    let validated_value = serde_json::to_value(&validated_plaintext).map_err(|_| {
        err(
            HistoryBackupErrorCodeV2::MalformedPlaintext,
            "history plaintext is not encodable.",
        )
    })?;
    let plaintext_bytes = canonical_bytes(&validated_value)?;
    if plaintext_bytes.len() > HISTORY_PLAINTEXT_MAX_BYTES_V2 {
        return Err(err(
            HistoryBackupErrorCodeV2::LimitExceeded,
            "history plaintext exceeds the size limit.",
        ));
    }
    let aad = build_history_backup_aad_v2(
        &validated_plaintext.user_uuid,
        input.history_revision,
        input.history_backup_key_id,
        &validated_plaintext.primary_key_epoch_id,
        &kdf,
        HISTORY_AEAD_NAME_V2,
    );
    let ciphertext = aead_encrypt_v2(input.key, input.nonce, aad.as_bytes(), &plaintext_bytes)
        .map_err(|_| {
            err(
                HistoryBackupErrorCodeV2::MalformedRecord,
                "history ciphertext sealing failed.",
            )
        })?;
    let record = HistoryBackupRecordV2 {
        version: HISTORY_BACKUP_FORMAT_VERSION_V2,
        history_format_version: HISTORY_BACKUP_FORMAT_VERSION_V2,
        history_revision: input.history_revision,
        history_backup_key_id: input.history_backup_key_id.to_string(),
        user_uuid: validated_plaintext.user_uuid,
        primary_key_epoch_id: validated_plaintext.primary_key_epoch_id,
        kdf,
        aead: HistoryAeadParamsV2 {
            name: HISTORY_AEAD_NAME_V2.to_string(),
            nonce_base64_url: base64url::encode(input.nonce),
        },
        ciphertext_base64_url: base64url::encode(&ciphertext),
        created_at,
        updated_at,
    };
    let record_value = serde_json::to_value(&record).map_err(|_| {
        err(
            HistoryBackupErrorCodeV2::MalformedRecord,
            "history record is not encodable.",
        )
    })?;
    require_canonical_size(
        &record_value,
        HISTORY_BACKUP_MAX_BYTES_V2,
        HistoryBackupErrorCodeV2::TooLarge,
        "history record",
    )?;
    Ok(record)
}

/// Opens and validates one outer record with a 32-byte history key.
pub fn open_history_backup_record_v2(
    record: &HistoryBackupRecordV2,
    key: &[u8; HISTORY_KEY_BYTES_V2],
    expected_user_uuid: Option<&str>,
    expected_primary_key_epoch_id: Option<&str>,
    now_iso: &str,
) -> Result<OpenedHistoryBackupV2, HistoryBackupErrorV2> {
    let record_value = serde_json::to_value(record).map_err(|_| {
        err(
            HistoryBackupErrorCodeV2::MalformedRecord,
            "history record is not encodable.",
        )
    })?;
    let parsed = parse_history_backup_record_v2(&record_value)?;
    if let Some(expected) = expected_user_uuid
        && parsed.user_uuid != expected.to_ascii_lowercase()
    {
        return Err(err(
            HistoryBackupErrorCodeV2::OwnerMismatch,
            "history backup belongs to another account.",
        ));
    }
    if let Some(expected) = expected_primary_key_epoch_id
        && parsed.primary_key_epoch_id != expected.to_ascii_lowercase()
    {
        return Err(err(
            HistoryBackupErrorCodeV2::EpochMismatch,
            "history backup belongs to another primary epoch.",
        ));
    }
    let aad = build_history_backup_aad_v2(
        &parsed.user_uuid,
        parsed.history_revision,
        &parsed.history_backup_key_id,
        &parsed.primary_key_epoch_id,
        &parsed.kdf,
        &parsed.aead.name,
    );
    let nonce = decode_strict_base64url(
        &parsed.aead.nonce_base64_url,
        HistoryBackupErrorCodeV2::MalformedRecord,
        "aead.nonceBase64Url",
    )?;
    let nonce: [u8; HISTORY_NONCE_BYTES_V2] = nonce.try_into().map_err(|_| {
        err(
            HistoryBackupErrorCodeV2::MalformedRecord,
            "aead.nonceBase64Url must be 24 bytes.",
        )
    })?;
    let ciphertext = decode_strict_base64url(
        &parsed.ciphertext_base64_url,
        HistoryBackupErrorCodeV2::MalformedRecord,
        "ciphertextBase64Url",
    )?;
    let plaintext_bytes =
        aead_decrypt_v2(key, &nonce, aad.as_bytes(), &ciphertext).map_err(|_| {
            err(
                HistoryBackupErrorCodeV2::DecryptFailed,
                "history backup authentication failed.",
            )
        })?;
    if plaintext_bytes.len() > HISTORY_PLAINTEXT_MAX_BYTES_V2 {
        return Err(err(
            HistoryBackupErrorCodeV2::LimitExceeded,
            "history plaintext exceeds the size limit.",
        ));
    }
    let parsed_json: Value = serde_json::from_slice(&plaintext_bytes).map_err(|_| {
        err(
            HistoryBackupErrorCodeV2::MalformedPlaintext,
            "history plaintext is not JSON.",
        )
    })?;
    let plaintext = validate_history_backup_plaintext_v2(
        &parsed_json,
        Some(&parsed.user_uuid),
        Some(&parsed.primary_key_epoch_id),
        now_iso,
    )?;
    Ok(OpenedHistoryBackupV2 {
        record: parsed,
        plaintext,
    })
}
