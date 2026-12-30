//! FCS-2 key backup / recovery / unlock-complete byte surface
//! (`fscp_v2.md` §10.1–§10.3, §8).
//!
//! Builders and validators only: the KDF itself lives in `fscp-crypto`, AEAD is
//! [`super::super::v2`]'s XChaCha20-Poly1305 and no I/O or orchestration is
//! performed here. The module pins the §10 AAD field order (with `kdf.*` and
//! `aead.name`), the `flora.epoch-set-commitment.v2` hash input, the
//! `flora.unlock-identity-keys.v2` hashes, the `unlock-complete.v2` pipe
//! payload and the §10.1 plaintext limits.
//!
//! The KDF input bytes are not part of the AAD: §10.1 derives
//! `Argon2id(UTF8(passphrase))` and `Argon2id(UTF8(normalized phrase))` without a
//! domain prefix; separation is the AAD domain. `fscp_crypto::v2::backup` owns
//! those input bytes and the Argon2id call.

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::aad::AAD_SEPARATOR_V2;
use super::canonical::canonical_json_v2_bytes;
use super::ids::{decode_base64url_strict_v2, encode_base64url_v2};

/// Backup AAD domain (`fscp_v2.md` §8).
pub const BACKUP_AAD_DOMAIN_V2: &str = "flora.messaging.key-backup.v2";
/// Recovery-backup AAD domain (`fscp_v2.md` §8).
pub const RECOVERY_AAD_DOMAIN_V2: &str = "flora.messaging.recovery-backup.v2";
/// `unlock-complete.v2` payload domain (`fscp_v2.md` §10.3).
pub const UNLOCK_COMPLETE_DOMAIN_V2: &str = "flora.messaging.unlock-complete.v2";
/// `epochSetHash` commitment schema (`fscp_v2.md` §10.1).
pub const EPOCH_SET_COMMITMENT_SCHEMA_V2: &str = "flora.epoch-set-commitment.v2";
/// Unlock identity-keys hash schema (`fscp_v2.md` §10.3).
pub const UNLOCK_IDENTITY_KEYS_SCHEMA_V2: &str = "flora.unlock-identity-keys.v2";
/// The only v2 recovery wordlist id (`fscp_v2.md` §10.2).
pub const RECOVERY_WORDLIST_ID_V2: &str = "flora-recovery-en-v2";
/// The only accepted recovery word count (`fscp_v2.md` §10.2).
pub const RECOVERY_WORDS_COUNT_V2: u64 = 24;
/// The only backup/recovery KDF name (`fscp_v2.md` §10.1).
pub const BACKUP_KDF_NAME_V2: &str = "argon2id";
/// The only backup/recovery AEAD name (`fscp_v2.md` §10.1).
pub const BACKUP_AEAD_NAME_V2: &str = "xchacha20-poly1305";
/// Argon2id salt length (`fscp_v2.md` §8).
pub const ARGON2_SALT_BYTES_V2: usize = 16;
/// Argon2id output length (`fscp_v2.md` §10.1).
pub const ARGON2_OUTPUT_BYTES_V2: usize = 32;
/// Backup KDF minimum memory in KiB (`fscp_v2.md` §10.1).
pub const BACKUP_KDF_MIN_MEMORY_KIB_V2: u32 = 65_536;
/// Backup KDF minimum iterations (`fscp_v2.md` §10.1).
pub const BACKUP_KDF_MIN_ITERATIONS_V2: u32 = 3;
/// Recovery KDF minimum iterations (`fscp_v2.md` §10.2).
pub const RECOVERY_KDF_MIN_ITERATIONS_V2: u32 = 4;
/// KDF minimum parallelism (`fscp_v2.md` §10.1).
pub const KDF_MIN_PARALLELISM_V2: u32 = 1;
/// Upper bound of `kdf.memoryKiB` accepted from a backup record (256 MiB).
pub const BACKUP_KDF_MAX_MEMORY_KIB_V2: u32 = 262_144;
/// Upper bound of `kdf.iterations` accepted from a backup record.
pub const BACKUP_KDF_MAX_ITERATIONS_V2: u32 = 16;
/// Maximum outer backup/recovery record bytes (§10.1, D62).
pub const MAX_BACKUP_BYTES_V2: usize = 12 * 1024 * 1024;
/// Maximum canonical plaintext bytes of all epochs (§10.1, D62).
pub const MAX_BACKUP_PLAINTEXT_BYTES_V2: usize = 8 * 1024 * 1024;
/// Maximum canonical bytes of one epoch (§10.1, D62).
pub const MAX_BACKUP_EPOCH_BYTES_V2: usize = 4 * 1024 * 1024;
/// Maximum encoded `ratchetStateBase64Url` bytes (§10.1, D62).
pub const MAX_SESSION_STATE_BYTES_V2: usize = 98_304;
/// Maximum conversation sessions per epoch (§10.1, D62).
pub const MAX_SESSIONS_PER_EPOCH_V2: usize = 256;
/// Maximum skipped message keys per session (§10.1, D60).
pub const MAX_SKIPPED_KEYS_V2: usize = 512;

const BACKUP_EPOCH_STATUSES: &[&str] = &["active", "locked", "recovered", "retired"];
const EPOCH_KEYS: &[&str] = &[
    "accountIdentityEd25519PrivateKeyBase64Url",
    "accountIdentityEd25519PublicKeyBase64Url",
    "accountIdentityMlDsa65PrivateKeyBase64Url",
    "accountIdentityMlDsa65PublicKeyBase64Url",
    "conversationSessions",
    "keyEpochId",
    "rootKeyBase64Url",
    "status",
];
const SESSION_KEYS: &[&str] = &[
    "conversationUuid",
    "initiatorDeviceUuid",
    "initiatorKeyEpochId",
    "ownDeviceUuid",
    "peerDeviceUuid",
    "peerUserUuid",
    "ratchetStateBase64Url",
    "responderKeyEpochId",
    "sessionIdBase64Url",
];
const STATE_KEYS: &[&str] = &[
    "dhPeerPublic",
    "dhSelfPrivate",
    "dhSelfPublic",
    "initiatorDeviceUuid",
    "initiatorKeyEpochId",
    "pn",
    "recvChainKey",
    "recvN",
    "responderKeyEpochId",
    "rootKey",
    "sendChainKey",
    "sendN",
    "sessionIdBase64Url",
    "skipped",
    "version",
];
const SKIPPED_KEYS: &[&str] = &["dhPublic", "messageKey", "n"];

/// Failure of a §10 backup/recovery/unlock rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BackupErrorV2 {
    /// The record is not `version: 2` / `backupFormatVersion: 2` (§10.3).
    UnsupportedVersion,
    /// A KDF/AEAD metadata field is missing, downgraded or below the minimum.
    KdfNotAllowed(&'static str),
    /// `wordlist.id`/`wordsCount` is not the only v2 value (§10.2).
    WordlistAadMismatch(&'static str),
    /// AAD/manifest field is malformed or inconsistent with the record.
    ManifestMismatch(&'static str),
    /// The canonical plaintext or ratchet state violates §10.1.
    MalformedPlaintext(&'static str),
    /// A §10.1/D62 limit is exceeded.
    TooLarge(&'static str),
}

impl BackupErrorV2 {
    /// Stable spec-facing code (`fscp_v2.md` §16).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnsupportedVersion => "key_backup.unsupported_version",
            Self::KdfNotAllowed(_) => "key_backup.kdf_not_allowed",
            Self::WordlistAadMismatch(_) => "wordlist_aad_mismatch",
            Self::ManifestMismatch(_) => "key_backup.manifest_mismatch",
            Self::MalformedPlaintext(_) => "malformed_plaintext",
            Self::TooLarge(_) => "key_backup.too_large",
        }
    }
}

impl core::fmt::Display for BackupErrorV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::UnsupportedVersion => f.write_str("backup: only version 2 is accepted"),
            Self::KdfNotAllowed(detail) => write!(f, "backup: kdf not allowed ({detail})"),
            Self::WordlistAadMismatch(detail) => {
                write!(f, "backup: wordlist AAD mismatch ({detail})")
            }
            Self::ManifestMismatch(detail) => write!(f, "backup: manifest mismatch ({detail})"),
            Self::MalformedPlaintext(detail) => {
                write!(f, "backup: malformed plaintext ({detail})")
            }
            Self::TooLarge(detail) => write!(f, "backup: limit exceeded ({detail})"),
        }
    }
}

impl std::error::Error for BackupErrorV2 {}

/// `kdf` object of §10.1/§10.2.
#[derive(Debug, Clone, Copy)]
pub struct BackupKdfParamsV2<'a> {
    /// `kdf.name`, exactly `"argon2id"`.
    pub name: &'a str,
    /// `kdf.memoryKiB`.
    pub memory_kib: u32,
    /// `kdf.iterations`.
    pub iterations: u32,
    /// `kdf.parallelism`.
    pub parallelism: u32,
    /// `kdf.saltBase64Url` (16 bytes).
    pub salt_base64_url: &'a str,
}

impl BackupKdfParamsV2<'_> {
    /// Enforce the §10.1/§10.2 bounded KDF window and return the salt bytes.
    ///
    /// # Errors
    ///
    /// [`BackupErrorV2::KdfNotAllowed`] for a wrong name, an out-of-window
    /// parameter or a salt that is not 16 base64url bytes.
    pub fn validate(&self, recovery: bool) -> Result<Vec<u8>, BackupErrorV2> {
        if self.name != BACKUP_KDF_NAME_V2 {
            return Err(BackupErrorV2::KdfNotAllowed("kdf.name"));
        }
        if self.memory_kib < BACKUP_KDF_MIN_MEMORY_KIB_V2
            || self.memory_kib > BACKUP_KDF_MAX_MEMORY_KIB_V2
        {
            return Err(BackupErrorV2::KdfNotAllowed("kdf.memoryKiB"));
        }
        let minimum_iterations = if recovery {
            RECOVERY_KDF_MIN_ITERATIONS_V2
        } else {
            BACKUP_KDF_MIN_ITERATIONS_V2
        };
        if self.iterations < minimum_iterations || self.iterations > BACKUP_KDF_MAX_ITERATIONS_V2 {
            return Err(BackupErrorV2::KdfNotAllowed("kdf.iterations"));
        }
        if self.parallelism != KDF_MIN_PARALLELISM_V2 {
            return Err(BackupErrorV2::KdfNotAllowed("kdf.parallelism"));
        }
        let salt = decode_base64url_strict_v2(self.salt_base64_url)
            .map_err(|_| BackupErrorV2::KdfNotAllowed("kdf.saltBase64Url"))?;
        if salt.len() != ARGON2_SALT_BYTES_V2 {
            return Err(BackupErrorV2::KdfNotAllowed("kdf.saltBase64Url"));
        }
        Ok(salt)
    }
}

/// Fields of the §10.1 backup AAD line.
#[derive(Debug, Clone, Copy)]
pub struct BackupAadInputV2<'a> {
    /// `userUuid`.
    pub user_uuid: &'a str,
    /// `backupRevision`.
    pub backup_revision: u64,
    /// `backupKeyId`.
    pub backup_key_id: &'a str,
    /// `primaryKeyEpochId`.
    pub primary_key_epoch_id: &'a str,
    /// `epochSetRevision`.
    pub epoch_set_revision: u64,
    /// `epochSetHashBase64Url`.
    pub epoch_set_hash_base64_url: &'a str,
    /// `kdf` object.
    pub kdf: BackupKdfParamsV2<'a>,
    /// `aead.name`.
    pub aead_name: &'a str,
}

/// Fields of the §10.2 recovery AAD line.
#[derive(Debug, Clone, Copy)]
pub struct RecoveryAadInputV2<'a> {
    /// `userUuid`.
    pub user_uuid: &'a str,
    /// `recoveryRevision`.
    pub recovery_revision: u64,
    /// `recoveryKeyId`.
    pub recovery_key_id: &'a str,
    /// `primaryKeyEpochId`.
    pub primary_key_epoch_id: &'a str,
    /// `epochSetRevision`.
    pub epoch_set_revision: u64,
    /// `epochSetHashBase64Url`.
    pub epoch_set_hash_base64_url: &'a str,
    /// `wordlist.id`.
    pub wordlist_id: &'a str,
    /// `wordlist.wordsCount`.
    pub wordlist_words_count: u64,
    /// `kdf` object.
    pub kdf: BackupKdfParamsV2<'a>,
    /// `aead.name`.
    pub aead_name: &'a str,
}

fn require_lower_uuid(value: &str, field: &'static str) -> Result<(), BackupErrorV2> {
    match Uuid::parse_str(value) {
        Ok(parsed) if parsed.to_string() == value => Ok(()),
        _ => Err(BackupErrorV2::ManifestMismatch(field)),
    }
}

fn require_hash32(value: &str, field: &'static str) -> Result<(), BackupErrorV2> {
    let decoded =
        decode_base64url_strict_v2(value).map_err(|_| BackupErrorV2::ManifestMismatch(field))?;
    if decoded.len() != 32 {
        return Err(BackupErrorV2::ManifestMismatch(field));
    }
    Ok(())
}

fn require_aead(name: &str) -> Result<(), BackupErrorV2> {
    if name != BACKUP_AEAD_NAME_V2 {
        return Err(BackupErrorV2::KdfNotAllowed("aead.name"));
    }
    Ok(())
}

/// §10.1 AAD line:
///
/// ```text
/// flora.messaging.key-backup.v2 | userUuid | backupRevision | backupKeyId |
/// primaryKeyEpochId | epochSetRevision | epochSetHashBase64Url | kdf.name |
/// kdf.memoryKiB | kdf.iterations | kdf.parallelism | kdf.saltBase64Url |
/// aead.name
/// ```
///
/// # Errors
///
/// [`BackupErrorV2::KdfNotAllowed`] for KDF/AEAD metadata,
/// [`BackupErrorV2::ManifestMismatch`] for malformed UUID/hash fields.
pub fn backup_aad_v2(input: &BackupAadInputV2<'_>) -> Result<String, BackupErrorV2> {
    input.kdf.validate(false)?;
    require_aead(input.aead_name)?;
    require_lower_uuid(input.user_uuid, "userUuid")?;
    require_lower_uuid(input.backup_key_id, "backupKeyId")?;
    require_lower_uuid(input.primary_key_epoch_id, "primaryKeyEpochId")?;
    require_hash32(input.epoch_set_hash_base64_url, "epochSetHashBase64Url")?;
    let memory = input.kdf.memory_kib.to_string();
    let iterations = input.kdf.iterations.to_string();
    let parallelism = input.kdf.parallelism.to_string();
    let revision = input.backup_revision.to_string();
    let epoch_revision = input.epoch_set_revision.to_string();
    Ok([
        BACKUP_AAD_DOMAIN_V2,
        input.user_uuid,
        revision.as_str(),
        input.backup_key_id,
        input.primary_key_epoch_id,
        epoch_revision.as_str(),
        input.epoch_set_hash_base64_url,
        input.kdf.name,
        memory.as_str(),
        iterations.as_str(),
        parallelism.as_str(),
        input.kdf.salt_base64_url,
        input.aead_name,
    ]
    .join(AAD_SEPARATOR_V2))
}

/// §10.2 AAD line with `wordlist.id`/`wordlist.wordsCount` before `kdf.*`.
///
/// # Errors
///
/// [`BackupErrorV2::WordlistAadMismatch`] for an unknown wordlist,
/// [`BackupErrorV2::KdfNotAllowed`] for KDF/AEAD metadata,
/// [`BackupErrorV2::ManifestMismatch`] for malformed UUID/hash fields.
pub fn recovery_aad_v2(input: &RecoveryAadInputV2<'_>) -> Result<String, BackupErrorV2> {
    validate_wordlist_metadata_v2(input.wordlist_id, input.wordlist_words_count)?;
    input.kdf.validate(true)?;
    require_aead(input.aead_name)?;
    require_lower_uuid(input.user_uuid, "userUuid")?;
    require_lower_uuid(input.recovery_key_id, "recoveryKeyId")?;
    require_lower_uuid(input.primary_key_epoch_id, "primaryKeyEpochId")?;
    require_hash32(input.epoch_set_hash_base64_url, "epochSetHashBase64Url")?;
    let revision = input.recovery_revision.to_string();
    let epoch_revision = input.epoch_set_revision.to_string();
    let words_count = input.wordlist_words_count.to_string();
    let memory = input.kdf.memory_kib.to_string();
    let iterations = input.kdf.iterations.to_string();
    let parallelism = input.kdf.parallelism.to_string();
    Ok([
        RECOVERY_AAD_DOMAIN_V2,
        input.user_uuid,
        revision.as_str(),
        input.recovery_key_id,
        input.primary_key_epoch_id,
        epoch_revision.as_str(),
        input.epoch_set_hash_base64_url,
        input.wordlist_id,
        words_count.as_str(),
        input.kdf.name,
        memory.as_str(),
        iterations.as_str(),
        parallelism.as_str(),
        input.kdf.salt_base64_url,
        input.aead_name,
    ]
    .join(AAD_SEPARATOR_V2))
}

/// Only `flora-recovery-en-v2` / 24 words are accepted before decrypt (§10.2).
///
/// # Errors
///
/// [`BackupErrorV2::WordlistAadMismatch`] for any other pair.
pub fn validate_wordlist_metadata_v2(id: &str, words_count: u64) -> Result<(), BackupErrorV2> {
    if id != RECOVERY_WORDLIST_ID_V2 {
        return Err(BackupErrorV2::WordlistAadMismatch("wordlist.id"));
    }
    if words_count != RECOVERY_WORDS_COUNT_V2 {
        return Err(BackupErrorV2::WordlistAadMismatch("wordlist.wordsCount"));
    }
    Ok(())
}

/// One `keyEpochs[]` entry of the §10.1 commitment (public fields only).
#[derive(Debug, Clone, Copy)]
pub struct EpochSetEntryV2<'a> {
    /// `keyEpochId`.
    pub key_epoch_id: &'a str,
    /// `status` (`active|locked|recovered|retired`).
    pub status: &'a str,
    /// Account identity Ed25519 public key.
    pub ed25519_public_key_base64_url: &'a str,
    /// Account identity ML-DSA-65 public key.
    pub ml_dsa65_public_key_base64_url: &'a str,
}

fn require_epoch_status(status: &str) -> Result<(), BackupErrorV2> {
    if BACKUP_EPOCH_STATUSES.contains(&status) {
        Ok(())
    } else {
        Err(BackupErrorV2::ManifestMismatch("status"))
    }
}

fn require_public_keys(
    ed25519: &str,
    ml_dsa65: &str,
    error: fn(&'static str) -> BackupErrorV2,
) -> Result<(), BackupErrorV2> {
    let ed = decode_base64url_strict_v2(ed25519).map_err(|_| error("ed25519 public key"))?;
    if ed.len() != 32 {
        return Err(error("ed25519 public key"));
    }
    let ml = decode_base64url_strict_v2(ml_dsa65).map_err(|_| error("ml-dsa-65 public key"))?;
    if ml.len() != 1952 {
        return Err(error("ml-dsa-65 public key"));
    }
    Ok(())
}

/// `{schema, primaryKeyEpochId, keyEpochs:[…]}` sorted by `keyEpochId` (§10.1).
///
/// # Errors
///
/// [`BackupErrorV2::ManifestMismatch`] for malformed fields or duplicate ids.
pub fn epoch_set_commitment_v2(
    primary_key_epoch_id: &str,
    key_epochs: &[EpochSetEntryV2<'_>],
) -> Result<Value, BackupErrorV2> {
    require_lower_uuid(primary_key_epoch_id, "primaryKeyEpochId")?;
    let mut entries = Vec::with_capacity(key_epochs.len());
    for epoch in key_epochs {
        require_lower_uuid(epoch.key_epoch_id, "keyEpochs.keyEpochId")?;
        require_epoch_status(epoch.status)?;
        require_public_keys(
            epoch.ed25519_public_key_base64_url,
            epoch.ml_dsa65_public_key_base64_url,
            BackupErrorV2::ManifestMismatch,
        )?;
        entries.push((
            epoch.key_epoch_id,
            serde_json::json!({
                "keyEpochId": epoch.key_epoch_id,
                "status": epoch.status,
                "accountIdentityEd25519PublicKeyBase64Url": epoch.ed25519_public_key_base64_url,
                "accountIdentityMlDsa65PublicKeyBase64Url": epoch.ml_dsa65_public_key_base64_url,
            }),
        ));
    }
    entries.sort_by_key(|(epoch_id, _)| *epoch_id);
    if entries.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return Err(BackupErrorV2::ManifestMismatch("duplicate keyEpochId"));
    }
    Ok(serde_json::json!({
        "schema": EPOCH_SET_COMMITMENT_SCHEMA_V2,
        "primaryKeyEpochId": primary_key_epoch_id,
        "keyEpochs": entries.into_iter().map(|(_, value)| value).collect::<Vec<_>>(),
    }))
}

/// `epochSetHashBase64Url = b64u(SHA-256(UTF8(canonicalJson(commitment))))`.
///
/// # Errors
///
/// [`BackupErrorV2::ManifestMismatch`] as [`epoch_set_commitment_v2`], or when
/// canonical JSON cannot represent the commitment.
pub fn epoch_set_hash_v2(
    primary_key_epoch_id: &str,
    key_epochs: &[EpochSetEntryV2<'_>],
) -> Result<String, BackupErrorV2> {
    let commitment = epoch_set_commitment_v2(primary_key_epoch_id, key_epochs)?;
    let canonical = canonical_json_v2_bytes(&commitment)
        .map_err(|_| BackupErrorV2::ManifestMismatch("epochSetCommitment"))?;
    Ok(encode_base64url_v2(&Sha256::digest(&canonical)))
}

/// One `epochIdentityPublicKeys[]` entry of `unlock-complete.v2` (§10.3).
#[derive(Debug, Clone, Copy)]
pub struct UnlockIdentityKeyV2<'a> {
    /// `keyEpochId`.
    pub key_epoch_id: &'a str,
    /// `epochAccountIdentityPublicKeyBase64Url` (Ed25519).
    pub ed25519_public_key_base64_url: &'a str,
    /// `epochAccountIdentityMlDsa65PublicKeyBase64Url`.
    pub ml_dsa65_public_key_base64_url: &'a str,
}

/// `b64u(SHA-256(UTF8(canonicalJson({schema:"flora.unlock-identity-keys.v2", keys}))))
/// with `keys` sorted by `keyEpochId` (§10.3).
///
/// # Errors
///
/// [`BackupErrorV2::ManifestMismatch`] for malformed keys or duplicate ids.
pub fn unlock_identity_keys_hash_v2(
    keys: &[UnlockIdentityKeyV2<'_>],
) -> Result<String, BackupErrorV2> {
    let mut entries = Vec::with_capacity(keys.len());
    for key in keys {
        require_lower_uuid(key.key_epoch_id, "keyEpochId")?;
        require_public_keys(
            key.ed25519_public_key_base64_url,
            key.ml_dsa65_public_key_base64_url,
            BackupErrorV2::ManifestMismatch,
        )?;
        entries.push((
            key.key_epoch_id,
            serde_json::json!({
                "keyEpochId": key.key_epoch_id,
                "epochAccountIdentityPublicKeyBase64Url": key.ed25519_public_key_base64_url,
                "epochAccountIdentityMlDsa65PublicKeyBase64Url": key.ml_dsa65_public_key_base64_url,
            }),
        ));
    }
    entries.sort_by_key(|(epoch_id, _)| *epoch_id);
    if entries.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return Err(BackupErrorV2::ManifestMismatch("duplicate keyEpochId"));
    }
    let commitment = serde_json::json!({
        "schema": UNLOCK_IDENTITY_KEYS_SCHEMA_V2,
        "keys": entries.into_iter().map(|(_, value)| value).collect::<Vec<_>>(),
    });
    let canonical = canonical_json_v2_bytes(&commitment)
        .map_err(|_| BackupErrorV2::ManifestMismatch("epochIdentityPublicKeys"))?;
    Ok(encode_base64url_v2(&Sha256::digest(&canonical)))
}

/// `b64u(SHA-256(UTF8(canonicalJson(newDeviceKeyBundle))))` (§10.3).
#[must_use]
pub fn new_device_key_bundle_hash_v2(canonical_bundle: &[u8]) -> String {
    encode_base64url_v2(&Sha256::digest(canonical_bundle))
}

/// Fields of the `unlock-complete.v2` pipe payload (§10.3).
#[derive(Debug, Clone, Copy)]
pub struct UnlockCompleteFieldsV2<'a> {
    /// `userUuid`.
    pub user_uuid: &'a str,
    /// `resetRequestId`.
    pub reset_request_id: &'a str,
    /// `challengeId`.
    pub challenge_id: &'a str,
    /// Outer `keyBackup.backupKeyId`.
    pub backup_key_id: &'a str,
    /// Outer `keyBackup.backupRevision`.
    pub backup_revision: u64,
    /// Outer `keyBackup.primaryKeyEpochId`.
    pub primary_key_epoch_id: &'a str,
    /// Outer `keyBackup.epochSetRevision`.
    pub epoch_set_revision: u64,
    /// Outer `keyBackup.epochSetHashBase64Url`.
    pub epoch_set_hash_base64_url: &'a str,
    /// Recovered epoch ids; sorted lowercase, joined by `,`.
    pub recovered_key_epoch_ids: &'a [&'a str],
    /// `epochIdentityPublicKeysHashBase64Url`.
    pub epoch_identity_public_keys_hash_base64_url: &'a str,
    /// `newDeviceKeyBundleHashBase64Url`.
    pub new_device_key_bundle_hash_base64_url: &'a str,
}

/// `unlock-complete.v2` payload, single line, `" | "` separators:
///
/// ```text
/// flora.messaging.unlock-complete.v2 | userUuid | resetRequestId | challengeId |
/// backupKeyId | backupRevision | primaryKeyEpochId | epochSetRevision |
/// epochSetHashBase64Url | recoveredKeyEpochIds_sorted |
/// epochIdentityPublicKeysHashBase64Url | newDeviceKeyBundleHashBase64Url
/// ```
///
/// # Errors
///
/// [`BackupErrorV2::ManifestMismatch`] for malformed UUIDs, hashes, duplicate
/// recovered ids or an empty recovered set.
pub fn unlock_complete_payload_v2(
    fields: &UnlockCompleteFieldsV2<'_>,
) -> Result<String, BackupErrorV2> {
    for (value, field) in [
        (fields.user_uuid, "userUuid"),
        (fields.reset_request_id, "resetRequestId"),
        (fields.challenge_id, "challengeId"),
        (fields.backup_key_id, "backupKeyId"),
        (fields.primary_key_epoch_id, "primaryKeyEpochId"),
    ] {
        require_lower_uuid(value, field)?;
    }
    require_hash32(fields.epoch_set_hash_base64_url, "epochSetHashBase64Url")?;
    require_hash32(
        fields.epoch_identity_public_keys_hash_base64_url,
        "epochIdentityPublicKeysHashBase64Url",
    )?;
    require_hash32(
        fields.new_device_key_bundle_hash_base64_url,
        "newDeviceKeyBundleHashBase64Url",
    )?;
    if fields.recovered_key_epoch_ids.is_empty() {
        return Err(BackupErrorV2::ManifestMismatch("recoveredKeyEpochIds"));
    }
    let mut recovered = Vec::with_capacity(fields.recovered_key_epoch_ids.len());
    for value in fields.recovered_key_epoch_ids {
        require_lower_uuid(value, "recoveredKeyEpochIds")?;
        recovered.push(*value);
    }
    recovered.sort_unstable();
    if recovered.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(BackupErrorV2::ManifestMismatch("recoveredKeyEpochIds"));
    }
    let recovered_joined = recovered.join(",");
    let backup_revision = fields.backup_revision.to_string();
    let epoch_set_revision = fields.epoch_set_revision.to_string();
    Ok([
        UNLOCK_COMPLETE_DOMAIN_V2,
        fields.user_uuid,
        fields.reset_request_id,
        fields.challenge_id,
        fields.backup_key_id,
        backup_revision.as_str(),
        fields.primary_key_epoch_id,
        epoch_set_revision.as_str(),
        fields.epoch_set_hash_base64_url,
        recovered_joined.as_str(),
        fields.epoch_identity_public_keys_hash_base64_url,
        fields.new_device_key_bundle_hash_base64_url,
    ]
    .join(AAD_SEPARATOR_V2))
}

fn exact_keys(
    object: &Map<String, Value>,
    allowed: &[&str],
    detail: &'static str,
) -> Result<(), BackupErrorV2> {
    if object.len() != allowed.len() || object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(BackupErrorV2::MalformedPlaintext(detail));
    }
    Ok(())
}

fn field_str<'a>(
    object: &'a Map<String, Value>,
    field: &'static str,
) -> Result<&'a str, BackupErrorV2> {
    object
        .get(field)
        .and_then(Value::as_str)
        .ok_or(BackupErrorV2::MalformedPlaintext(field))
}

fn field_u64(object: &Map<String, Value>, field: &'static str) -> Result<u64, BackupErrorV2> {
    object
        .get(field)
        .and_then(Value::as_u64)
        .ok_or(BackupErrorV2::MalformedPlaintext(field))
}

fn field_array<'a>(
    object: &'a Map<String, Value>,
    field: &'static str,
) -> Result<&'a Vec<Value>, BackupErrorV2> {
    object
        .get(field)
        .and_then(Value::as_array)
        .ok_or(BackupErrorV2::MalformedPlaintext(field))
}

fn require_uuid(value: &str, detail: &'static str) -> Result<(), BackupErrorV2> {
    match Uuid::parse_str(value) {
        Ok(parsed) if parsed.to_string() == value => Ok(()),
        _ => Err(BackupErrorV2::MalformedPlaintext(detail)),
    }
}

fn require_b64_len(
    value: &str,
    expected: usize,
    detail: &'static str,
) -> Result<(), BackupErrorV2> {
    let decoded =
        decode_base64url_strict_v2(value).map_err(|_| BackupErrorV2::MalformedPlaintext(detail))?;
    if decoded.len() != expected {
        return Err(BackupErrorV2::MalformedPlaintext(detail));
    }
    Ok(())
}

/// Private-key encoding is not pinned by §10.1 (seed vs expanded form), so only
/// a non-empty base64url value is enforced here; the golden pins the concrete
/// bytes used by the reference implementation.
fn require_b64_nonempty(value: &str, detail: &'static str) -> Result<(), BackupErrorV2> {
    let decoded =
        decode_base64url_strict_v2(value).map_err(|_| BackupErrorV2::MalformedPlaintext(detail))?;
    if decoded.is_empty() {
        return Err(BackupErrorV2::MalformedPlaintext(detail));
    }
    Ok(())
}

fn require_nullable_b64_32(value: &Value, detail: &'static str) -> Result<(), BackupErrorV2> {
    match value {
        Value::Null => Ok(()),
        Value::String(raw) => require_b64_len(raw, 32, detail),
        _ => Err(BackupErrorV2::MalformedPlaintext(detail)),
    }
}

fn validate_ratchet_state_v2(
    state: &Value,
    session: &Map<String, Value>,
) -> Result<(), BackupErrorV2> {
    let object = state
        .as_object()
        .ok_or(BackupErrorV2::MalformedPlaintext("ratchetState"))?;
    exact_keys(object, STATE_KEYS, "ratchetState fields")?;
    if field_u64(object, "version")? != 2 {
        return Err(BackupErrorV2::MalformedPlaintext("ratchetState version"));
    }
    let session_id = field_str(object, "sessionIdBase64Url")?;
    require_b64_len(session_id, 32, "ratchetState.sessionIdBase64Url")?;
    if session_id != field_str(session, "sessionIdBase64Url")? {
        return Err(BackupErrorV2::MalformedPlaintext(
            "ratchetState sessionId does not match the session",
        ));
    }
    for field in [
        "initiatorDeviceUuid",
        "initiatorKeyEpochId",
        "responderKeyEpochId",
    ] {
        let value = field_str(object, field)?;
        require_uuid(value, "ratchetState uuid")?;
        if value != field_str(session, field)? {
            return Err(BackupErrorV2::MalformedPlaintext(
                "ratchetState epoch/device binding",
            ));
        }
    }
    for field in ["rootKey", "dhSelfPrivate", "dhSelfPublic"] {
        require_b64_len(field_str(object, field)?, 32, "ratchetState 32-byte key")?;
    }
    for field in ["dhPeerPublic", "sendChainKey", "recvChainKey"] {
        let value = object
            .get(field)
            .ok_or(BackupErrorV2::MalformedPlaintext(field))?;
        require_nullable_b64_32(value, "ratchetState nullable 32-byte key")?;
    }
    for field in ["sendN", "recvN", "pn"] {
        field_u64(object, field)?;
    }
    let skipped = field_array(object, "skipped")?;
    if skipped.len() > MAX_SKIPPED_KEYS_V2 {
        return Err(BackupErrorV2::TooLarge("skipped keys"));
    }
    for entry in skipped {
        let entry = entry
            .as_object()
            .ok_or(BackupErrorV2::MalformedPlaintext("skipped entry"))?;
        exact_keys(entry, SKIPPED_KEYS, "skipped entry fields")?;
        require_b64_len(field_str(entry, "dhPublic")?, 32, "skipped.dhPublic")?;
        require_b64_len(field_str(entry, "messageKey")?, 32, "skipped.messageKey")?;
        field_u64(entry, "n")?;
    }
    Ok(())
}

pub(super) fn validate_sessions_v2(sessions: &[Value]) -> Result<(), BackupErrorV2> {
    if sessions.len() > MAX_SESSIONS_PER_EPOCH_V2 {
        return Err(BackupErrorV2::TooLarge("sessions per epoch"));
    }
    for session in sessions {
        let object = session
            .as_object()
            .ok_or(BackupErrorV2::MalformedPlaintext("conversationSession"))?;
        exact_keys(object, SESSION_KEYS, "conversationSession fields")?;
        for field in [
            "ownDeviceUuid",
            "conversationUuid",
            "peerUserUuid",
            "peerDeviceUuid",
            "initiatorDeviceUuid",
            "initiatorKeyEpochId",
            "responderKeyEpochId",
        ] {
            require_uuid(field_str(object, field)?, "conversationSession uuid")?;
        }
        require_b64_len(
            field_str(object, "sessionIdBase64Url")?,
            32,
            "conversationSession.sessionIdBase64Url",
        )?;
        let encoded = field_str(object, "ratchetStateBase64Url")?;
        if encoded.len() > MAX_SESSION_STATE_BYTES_V2 {
            return Err(BackupErrorV2::TooLarge("ratchetStateBase64Url"));
        }
        let state_bytes = decode_base64url_strict_v2(encoded)
            .map_err(|_| BackupErrorV2::MalformedPlaintext("ratchetStateBase64Url"))?;
        let state: Value = serde_json::from_slice(&state_bytes)
            .map_err(|_| BackupErrorV2::MalformedPlaintext("ratchetStateBase64Url"))?;
        let canonical = canonical_json_v2_bytes(&state)
            .map_err(|_| BackupErrorV2::MalformedPlaintext("ratchetStateBase64Url"))?;
        if canonical != state_bytes {
            return Err(BackupErrorV2::MalformedPlaintext(
                "ratchetStateBase64Url is not canonical JSON",
            ));
        }
        validate_ratchet_state_v2(&state, object)?;
    }
    Ok(())
}

/// Validate the §10.1 AEAD plaintext `{primaryKeyEpochId, keyEpochs}`.
///
/// Strict field sets, canonical `ratchetStateBase64Url`, the D60 skipped cap
/// and the D62 byte/session limits are enforced. The epoch-set hash is not
/// recomputed here; [`epoch_set_hash_v2`] does that from the same fields.
///
/// # Errors
///
/// [`BackupErrorV2::MalformedPlaintext`] or [`BackupErrorV2::TooLarge`].
pub fn validate_backup_plaintext_v2(plaintext: &Value) -> Result<(), BackupErrorV2> {
    let object = plaintext
        .as_object()
        .ok_or(BackupErrorV2::MalformedPlaintext(
            "plaintext must be an object",
        ))?;
    exact_keys(
        object,
        &["primaryKeyEpochId", "keyEpochs"],
        "plaintext fields",
    )?;
    require_uuid(field_str(object, "primaryKeyEpochId")?, "primaryKeyEpochId")?;
    let epochs = field_array(object, "keyEpochs")?;
    for epoch in epochs {
        let epoch = epoch
            .as_object()
            .ok_or(BackupErrorV2::MalformedPlaintext("keyEpoch"))?;
        exact_keys(epoch, EPOCH_KEYS, "keyEpoch fields")?;
        require_uuid(field_str(epoch, "keyEpochId")?, "keyEpochId")?;
        require_epoch_status(field_str(epoch, "status")?)
            .map_err(|_| BackupErrorV2::MalformedPlaintext("keyEpoch status"))?;
        require_b64_len(
            field_str(epoch, "rootKeyBase64Url")?,
            32,
            "rootKeyBase64Url",
        )?;
        require_b64_nonempty(
            field_str(epoch, "accountIdentityEd25519PrivateKeyBase64Url")?,
            "accountIdentityEd25519PrivateKeyBase64Url",
        )?;
        require_b64_nonempty(
            field_str(epoch, "accountIdentityMlDsa65PrivateKeyBase64Url")?,
            "accountIdentityMlDsa65PrivateKeyBase64Url",
        )?;
        require_b64_len(
            field_str(epoch, "accountIdentityEd25519PublicKeyBase64Url")?,
            32,
            "accountIdentityEd25519PublicKeyBase64Url",
        )?;
        require_b64_len(
            field_str(epoch, "accountIdentityMlDsa65PublicKeyBase64Url")?,
            1952,
            "accountIdentityMlDsa65PublicKeyBase64Url",
        )?;
        let sessions = field_array(epoch, "conversationSessions")?;
        validate_sessions_v2(sessions)?;
        if canonical_json_v2_bytes(&Value::Object(epoch.clone()))
            .map_err(|_| BackupErrorV2::MalformedPlaintext("keyEpoch"))?
            .len()
            > MAX_BACKUP_EPOCH_BYTES_V2
        {
            return Err(BackupErrorV2::TooLarge("keyEpoch canonical bytes"));
        }
    }
    if canonical_json_v2_bytes(plaintext)
        .map_err(|_| BackupErrorV2::MalformedPlaintext("plaintext"))?
        .len()
        > MAX_BACKUP_PLAINTEXT_BYTES_V2
    {
        return Err(BackupErrorV2::TooLarge("backup plaintext"));
    }
    Ok(())
}
