//! Key backup v2: the §10.1 record and its AEAD plaintext (`FCS2-3b-2`).
//!
//! Build and open are pure: the passphrase is the caller's, salt and nonce are
//! supplied (or drawn through [`SecureRandom`]), and the Argon2id call lives in
//! `fscp_crypto::v2::backup`. The record round-trips byte-for-byte against the
//! spec-derived harness golden (`tools/fscp_harness/goldens/backup_v2.json`).
//!
//! # What the plaintext covers (D11/U1/D58)
//!
//! | Material | In the backup | After recovery |
//! | --- | --- | --- |
//! | epoch `rootKey` | yes | usable |
//! | account identity Ed25519 + ML-DSA-65 private halves | yes | usable, both halves |
//! | 1:1 `conversationSessions` (ratchet state, both epochs) | yes | own sessions send, old-device sessions decrypt |
//! | organizer state | **no** | re-wrap §13 from another active device; else accepted loss |
//! | group sender keys | **no** | never restored (D13) |
//! | own-sent per-message `bodyKey` | **no** | accepted loss (§3.1) |
//! | device signing / pre-key private halves | **no** | accepted loss (D58) |
//!
//! The build surface has no parameter for the last four rows, so they cannot
//! leak into the plaintext by accident; [`crate::v2::backup_tests`] pins the
//! exact field sets.
//!
//! # Not in this module
//!
//! CAS, the revision pin and the fresh-install watermark are
//! [`super::backup_sync`]; merge and the D62/D66 budget are
//! [`super::backup_merge`]/[`super::backup_budget`]; the recovery record is
//! [`super::recovery`]. Persistence and transport stay with the host.

use fscp_core::v2::{
    ARGON2_SALT_BYTES_V2, BackupAadInputV2, BackupErrorV2, BackupKdfParamsV2, EpochSetEntryV2,
    MAX_BACKUP_BYTES_V2, backup_aad_v2, canonical_json_v2_bytes, decode_base64url_strict_v2,
    encode_base64url_v2, epoch_set_hash_v2, parse_created_at_v2, validate_backup_plaintext_v2,
};
use fscp_crypto::v2::{
    AEAD_NONCE_BYTES, RootKey, SecureRandom, V2CryptoError, aead_decrypt_v2, aead_encrypt_v2,
    derive_backup_key_v2, random_bytes_v2,
};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::v2::error::{BackupOpenError, BackupSealError};
use crate::v2::session::FscpV2SessionState;

/// `version` and `backupFormatVersion` of a v2 record (§10.1).
pub const BACKUP_FORMAT_VERSION_V2: u64 = 2;
/// Convenience re-export: the outer record cap (§10.1, D62).
pub const FSCP_V2_MAX_BACKUP_BYTES: usize = MAX_BACKUP_BYTES_V2;

const RECORD_KEYS: &[&str] = &[
    "aead",
    "backupFormatVersion",
    "backupKeyId",
    "backupRevision",
    "ciphertextBase64Url",
    "createdAt",
    "epochSetHashBase64Url",
    "epochSetRevision",
    "kdf",
    "primaryKeyEpochId",
    "updatedAt",
    "userUuid",
    "version",
];
const KDF_KEYS: &[&str] = &[
    "iterations",
    "memoryKiB",
    "name",
    "parallelism",
    "saltBase64Url",
];
const AEAD_KEYS: &[&str] = &["name", "nonceBase64Url"];
const PLAINTEXT_KEYS: &[&str] = &["keyEpochs", "primaryKeyEpochId"];
/// Placeholder for secret material in a derived-free `Debug`.
const REDACTED: &str = "<redacted>";

/// `status` of one `keyEpochs[]` entry (§10.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BackupEpochStatusV2 {
    /// The epoch messages are currently sealed with.
    Active,
    /// The epoch cannot be opened until it is recovered.
    Locked,
    /// The epoch was restored from a backup.
    Recovered,
    /// The epoch is kept for history only.
    Retired,
}

impl BackupEpochStatusV2 {
    /// The wire literal.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Locked => "locked",
            Self::Recovered => "recovered",
            Self::Retired => "retired",
        }
    }

    /// Parse the wire literal.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "active" => Some(Self::Active),
            "locked" => Some(Self::Locked),
            "recovered" => Some(Self::Recovered),
            "retired" => Some(Self::Retired),
            _ => None,
        }
    }
}

/// Account identity halves of one epoch, as stored in the plaintext.
///
/// Private halves are raw bytes; the caller owns them (sealed vault/native
/// secure store) and hands them here only while sealing.
#[derive(Debug, Clone, Copy)]
pub struct BackupAccountIdentityKeysV2<'a> {
    /// Ed25519 private half (seed or expanded form; §10.1 does not pin it).
    pub ed25519_private_key: &'a [u8],
    /// ML-DSA-65 private half.
    pub ml_dsa65_private_key: &'a [u8],
    /// Ed25519 public half (32 bytes).
    pub ed25519_public_key: &'a [u8],
    /// ML-DSA-65 public half (1952 bytes).
    pub ml_dsa65_public_key: &'a [u8],
}

/// One `conversationSessions[]` record built from a live directed session.
///
/// The enclosing epoch group is the *local user's* epoch: a locally initiated
/// session must carry it as `initiatorKeyEpochId`, a peer-initiated one as
/// `responderKeyEpochId` (§10.1). [`build_backup_plaintext_v2`] enforces that.
pub struct BackupSessionEntryV2<'a> {
    /// Device that owns the session state (`ownDeviceUuid`).
    pub own_device_uuid: Uuid,
    /// DM `conversationUuid`.
    pub conversation_uuid: Uuid,
    /// Peer user.
    pub peer_user_uuid: Uuid,
    /// Peer device.
    pub peer_device_uuid: Uuid,
    /// Live session; its §10.1 ratchet state and D36 context are exported.
    pub session: &'a FscpV2SessionState,
}

impl BackupSessionEntryV2<'_> {
    /// The §10.1 session object, including both directions' epochs.
    ///
    /// # Errors
    ///
    /// [`BackupSealError`] when the ratchet state cannot be encoded within the
    /// 96 KiB encoded cap.
    pub fn to_json_v2(&self) -> Result<Value, BackupSealError> {
        let state = self.session.ratchet_state_base64url_v2().map_err(|_| {
            BackupSealError::Plaintext(BackupErrorV2::TooLarge("ratchetStateBase64Url"))
        })?;
        Ok(json!({
            "ownDeviceUuid": self.own_device_uuid.to_string(),
            "conversationUuid": self.conversation_uuid.to_string(),
            "peerUserUuid": self.peer_user_uuid.to_string(),
            "peerDeviceUuid": self.peer_device_uuid.to_string(),
            "sessionIdBase64Url": self.session.session_id(),
            "initiatorDeviceUuid": self.session.initiator_device_uuid().to_string(),
            "initiatorKeyEpochId": self
                .session
                .key_epoch_id_for(crate::v2::session::FscpV2SessionRole::Initiator)
                .to_string(),
            "responderKeyEpochId": self
                .session
                .key_epoch_id_for(crate::v2::session::FscpV2SessionRole::Responder)
                .to_string(),
            "ratchetStateBase64Url": state,
        }))
    }
}

/// One epoch of the backup plaintext.
pub struct BackupEpochInputV2<'a> {
    /// Local user's epoch this group belongs to.
    pub key_epoch_id: Uuid,
    /// Epoch lifecycle status.
    pub status: BackupEpochStatusV2,
    /// Epoch root key.
    pub root_key: &'a RootKey,
    /// Account identity private and public halves.
    pub identity: BackupAccountIdentityKeysV2<'a>,
    /// Directed sessions filed under this epoch.
    pub sessions: Vec<BackupSessionEntryV2<'a>>,
}

/// Build the §10.1 plaintext `{primaryKeyEpochId, keyEpochs}`.
///
/// `keyEpochs` is sorted by `keyEpochId`; `conversationSessions` keeps the
/// caller's order, so a sealed record reproduces the exact plaintext it was
/// given (the merge sorts its union itself). The result is validated against
/// §10.1 including the D62 limits.
///
/// # Errors
///
/// [`BackupSealError::SessionEpochMismatch`] when a session does not bind its
/// group's epoch, [`BackupSealError::Plaintext`] for a limit/shape violation and
/// [`BackupSealError::Malformed`] for an unencodable input.
pub fn build_backup_plaintext_v2(
    primary_key_epoch_id: Uuid,
    epochs: &[BackupEpochInputV2<'_>],
) -> Result<Value, BackupSealError> {
    let mut epoch_values = Vec::with_capacity(epochs.len());
    for epoch in epochs {
        let mut sessions = Vec::with_capacity(epoch.sessions.len());
        for entry in &epoch.sessions {
            let initiator_device = entry.session.initiator_device_uuid();
            let own_epoch = if initiator_device == entry.own_device_uuid {
                entry
                    .session
                    .key_epoch_id_for(crate::v2::session::FscpV2SessionRole::Initiator)
            } else {
                entry
                    .session
                    .key_epoch_id_for(crate::v2::session::FscpV2SessionRole::Responder)
            };
            if own_epoch != epoch.key_epoch_id {
                return Err(BackupSealError::SessionEpochMismatch {
                    key_epoch_id: epoch.key_epoch_id.to_string(),
                    session: entry.session.session_id().to_owned(),
                });
            }
            sessions.push(entry.to_json_v2()?);
        }
        epoch_values.push(json!({
            "keyEpochId": epoch.key_epoch_id.to_string(),
            "status": epoch.status.as_str(),
            "rootKeyBase64Url": encode_base64url_v2(epoch.root_key.as_bytes()),
            "accountIdentityEd25519PrivateKeyBase64Url": encode_base64url_v2(
                epoch.identity.ed25519_private_key,
            ),
            "accountIdentityMlDsa65PrivateKeyBase64Url": encode_base64url_v2(
                epoch.identity.ml_dsa65_private_key,
            ),
            "accountIdentityEd25519PublicKeyBase64Url": encode_base64url_v2(
                epoch.identity.ed25519_public_key,
            ),
            "accountIdentityMlDsa65PublicKeyBase64Url": encode_base64url_v2(
                epoch.identity.ml_dsa65_public_key,
            ),
            "conversationSessions": sessions,
        }));
    }
    let plaintext = json!({
        "primaryKeyEpochId": primary_key_epoch_id.to_string(),
        "keyEpochs": epoch_values,
    });
    let plaintext = normalize_backup_plaintext_v2(&plaintext)?;
    validate_backup_plaintext_v2(&plaintext).map_err(BackupSealError::Plaintext)?;
    Ok(plaintext)
}

/// Sort `keyEpochs` by `keyEpochId`.
///
/// Only the epoch order is normalized: the §10.1 commitment sorts its entries,
/// while `conversationSessions` order is preserved so a sealed record reproduces
/// the exact plaintext bytes it was given (foreign session objects survive
/// byte-equal). [`super::backup_merge`] sorts sessions itself when it builds a
/// union.
///
/// Limits are not checked here: [`open_backup_v2`]/[`seal_backup_v2`] validate,
/// and [`super::backup_budget`] must be able to sort an over-budget union.
///
/// # Errors
///
/// [`BackupSealError::Malformed`] when the plaintext is missing a sort field.
pub fn normalize_backup_plaintext_v2(plaintext: &Value) -> Result<Value, BackupSealError> {
    let mut normalized = plaintext.clone();
    let object = normalized
        .as_object_mut()
        .ok_or(BackupSealError::Malformed("plaintext must be an object"))?;
    let epochs = object
        .get_mut("keyEpochs")
        .and_then(Value::as_array_mut)
        .ok_or(BackupSealError::Malformed("keyEpochs must be an array"))?;
    epochs.sort_by_cached_key(|epoch| {
        epoch
            .get("keyEpochId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    });
    Ok(normalized)
}

/// Public epoch fields of the §10.1 commitment, extracted from a plaintext.
///
/// # Errors
///
/// [`BackupErrorV2`] when an epoch/scalar field is missing or malformed.
pub fn epoch_set_entries_v2(plaintext: &Value) -> Result<Vec<EpochEntryOwnedV2>, BackupErrorV2> {
    let epochs = backup_plaintext_epochs_v2(plaintext)?;
    let mut entries = Vec::with_capacity(epochs.len());
    for epoch in epochs {
        let field = |name: &str| {
            epoch
                .get(name)
                .and_then(Value::as_str)
                .ok_or(BackupErrorV2::MalformedPlaintext("keyEpoch field"))
        };
        entries.push(EpochEntryOwnedV2 {
            key_epoch_id: field("keyEpochId")?.to_owned(),
            status: field("status")?.to_owned(),
            ed25519_public_key_base64_url: field("accountIdentityEd25519PublicKeyBase64Url")?
                .to_owned(),
            ml_dsa65_public_key_base64_url: field("accountIdentityMlDsa65PublicKeyBase64Url")?
                .to_owned(),
        });
    }
    entries.sort_by(|left, right| left.key_epoch_id.cmp(&right.key_epoch_id));
    Ok(entries)
}

/// The §10.1 commitment entry, owned so the hash input can borrow it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpochEntryOwnedV2 {
    /// `keyEpochId`.
    pub key_epoch_id: String,
    /// `status`.
    pub status: String,
    /// Account identity Ed25519 public half.
    pub ed25519_public_key_base64_url: String,
    /// Account identity ML-DSA-65 public half.
    pub ml_dsa65_public_key_base64_url: String,
}

impl EpochEntryOwnedV2 {
    fn as_borrowed(&self) -> EpochSetEntryV2<'_> {
        EpochSetEntryV2 {
            key_epoch_id: &self.key_epoch_id,
            status: &self.status,
            ed25519_public_key_base64_url: &self.ed25519_public_key_base64_url,
            ml_dsa65_public_key_base64_url: &self.ml_dsa65_public_key_base64_url,
        }
    }
}

/// `epochSetHashBase64Url` recomputed from the plaintext's own epochs (§10.1).
///
/// # Errors
///
/// [`BackupErrorV2`] for a malformed epoch or commitment field.
pub fn epoch_set_hash_for_plaintext_v2(plaintext: &Value) -> Result<String, BackupErrorV2> {
    let primary = backup_plaintext_primary_key_epoch_id_v2(plaintext)?;
    let entries = epoch_set_entries_v2(plaintext)?;
    let borrowed: Vec<EpochSetEntryV2<'_>> =
        entries.iter().map(EpochEntryOwnedV2::as_borrowed).collect();
    epoch_set_hash_v2(&primary.to_string(), &borrowed)
}

/// `{primaryKeyEpochId, epochSetRevision, keyEpochs}` manifest of a `PUT`
/// key-backup body (D45), derived from the plaintext.
///
/// # Errors
///
/// [`BackupErrorV2`] for a malformed epoch or commitment field.
pub fn epoch_set_manifest_v2(
    plaintext: &Value,
    epoch_set_revision: u64,
) -> Result<Value, BackupErrorV2> {
    let primary = backup_plaintext_primary_key_epoch_id_v2(plaintext)?;
    let entries = epoch_set_entries_v2(plaintext)?;
    let key_epochs: Vec<Value> = entries
        .iter()
        .map(|entry| {
            json!({
                "keyEpochId": entry.key_epoch_id,
                "status": entry.status,
                "accountIdentityEd25519PublicKeyBase64Url": entry.ed25519_public_key_base64_url,
                "accountIdentityMlDsa65PublicKeyBase64Url": entry.ml_dsa65_public_key_base64_url,
            })
        })
        .collect();
    Ok(json!({
        "primaryKeyEpochId": primary.to_string(),
        "epochSetRevision": epoch_set_revision,
        "keyEpochs": key_epochs,
    }))
}

/// `primaryKeyEpochId` of a plaintext, canonical lowercase UUID.
///
/// # Errors
///
/// [`BackupErrorV2`] when missing or not a canonical UUID.
pub fn backup_plaintext_primary_key_epoch_id_v2(plaintext: &Value) -> Result<Uuid, BackupErrorV2> {
    let raw = plaintext
        .get("primaryKeyEpochId")
        .and_then(Value::as_str)
        .ok_or(BackupErrorV2::MalformedPlaintext("primaryKeyEpochId"))?;
    parse_lower_uuid(raw).ok_or(BackupErrorV2::MalformedPlaintext("primaryKeyEpochId"))
}

/// `keyEpochs` array of a plaintext.
///
/// # Errors
///
/// [`BackupErrorV2`] when missing or not an array.
pub fn backup_plaintext_epochs_v2(plaintext: &Value) -> Result<&Vec<Value>, BackupErrorV2> {
    plaintext
        .get("keyEpochs")
        .and_then(Value::as_array)
        .ok_or(BackupErrorV2::MalformedPlaintext("keyEpochs"))
}

/// `kdf` object of §10.1/§10.2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupKdfMetadataV2 {
    /// `kdf.name` (only `argon2id` is accepted).
    pub name: String,
    /// `kdf.memoryKiB`.
    pub memory_kib: u32,
    /// `kdf.iterations`.
    pub iterations: u32,
    /// `kdf.parallelism`.
    pub parallelism: u32,
    /// `kdf.saltBase64Url` (16 bytes).
    pub salt_base64_url: String,
}

impl BackupKdfMetadataV2 {
    /// Borrowed view for [`backup_aad_v2`].
    #[must_use]
    pub fn params_v2(&self) -> BackupKdfParamsV2<'_> {
        BackupKdfParamsV2 {
            name: &self.name,
            memory_kib: self.memory_kib,
            iterations: self.iterations,
            parallelism: self.parallelism,
            salt_base64_url: &self.salt_base64_url,
        }
    }
}

/// `aead` object of §10.1/§10.2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupAeadMetadataV2 {
    /// `aead.name` (only `xchacha20-poly1305` is accepted).
    pub name: String,
    /// `aead.nonceBase64Url` (24 bytes).
    pub nonce_base64_url: String,
}

/// Salt/nonce/KDF inputs of one seal.
///
/// Salt and nonce are caller-supplied so the golden vector is reproducible;
/// use [`Self::generate_backup`] / [`Self::generate_recovery`] for fresh ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupSealParamsV2 {
    /// `kdf.memoryKiB`.
    pub memory_kib: u32,
    /// `kdf.iterations`.
    pub iterations: u32,
    /// `kdf.parallelism`.
    pub parallelism: u32,
    /// 16-byte Argon2id salt.
    pub salt: [u8; ARGON2_SALT_BYTES_V2],
    /// 24-byte XChaCha20-Poly1305 nonce.
    pub nonce: [u8; AEAD_NONCE_BYTES],
}

impl BackupSealParamsV2 {
    /// §10.1 defaults: 64 MiB, 3 iterations, parallelism 1.
    #[must_use]
    pub const fn backup_defaults(
        salt: [u8; ARGON2_SALT_BYTES_V2],
        nonce: [u8; AEAD_NONCE_BYTES],
    ) -> Self {
        Self {
            memory_kib: 65_536,
            iterations: 3,
            parallelism: 1,
            salt,
            nonce,
        }
    }

    /// §10.2 defaults: 64 MiB, 4 iterations, parallelism 1.
    #[must_use]
    pub const fn recovery_defaults(
        salt: [u8; ARGON2_SALT_BYTES_V2],
        nonce: [u8; AEAD_NONCE_BYTES],
    ) -> Self {
        Self {
            memory_kib: 65_536,
            iterations: 4,
            parallelism: 1,
            salt,
            nonce,
        }
    }

    /// Fresh salt + nonce from the caller's CSPRNG, backup defaults.
    ///
    /// # Errors
    ///
    /// [`V2CryptoError::RandomSource`] when the source fails.
    pub fn generate_backup<R>(rng: &mut R) -> Result<Self, V2CryptoError>
    where
        R: SecureRandom + ?Sized,
    {
        let salt = random_bytes_v2::<ARGON2_SALT_BYTES_V2, R>(rng)?;
        let nonce = random_bytes_v2::<AEAD_NONCE_BYTES, R>(rng)?;
        Ok(Self::backup_defaults(salt, nonce))
    }

    /// Fresh salt + nonce from the caller's CSPRNG, recovery defaults.
    ///
    /// # Errors
    ///
    /// [`V2CryptoError::RandomSource`] when the source fails.
    pub fn generate_recovery<R>(rng: &mut R) -> Result<Self, V2CryptoError>
    where
        R: SecureRandom + ?Sized,
    {
        let salt = random_bytes_v2::<ARGON2_SALT_BYTES_V2, R>(rng)?;
        let nonce = random_bytes_v2::<AEAD_NONCE_BYTES, R>(rng)?;
        Ok(Self::recovery_defaults(salt, nonce))
    }

    fn kdf_metadata_v2(&self) -> BackupKdfMetadataV2 {
        BackupKdfMetadataV2 {
            name: fscp_core::v2::BACKUP_KDF_NAME_V2.to_owned(),
            memory_kib: self.memory_kib,
            iterations: self.iterations,
            parallelism: self.parallelism,
            salt_base64_url: encode_base64url_v2(&self.salt),
        }
    }

    fn aead_metadata_v2(&self) -> BackupAeadMetadataV2 {
        BackupAeadMetadataV2 {
            name: fscp_core::v2::BACKUP_AEAD_NAME_V2.to_owned(),
            nonce_base64_url: encode_base64url_v2(&self.nonce),
        }
    }
}

/// Strict parse of a §10.1 `UserE2EKeyBackup` outer record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupRecordV2 {
    /// `backupRevision`.
    pub backup_revision: u64,
    /// `backupKeyId`.
    pub backup_key_id: Uuid,
    /// `userUuid`.
    pub user_uuid: Uuid,
    /// `primaryKeyEpochId`.
    pub primary_key_epoch_id: Uuid,
    /// `epochSetRevision`.
    pub epoch_set_revision: u64,
    /// `epochSetHashBase64Url`.
    pub epoch_set_hash_base64_url: String,
    /// KDF metadata.
    pub kdf: BackupKdfMetadataV2,
    /// AEAD metadata.
    pub aead: BackupAeadMetadataV2,
    /// `ciphertextBase64Url`.
    pub ciphertext_base64_url: String,
    /// `createdAt`.
    pub created_at: String,
    /// `updatedAt`.
    pub updated_at: String,
}

impl BackupRecordV2 {
    /// Parse the outer record, rejecting v1, unknown fields and bad metadata.
    ///
    /// # Errors
    ///
    /// [`BackupOpenError::UnsupportedVersion`] for a v1/other record,
    /// [`BackupOpenError::Limit`] above 12 MiB canonical and
    /// [`BackupOpenError::Malformed`] for any structural problem.
    pub fn from_json_v2(value: &Value) -> Result<Self, BackupOpenError> {
        require_record_version_v2(value)?;
        let object = exact_object(value, RECORD_KEYS)?;
        require_version(object, "backupFormatVersion")?;
        if field_u64(object, "version")? != BACKUP_FORMAT_VERSION_V2 {
            return Err(BackupOpenError::UnsupportedVersion);
        }
        let kdf = parse_kdf(object)?;
        let aead = parse_aead(object)?;
        let record = Self {
            backup_revision: field_u64(object, "backupRevision")?,
            backup_key_id: field_uuid(object, "backupKeyId")?,
            user_uuid: field_uuid(object, "userUuid")?,
            primary_key_epoch_id: field_uuid(object, "primaryKeyEpochId")?,
            epoch_set_revision: field_u64(object, "epochSetRevision")?,
            epoch_set_hash_base64_url: field_string(object, "epochSetHashBase64Url")?.to_owned(),
            kdf,
            aead,
            ciphertext_base64_url: field_string(object, "ciphertextBase64Url")?.to_owned(),
            created_at: field_timestamp(object, "createdAt")?.to_owned(),
            updated_at: field_timestamp(object, "updatedAt")?.to_owned(),
        };
        record.check_metadata_v2(false)?;
        if require_b64_len(&record.ciphertext_base64_url, None).is_err() {
            return Err(BackupOpenError::Malformed("ciphertextBase64Url"));
        }
        if canonical_len(value)? > FSCP_V2_MAX_BACKUP_BYTES {
            return Err(BackupOpenError::Limit("backup record"));
        }
        Ok(record)
    }

    /// The §10.1 AAD line of this record (with `kdf.*`/`aead.name`).
    ///
    /// # Errors
    ///
    /// [`BackupOpenError`] when a KDF/AEAD field or UUID is malformed.
    pub fn aad_v2(&self) -> Result<String, BackupOpenError> {
        let user_uuid = self.user_uuid.to_string();
        let backup_key_id = self.backup_key_id.to_string();
        let primary = self.primary_key_epoch_id.to_string();
        backup_aad_v2(&BackupAadInputV2 {
            user_uuid: &user_uuid,
            backup_revision: self.backup_revision,
            backup_key_id: &backup_key_id,
            primary_key_epoch_id: &primary,
            epoch_set_revision: self.epoch_set_revision,
            epoch_set_hash_base64_url: &self.epoch_set_hash_base64_url,
            kdf: self.kdf.params_v2(),
            aead_name: &self.aead.name,
        })
        .map_err(BackupOpenError::from)
    }

    /// Wire object of the record.
    #[must_use]
    pub fn to_json_v2(&self) -> Value {
        json!({
            "version": BACKUP_FORMAT_VERSION_V2,
            "backupFormatVersion": BACKUP_FORMAT_VERSION_V2,
            "backupRevision": self.backup_revision,
            "backupKeyId": self.backup_key_id.to_string(),
            "userUuid": self.user_uuid.to_string(),
            "primaryKeyEpochId": self.primary_key_epoch_id.to_string(),
            "epochSetRevision": self.epoch_set_revision,
            "epochSetHashBase64Url": self.epoch_set_hash_base64_url,
            "kdf": {
                "name": self.kdf.name,
                "memoryKiB": self.kdf.memory_kib,
                "iterations": self.kdf.iterations,
                "parallelism": self.kdf.parallelism,
                "saltBase64Url": self.kdf.salt_base64_url,
            },
            "aead": {
                "name": self.aead.name,
                "nonceBase64Url": self.aead.nonce_base64_url,
            },
            "ciphertextBase64Url": self.ciphertext_base64_url,
            "createdAt": self.created_at,
            "updatedAt": self.updated_at,
        })
    }

    /// Enforce the §10.1/§10.2 KDF and AEAD minimums before decrypt.
    fn check_metadata_v2(&self, recovery: bool) -> Result<(), BackupOpenError> {
        self.kdf
            .params_v2()
            .validate(recovery)
            .map_err(|error| match error {
                BackupErrorV2::KdfNotAllowed(field) => BackupOpenError::KdfNotAllowed(field),
                _ => BackupOpenError::KdfNotAllowed("kdf"),
            })?;
        if self.aead.name != fscp_core::v2::BACKUP_AEAD_NAME_V2 {
            return Err(BackupOpenError::KdfNotAllowed("aead.name"));
        }
        require_b64_len(&self.aead.nonce_base64_url, Some(AEAD_NONCE_BYTES))
            .map_err(|_| BackupOpenError::KdfNotAllowed("aead.nonceBase64Url"))?;
        Ok(())
    }
}

/// Input of one §10.1 seal.
#[derive(Clone, Copy)]
pub struct BackupSealInputV2<'a> {
    /// Validated plaintext `{primaryKeyEpochId, keyEpochs}`.
    pub plaintext: &'a Value,
    /// Backup passphrase (client-only, D40).
    pub passphrase: &'a str,
    /// `userUuid` the record belongs to.
    pub user_uuid: Uuid,
    /// `backupKeyId` identifying the record.
    pub backup_key_id: Uuid,
    /// `backupRevision` (`stored + 1` via CAS).
    pub backup_revision: u64,
    /// `epochSetRevision` decided by merge/bump.
    pub epoch_set_revision: u64,
    /// Salt/KDF/nonce inputs.
    pub seal: &'a BackupSealParamsV2,
    /// `createdAt`.
    pub created_at: &'a str,
    /// `updatedAt`.
    pub updated_at: &'a str,
}

impl core::fmt::Debug for BackupSealInputV2<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("BackupSealInputV2")
            .field("plaintext", &REDACTED)
            .field("passphrase", &REDACTED)
            .field("user_uuid", &self.user_uuid)
            .field("backup_key_id", &self.backup_key_id)
            .field("backup_revision", &self.backup_revision)
            .field("epoch_set_revision", &self.epoch_set_revision)
            .field("seal", &self.seal)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

/// Seal a validated plaintext into a §10.1 record.
///
/// The plaintext is normalized (epoch order only) and validated first, so an
/// invalid plaintext never reaches the wire. The `epochSetHashBase64Url` is
/// recomputed from the plaintext itself.
///
/// # Errors
///
/// [`BackupSealError::Plaintext`] for a §10.1/D62 violation,
/// [`BackupSealError::Crypto`] for a KDF/encryption failure and
/// [`BackupSealError::TooLarge`] above the 12 MiB outer cap.
pub fn seal_backup_v2(input: &BackupSealInputV2<'_>) -> Result<BackupRecordV2, BackupSealError> {
    let plaintext = normalize_backup_plaintext_v2(input.plaintext)?;
    validate_backup_plaintext_v2(&plaintext).map_err(BackupSealError::Plaintext)?;
    let primary = backup_plaintext_primary_key_epoch_id_v2(&plaintext)?;
    let epoch_set_hash_base64_url = epoch_set_hash_for_plaintext_v2(&plaintext)?;
    let aad = record_aad(
        &input.user_uuid.to_string(),
        input.backup_revision,
        &input.backup_key_id.to_string(),
        &primary.to_string(),
        input.epoch_set_revision,
        &epoch_set_hash_base64_url,
        input.seal,
    )?;
    let canonical = canonical_json_v2_bytes(&plaintext)
        .map_err(|_| BackupSealError::Malformed("plaintext has no canonical JSON form"))?;
    let ciphertext = aead_encrypt_v2(
        &*derive_backup_key_v2(
            input.passphrase,
            &input.seal.salt,
            input.seal.memory_kib,
            input.seal.iterations,
            input.seal.parallelism,
        )?,
        &input.seal.nonce,
        aad.as_bytes(),
        &canonical,
    )?;
    let record = BackupRecordV2 {
        backup_revision: input.backup_revision,
        backup_key_id: input.backup_key_id,
        user_uuid: input.user_uuid,
        primary_key_epoch_id: primary,
        epoch_set_revision: input.epoch_set_revision,
        epoch_set_hash_base64_url,
        kdf: input.seal.kdf_metadata_v2(),
        aead: input.seal.aead_metadata_v2(),
        ciphertext_base64_url: encode_base64url_v2(&ciphertext),
        created_at: seal_timestamp("createdAt", input.created_at)?.to_owned(),
        updated_at: seal_timestamp("updatedAt", input.updated_at)?.to_owned(),
    };
    if seal_canonical_len(&record.to_json_v2())? > FSCP_V2_MAX_BACKUP_BYTES {
        return Err(BackupSealError::TooLarge);
    }
    Ok(record)
}

fn record_aad(
    user_uuid: &str,
    backup_revision: u64,
    backup_key_id: &str,
    primary_key_epoch_id: &str,
    epoch_set_revision: u64,
    epoch_set_hash_base64_url: &str,
    seal: &BackupSealParamsV2,
) -> Result<String, BackupSealError> {
    let kdf = seal.kdf_metadata_v2();
    let aead = seal.aead_metadata_v2();
    backup_aad_v2(&BackupAadInputV2 {
        user_uuid,
        backup_revision,
        backup_key_id,
        primary_key_epoch_id,
        epoch_set_revision,
        epoch_set_hash_base64_url,
        kdf: kdf.params_v2(),
        aead_name: &aead.name,
    })
    .map_err(BackupSealError::Plaintext)
}

/// What the caller expects the record to be before spending Argon2id time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct BackupOpenExpectationV2 {
    /// Account that must own the record.
    pub user_uuid: Uuid,
    /// Expected `backupKeyId` (unlock-complete binding), when pinned.
    pub backup_key_id: Option<Uuid>,
    /// Expected `backupRevision` (unlock-complete binding), when pinned.
    pub backup_revision: Option<u64>,
    /// Expected `primaryKeyEpochId`, when pinned.
    pub primary_key_epoch_id: Option<Uuid>,
}

impl BackupOpenExpectationV2 {
    /// Only the owning user is pinned.
    #[must_use]
    pub const fn any(user_uuid: Uuid) -> Self {
        Self {
            user_uuid,
            backup_key_id: None,
            backup_revision: None,
            primary_key_epoch_id: None,
        }
    }

    /// Pin the unlock-complete binding fields.
    #[must_use]
    pub const fn pinned(
        user_uuid: Uuid,
        backup_key_id: Uuid,
        backup_revision: u64,
        primary_key_epoch_id: Uuid,
    ) -> Self {
        Self {
            user_uuid,
            backup_key_id: Some(backup_key_id),
            backup_revision: Some(backup_revision),
            primary_key_epoch_id: Some(primary_key_epoch_id),
        }
    }
}

/// A backup whose AEAD plaintext opened and passed every §10.1 check.
#[derive(PartialEq, Eq)]
pub struct OpenedBackupV2 {
    record: BackupRecordV2,
    record_json: Value,
    plaintext: Value,
    aad: String,
}

impl OpenedBackupV2 {
    /// Parsed outer record.
    #[must_use]
    pub fn record(&self) -> &BackupRecordV2 {
        &self.record
    }

    /// Exact outer record the server returned (for `unlock-complete`).
    #[must_use]
    pub fn record_json(&self) -> &Value {
        &self.record_json
    }

    /// Validated `{primaryKeyEpochId, keyEpochs}` plaintext.
    ///
    /// The value contains private keys: hand it straight to the sealed-vault
    /// adapter and never log or persist it in plaintext.
    #[must_use]
    pub fn plaintext(&self) -> &Value {
        &self.plaintext
    }

    /// AAD line the record was opened under.
    #[must_use]
    pub fn aad(&self) -> &str {
        &self.aad
    }

    /// Split into the parsed record and the plaintext.
    #[must_use]
    pub fn into_parts(self) -> (BackupRecordV2, Value) {
        (self.record, self.plaintext)
    }
}

impl core::fmt::Debug for OpenedBackupV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("OpenedBackupV2")
            .field("backup_key_id", &self.record.backup_key_id)
            .field("backup_revision", &self.record.backup_revision)
            .field("primary_key_epoch_id", &self.record.primary_key_epoch_id)
            .field("epoch_set_revision", &self.record.epoch_set_revision)
            .finish_non_exhaustive()
    }
}

/// Open a §10.1 record: metadata checks, Argon2id, AEAD, canonical plaintext,
/// limit/shape validation, `primaryKeyEpochId` equality and the commitment.
///
/// A v1 record fails with [`BackupOpenError::UnsupportedVersion`]; a wrong
/// passphrase fails with [`BackupOpenError::Decrypt`]. Both are decrypt-class
/// ([`BackupOpenError::is_decrypt_failure`]).
///
/// # Errors
///
/// [`BackupOpenError`] for any malformed, downgraded, tampered or mismatching
/// record.
pub fn open_backup_v2(
    record: &Value,
    passphrase: &str,
    expectation: &BackupOpenExpectationV2,
) -> Result<OpenedBackupV2, BackupOpenError> {
    let parsed = BackupRecordV2::from_json_v2(record)?;
    if parsed.user_uuid != expectation.user_uuid {
        return Err(BackupOpenError::UserMismatch);
    }
    if let Some(expected) = expectation.backup_key_id
        && parsed.backup_key_id != expected
    {
        return Err(BackupOpenError::ManifestMismatch("backupKeyId"));
    }
    if let Some(expected) = expectation.backup_revision
        && parsed.backup_revision != expected
    {
        return Err(BackupOpenError::RevisionMismatch {
            expected,
            found: parsed.backup_revision,
        });
    }
    if let Some(expected) = expectation.primary_key_epoch_id
        && parsed.primary_key_epoch_id != expected
    {
        return Err(BackupOpenError::EpochMismatch);
    }

    let salt = decode_base64url_strict_v2(&parsed.kdf.salt_base64_url)
        .map_err(|_| BackupOpenError::KdfNotAllowed("kdf.saltBase64Url"))?;
    let nonce = decode_base64url_strict_v2(&parsed.aead.nonce_base64_url)
        .map_err(|_| BackupOpenError::KdfNotAllowed("aead.nonceBase64Url"))?;
    let nonce: [u8; AEAD_NONCE_BYTES] = nonce
        .try_into()
        .map_err(|_| BackupOpenError::KdfNotAllowed("aead.nonceBase64Url"))?;
    let ciphertext = decode_base64url_strict_v2(&parsed.ciphertext_base64_url)
        .map_err(|_| BackupOpenError::Malformed("ciphertextBase64Url"))?;
    let aad = parsed.aad_v2()?;
    let key = derive_backup_key_v2(
        passphrase,
        &salt,
        parsed.kdf.memory_kib,
        parsed.kdf.iterations,
        parsed.kdf.parallelism,
    )?;
    let plaintext_bytes = aead_decrypt_v2(&key, &nonce, aad.as_bytes(), &ciphertext)
        .map_err(|_| BackupOpenError::Decrypt)?;
    let plaintext = finish_opened_plaintext(&plaintext_bytes, &parsed)?;
    Ok(OpenedBackupV2 {
        record: parsed,
        record_json: record.clone(),
        plaintext,
        aad,
    })
}

fn finish_opened_plaintext(
    plaintext_bytes: &[u8],
    record: &BackupRecordV2,
) -> Result<Value, BackupOpenError> {
    let plaintext: Value = serde_json::from_slice(plaintext_bytes)
        .map_err(|_| BackupOpenError::Malformed("plaintext is not JSON"))?;
    let canonical = canonical_json_v2_bytes(&plaintext)
        .map_err(|_| BackupOpenError::Malformed("plaintext has no canonical JSON form"))?;
    if canonical != plaintext_bytes {
        return Err(BackupOpenError::Malformed(
            "plaintext is not canonical JSON",
        ));
    }
    exact_object(&plaintext, PLAINTEXT_KEYS)?;
    validate_backup_plaintext_v2(&plaintext).map_err(BackupOpenError::from)?;
    if backup_plaintext_primary_key_epoch_id_v2(&plaintext)? != record.primary_key_epoch_id {
        return Err(BackupOpenError::EpochMismatch);
    }
    let recomputed = epoch_set_hash_for_plaintext_v2(&plaintext)?;
    if recomputed != record.epoch_set_hash_base64_url {
        return Err(BackupOpenError::ManifestMismatch("epochSetHashBase64Url"));
    }
    Ok(plaintext)
}

// ---------------------------------------------------------------------------
// Shared parsing helpers
// ---------------------------------------------------------------------------

pub(crate) fn exact_object<'a>(
    value: &'a Value,
    allowed: &[&str],
) -> Result<&'a Map<String, Value>, BackupOpenError> {
    let object = value
        .as_object()
        .ok_or(BackupOpenError::Malformed("value must be an object"))?;
    if object.len() != allowed.len() || object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(BackupOpenError::Malformed(
            "object has unknown or missing fields",
        ));
    }
    Ok(object)
}

pub(crate) fn parse_kdf(
    object: &Map<String, Value>,
) -> Result<BackupKdfMetadataV2, BackupOpenError> {
    let kdf = object
        .get("kdf")
        .ok_or(BackupOpenError::KdfNotAllowed("kdf"))?;
    let kdf = exact_object(kdf, KDF_KEYS).map_err(|_| BackupOpenError::KdfNotAllowed("kdf"))?;
    Ok(BackupKdfMetadataV2 {
        name: kdf
            .get("name")
            .and_then(Value::as_str)
            .ok_or(BackupOpenError::KdfNotAllowed("kdf.name"))?
            .to_owned(),
        memory_kib: field_u32(kdf, "memoryKiB")
            .map_err(|_| BackupOpenError::KdfNotAllowed("kdf.memoryKiB"))?,
        iterations: field_u32(kdf, "iterations")
            .map_err(|_| BackupOpenError::KdfNotAllowed("kdf.iterations"))?,
        parallelism: field_u32(kdf, "parallelism")
            .map_err(|_| BackupOpenError::KdfNotAllowed("kdf.parallelism"))?,
        salt_base64_url: kdf
            .get("saltBase64Url")
            .and_then(Value::as_str)
            .ok_or(BackupOpenError::KdfNotAllowed("kdf.saltBase64Url"))?
            .to_owned(),
    })
}

pub(crate) fn parse_aead(
    object: &Map<String, Value>,
) -> Result<BackupAeadMetadataV2, BackupOpenError> {
    let aead = object
        .get("aead")
        .ok_or(BackupOpenError::KdfNotAllowed("aead"))?;
    let aead = exact_object(aead, AEAD_KEYS).map_err(|_| BackupOpenError::KdfNotAllowed("aead"))?;
    Ok(BackupAeadMetadataV2 {
        name: aead
            .get("name")
            .and_then(Value::as_str)
            .ok_or(BackupOpenError::KdfNotAllowed("aead.name"))?
            .to_owned(),
        nonce_base64_url: aead
            .get("nonceBase64Url")
            .and_then(Value::as_str)
            .ok_or(BackupOpenError::KdfNotAllowed("aead.nonceBase64Url"))?
            .to_owned(),
    })
}

pub(crate) fn require_version(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<(), BackupOpenError> {
    match field_u64(object, field) {
        Ok(BACKUP_FORMAT_VERSION_V2) => Ok(()),
        _ => Err(BackupOpenError::UnsupportedVersion),
    }
}

/// Reject a v1/other record before the strict field set is checked, so the
/// failure is the §16 `Не удалось расшифровать` class instead of `malformed`.
pub(crate) fn require_record_version_v2(value: &Value) -> Result<(), BackupOpenError> {
    let object = value
        .as_object()
        .ok_or(BackupOpenError::Malformed("value must be an object"))?;
    match object.get("version") {
        Some(version) if version.as_u64() == Some(BACKUP_FORMAT_VERSION_V2) => Ok(()),
        _ => Err(BackupOpenError::UnsupportedVersion),
    }
}

pub(crate) fn field_string<'a>(
    object: &'a Map<String, Value>,
    field: &'static str,
) -> Result<&'a str, BackupOpenError> {
    object
        .get(field)
        .and_then(Value::as_str)
        .ok_or(BackupOpenError::Malformed(field))
}

pub(crate) fn field_u64(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<u64, BackupOpenError> {
    object
        .get(field)
        .and_then(Value::as_u64)
        .ok_or(BackupOpenError::Malformed(field))
}

pub(crate) fn field_u32(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<u32, BackupOpenError> {
    u32::try_from(field_u64(object, field)?).map_err(|_| BackupOpenError::Malformed(field))
}

pub(crate) fn field_uuid(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<Uuid, BackupOpenError> {
    parse_lower_uuid(field_string(object, field)?).ok_or(BackupOpenError::Malformed(field))
}

pub(crate) fn parse_lower_uuid(value: &str) -> Option<Uuid> {
    let parsed = Uuid::parse_str(value).ok()?;
    (parsed.to_string() == value).then_some(parsed)
}

pub(crate) fn field_timestamp<'a>(
    object: &'a Map<String, Value>,
    field: &'static str,
) -> Result<&'a str, BackupOpenError> {
    let value = field_string(object, field)?;
    require_timestamp(field, value)
}

pub(crate) fn require_timestamp<'a>(
    field: &'static str,
    value: &'a str,
) -> Result<&'a str, BackupOpenError> {
    parse_created_at_v2(value).map_err(|_| BackupOpenError::Malformed(field))?;
    Ok(value)
}

pub(crate) fn require_b64_len(
    value: &str,
    expected: Option<usize>,
) -> Result<Vec<u8>, BackupOpenError> {
    let decoded = decode_base64url_strict_v2(value)
        .map_err(|_| BackupOpenError::Malformed("base64url field"))?;
    if let Some(expected) = expected
        && decoded.len() != expected
    {
        return Err(BackupOpenError::Malformed("base64url field length"));
    }
    if decoded.is_empty() {
        return Err(BackupOpenError::Malformed("base64url field is empty"));
    }
    Ok(decoded)
}

pub(crate) fn canonical_len(value: &Value) -> Result<usize, BackupOpenError> {
    canonical_json_v2_bytes(value)
        .map(|bytes| bytes.len())
        .map_err(|_| BackupOpenError::Malformed("value has no canonical JSON form"))
}

pub(crate) fn seal_timestamp<'a>(
    field: &'static str,
    value: &'a str,
) -> Result<&'a str, BackupSealError> {
    parse_created_at_v2(value).map_err(|_| BackupSealError::Malformed(field))?;
    Ok(value)
}

pub(crate) fn seal_canonical_len(value: &Value) -> Result<usize, BackupSealError> {
    canonical_json_v2_bytes(value)
        .map(|bytes| bytes.len())
        .map_err(|_| BackupSealError::Malformed("value has no canonical JSON form"))
}
