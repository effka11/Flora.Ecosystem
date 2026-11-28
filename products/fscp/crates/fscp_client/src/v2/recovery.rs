//! Recovery backup v2, the 24-word phrase and `unlock-complete.v2`
//! (`fscp_v2.md` §10.2–§10.3, D10/D33/D40/D45/D46).
//!
//! - **Phrase:** 24 words = 256-bit entropy + 8-bit SHA-256 checksum (BIP39),
//!   drawn from the single version-neutral English list (`recovery_wordlist_en`,
//!   id `flora-recovery-en-v2`). Normalization is `trim → lowercase → NFC →
//!   collapse whitespace`, shared with the KDF input function so validation and
//!   derivation can never disagree.
//! - **Record:** `UserE2ERecoveryBackup` v2 — one current record per user
//!   (D33), same AEAD plaintext as the key backup, recovery KDF minimums
//!   (64 MiB / 4 / 1, D40: the phrase is the only secret).
//! - **Unlock:** `unlock-complete.v2` payload with both identity halves
//!   (`epochIdentityPublicKeys`) and both signature halves per epoch
//!   (`epochUnlockSignatures`), plus the binding of the signed payload to the
//!   **outer** `keyBackup` fields (`backupKeyId`/`backupRevision`/
//!   `primaryKeyEpochId`/`epochSetRevision`/`epochSetHashBase64Url`).
//!
//! The wordlist data is reused from the v1 data module
//! (`recovery_wordlist_en_v1`), which the plan renames to a version-neutral file
//! in this part; the rename touches `fscp_client/src/lib.rs` outside the
//! `v2/**` zone, so the data is re-exported here under the neutral name and the
//! file rename stays a separate edit.

use fscp_core::v2::{
    BackupErrorV2, FSCP_V2_ED25519_SIGNATURE_BYTES, FSCP_V2_ML_DSA_65_SIGNATURE_BYTES,
    RecoveryAadInputV2, UNLOCK_COMPLETE_DOMAIN_V2, UnlockCompleteFieldsV2, canonical_json_v2_bytes,
    decode_base64url_strict_v2, encode_base64url_v2, recovery_aad_v2, unlock_complete_payload_v2,
    unlock_identity_keys_hash_v2, validate_backup_plaintext_v2, validate_wordlist_metadata_v2,
};
use fscp_crypto::v2::{
    AEAD_NONCE_BYTES, SecureRandom, aead_decrypt_v2, aead_encrypt_v2, derive_recovery_key_v2,
    normalize_recovery_phrase_v2, random_bytes_v2,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::v2::backup::{
    BACKUP_FORMAT_VERSION_V2, BackupAeadMetadataV2, BackupKdfMetadataV2, BackupOpenExpectationV2,
    BackupRecordV2, BackupSealParamsV2, EpochEntryOwnedV2, epoch_set_entries_v2,
    epoch_set_hash_for_plaintext_v2, exact_object, field_string, field_timestamp, field_u64,
    field_uuid, normalize_backup_plaintext_v2, parse_aead, parse_kdf, require_b64_len,
    require_record_version_v2, require_timestamp, require_version, seal_canonical_len,
    seal_timestamp,
};
use crate::v2::error::{
    BackupOpenError, BackupSealError, RecoveryPhraseError, UnlockCompleteError,
};

/// Version-neutral re-export of the only v2 recovery wordlist data.
pub use crate::recovery_wordlist_en_v1::RECOVERY_WORDLIST_EN_V1 as RECOVERY_WORDLIST_EN;
/// Entries in [`RECOVERY_WORDLIST_EN`] (§10.2: BIP39 English, 2048 words).
pub const RECOVERY_WORDLIST_WORDS_V2: usize = 2048;
/// `wordlist.id` of the only accepted v2 list (§10.2).
pub use fscp_core::v2::backup::RECOVERY_WORDLIST_ID_V2;
/// `wordlist.wordsCount` of a v2 phrase (§10.2).
pub use fscp_core::v2::backup::RECOVERY_WORDS_COUNT_V2;

/// Bytes of BIP39 entropy behind 24 words (§10.2: 24 × 11 = 256 + 8 bits).
const RECOVERY_ENTROPY_BYTES: usize = 32;
/// 11 bits per word.
const BITS_PER_WORD: usize = 11;
/// 24 words × 11 bits = 264 bits = 32 bytes entropy + 1 checksum byte.
const RECOVERY_BITS: usize = RECOVERY_ENTROPY_BYTES * 8 + 8;

const RECOVERY_RECORD_KEYS: &[&str] = &[
    "aead",
    "ciphertextBase64Url",
    "createdAt",
    "epochSetHashBase64Url",
    "epochSetRevision",
    "kdf",
    "primaryKeyEpochId",
    "recoveryFormatVersion",
    "recoveryKeyId",
    "recoveryRevision",
    "updatedAt",
    "usedAt",
    "userUuid",
    "version",
    "wordlist",
];
const WORDLIST_KEYS: &[&str] = &["id", "wordsCount"];
/// Placeholder for secret material in a derived-free `Debug`.
const REDACTED: &str = "<redacted>";

// ---------------------------------------------------------------------------
// Phrase
// ---------------------------------------------------------------------------

/// Generate a fresh 24-word phrase (256-bit entropy + 8-bit checksum).
///
/// # Errors
///
/// [`RecoveryPhraseError::Crypto`] when the entropy source fails.
pub fn generate_recovery_phrase_v2<R>(rng: &mut R) -> Result<String, RecoveryPhraseError>
where
    R: SecureRandom + ?Sized,
{
    let entropy = random_bytes_v2::<RECOVERY_ENTROPY_BYTES, R>(rng)?;
    Ok(phrase_from_entropy_v2(&entropy))
}

fn phrase_from_entropy_v2(entropy: &[u8; RECOVERY_ENTROPY_BYTES]) -> String {
    let checksum = Sha256::digest(entropy)[0];
    let mut packed = [0_u8; RECOVERY_ENTROPY_BYTES + 1];
    packed[..RECOVERY_ENTROPY_BYTES].copy_from_slice(entropy);
    packed[RECOVERY_ENTROPY_BYTES] = checksum;
    let mut words = Vec::with_capacity(RECOVERY_WORDS_COUNT_V2 as usize);
    for word_index in 0..RECOVERY_WORDS_COUNT_V2 as usize {
        let mut index = 0_usize;
        for bit in 0..BITS_PER_WORD {
            index =
                (index << 1) | usize::from(bit_at_v2(&packed, word_index * BITS_PER_WORD + bit));
        }
        words.push(RECOVERY_WORDLIST_EN[index]);
    }
    words.join(" ")
}

fn bit_at_v2(bytes: &[u8], position: usize) -> bool {
    let byte = bytes[position / 8];
    let bit = 7 - (position % 8);
    (byte >> bit) & 1 == 1
}

/// Validate a user-entered phrase and return its normalized form.
///
/// The normalization is the §10.2 one, shared with
/// `fscp_crypto::v2::backup::recovery_kdf_input_v2`.
///
/// # Errors
///
/// [`RecoveryPhraseError`] for an empty phrase, a wrong word count, a word
/// outside the list or a BIP39 checksum mismatch.
pub fn validate_recovery_phrase_v2(input: &str) -> Result<String, RecoveryPhraseError> {
    let normalized = normalize_recovery_phrase_v2(input);
    if normalized.is_empty() {
        return Err(RecoveryPhraseError::Empty);
    }
    let words: Vec<&str> = normalized.split(' ').collect();
    if words.len() != RECOVERY_WORDS_COUNT_V2 as usize {
        return Err(RecoveryPhraseError::WordCount);
    }
    let mut packed = [0_u8; RECOVERY_ENTROPY_BYTES + 1];
    let mut position = 0_usize;
    for word in &words {
        let index = RECOVERY_WORDLIST_EN
            .binary_search(word)
            .map_err(|_| RecoveryPhraseError::UnknownWord((*word).to_owned()))?;
        for bit in (0..BITS_PER_WORD).rev() {
            if (index >> bit) & 1 == 1 {
                packed[position / 8] |= 1 << (7 - (position % 8));
            }
            position += 1;
        }
    }
    debug_assert_eq!(position, RECOVERY_BITS);
    let expected = Sha256::digest(&packed[..RECOVERY_ENTROPY_BYTES])[0];
    if expected != packed[RECOVERY_ENTROPY_BYTES] {
        return Err(RecoveryPhraseError::Checksum);
    }
    Ok(normalized)
}

// ---------------------------------------------------------------------------
// Recovery record
// ---------------------------------------------------------------------------

/// Strict parse of a §10.2 `UserE2ERecoveryBackup` outer record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryRecordV2 {
    /// `recoveryRevision`.
    pub recovery_revision: u64,
    /// `recoveryKeyId` (identifies the one current record, D33).
    pub recovery_key_id: Uuid,
    /// `userUuid`.
    pub user_uuid: Uuid,
    /// `primaryKeyEpochId`.
    pub primary_key_epoch_id: Uuid,
    /// `epochSetRevision`.
    pub epoch_set_revision: u64,
    /// `epochSetHashBase64Url`.
    pub epoch_set_hash_base64_url: String,
    /// `wordlist.id` (always [`RECOVERY_WORDLIST_ID_V2`]).
    pub wordlist_id: String,
    /// `wordlist.wordsCount` (always 24).
    pub wordlist_words_count: u64,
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
    /// `usedAt`, when the record was used.
    pub used_at: Option<String>,
}

impl RecoveryRecordV2 {
    /// Parse the outer record, rejecting v1, unknown fields and bad metadata.
    ///
    /// # Errors
    ///
    /// [`BackupOpenError::UnsupportedVersion`] for a v1/other record,
    /// [`BackupOpenError::Limit`] above 12 MiB canonical and
    /// [`BackupOpenError::Malformed`] for any structural problem.
    pub fn from_json_v2(value: &Value) -> Result<Self, BackupOpenError> {
        require_record_version_v2(value)?;
        let object = exact_object(value, RECOVERY_RECORD_KEYS)?;
        require_version(object, "recoveryFormatVersion")?;
        if field_u64(object, "version")? != BACKUP_FORMAT_VERSION_V2 {
            return Err(BackupOpenError::UnsupportedVersion);
        }
        let wordlist = object
            .get("wordlist")
            .ok_or(BackupOpenError::Malformed("wordlist"))?;
        let wordlist = exact_object(wordlist, WORDLIST_KEYS)?;
        let wordlist_id = field_string(wordlist, "id")?.to_owned();
        let wordlist_words_count = field_u64(wordlist, "wordsCount")?;
        validate_wordlist_metadata_v2(&wordlist_id, wordlist_words_count).map_err(|error| {
            match error {
                BackupErrorV2::WordlistAadMismatch(field) => {
                    BackupOpenError::ManifestMismatch(field)
                }
                _ => BackupOpenError::ManifestMismatch("wordlist"),
            }
        })?;
        let record = Self {
            recovery_revision: field_u64(object, "recoveryRevision")?,
            recovery_key_id: field_uuid(object, "recoveryKeyId")?,
            user_uuid: field_uuid(object, "userUuid")?,
            primary_key_epoch_id: field_uuid(object, "primaryKeyEpochId")?,
            epoch_set_revision: field_u64(object, "epochSetRevision")?,
            epoch_set_hash_base64_url: field_string(object, "epochSetHashBase64Url")?.to_owned(),
            wordlist_id,
            wordlist_words_count,
            kdf: parse_kdf(object)?,
            aead: parse_aead(object)?,
            ciphertext_base64_url: field_string(object, "ciphertextBase64Url")?.to_owned(),
            created_at: field_timestamp(object, "createdAt")?.to_owned(),
            updated_at: field_timestamp(object, "updatedAt")?.to_owned(),
            used_at: match object.get("usedAt") {
                Some(Value::Null) => None,
                Some(Value::String(raw)) => Some(require_timestamp("usedAt", raw)?.to_owned()),
                _ => return Err(BackupOpenError::Malformed("usedAt")),
            },
        };
        record.check_metadata_v2()?;
        require_b64_len(&record.ciphertext_base64_url, None)?;
        if crate::v2::backup::canonical_len(value)? > crate::v2::backup::FSCP_V2_MAX_BACKUP_BYTES {
            return Err(BackupOpenError::Limit("recovery record"));
        }
        Ok(record)
    }

    /// The §10.2 AAD line (wordlist + `kdf.*` + `aead.name`).
    ///
    /// # Errors
    ///
    /// [`BackupOpenError`] when a KDF/AEAD/wordlist field is malformed.
    pub fn aad_v2(&self) -> Result<String, BackupOpenError> {
        let user_uuid = self.user_uuid.to_string();
        let recovery_key_id = self.recovery_key_id.to_string();
        let primary = self.primary_key_epoch_id.to_string();
        recovery_aad_v2(&RecoveryAadInputV2 {
            user_uuid: &user_uuid,
            recovery_revision: self.recovery_revision,
            recovery_key_id: &recovery_key_id,
            primary_key_epoch_id: &primary,
            epoch_set_revision: self.epoch_set_revision,
            epoch_set_hash_base64_url: &self.epoch_set_hash_base64_url,
            wordlist_id: &self.wordlist_id,
            wordlist_words_count: self.wordlist_words_count,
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
            "recoveryFormatVersion": BACKUP_FORMAT_VERSION_V2,
            "recoveryRevision": self.recovery_revision,
            "recoveryKeyId": self.recovery_key_id.to_string(),
            "userUuid": self.user_uuid.to_string(),
            "primaryKeyEpochId": self.primary_key_epoch_id.to_string(),
            "epochSetRevision": self.epoch_set_revision,
            "epochSetHashBase64Url": self.epoch_set_hash_base64_url,
            "wordlist": {
                "id": self.wordlist_id,
                "wordsCount": self.wordlist_words_count,
            },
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
            "usedAt": self.used_at,
        })
    }

    fn check_metadata_v2(&self) -> Result<(), BackupOpenError> {
        self.kdf
            .params_v2()
            .validate(true)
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

/// Input of one §10.2 recovery seal.
#[derive(Clone, Copy)]
pub struct RecoverySealInputV2<'a> {
    /// Validated plaintext (the same object as the key backup).
    pub plaintext: &'a Value,
    /// User-entered recovery phrase; normalized before the KDF.
    pub phrase: &'a str,
    /// `userUuid`.
    pub user_uuid: Uuid,
    /// `recoveryKeyId` of the current record (D33).
    pub recovery_key_id: Uuid,
    /// `recoveryRevision` (`stored + 1` via CAS).
    pub recovery_revision: u64,
    /// `epochSetRevision` decided by merge/bump.
    pub epoch_set_revision: u64,
    /// Salt/KDF/nonce inputs (recovery minimums).
    pub seal: &'a BackupSealParamsV2,
    /// `createdAt`.
    pub created_at: &'a str,
    /// `updatedAt`.
    pub updated_at: &'a str,
}

impl core::fmt::Debug for RecoverySealInputV2<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("RecoverySealInputV2")
            .field("plaintext", &REDACTED)
            .field("phrase", &REDACTED)
            .field("user_uuid", &self.user_uuid)
            .field("recovery_key_id", &self.recovery_key_id)
            .field("recovery_revision", &self.recovery_revision)
            .field("epoch_set_revision", &self.epoch_set_revision)
            .field("seal", &self.seal)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .finish()
    }
}

/// Seal a plaintext into a §10.2 recovery record.
///
/// # Errors
///
/// [`BackupSealError::Plaintext`] for a §10.1/D62 violation (the plaintext is
/// shared with the key backup), [`BackupSealError::Crypto`] for a KDF/encryption
/// failure and [`BackupSealError::TooLarge`] above the 12 MiB outer cap.
pub fn seal_recovery_v2(
    input: &RecoverySealInputV2<'_>,
) -> Result<RecoveryRecordV2, BackupSealError> {
    let plaintext = normalize_backup_plaintext_v2(input.plaintext)?;
    validate_backup_plaintext_v2(&plaintext).map_err(BackupSealError::Plaintext)?;
    let primary = crate::v2::backup::backup_plaintext_primary_key_epoch_id_v2(&plaintext)?;
    let epoch_set_hash_base64_url = epoch_set_hash_for_plaintext_v2(&plaintext)?;
    let aad = recovery_record_aad(
        &input.user_uuid.to_string(),
        input.recovery_revision,
        &input.recovery_key_id.to_string(),
        &primary.to_string(),
        input.epoch_set_revision,
        &epoch_set_hash_base64_url,
        input.seal,
    )?;
    let canonical = canonical_json_v2_bytes(&plaintext)
        .map_err(|_| BackupSealError::Malformed("plaintext has no canonical JSON form"))?;
    let ciphertext = aead_encrypt_v2(
        &*derive_recovery_key_v2(
            normalize_recovery_phrase_v2(input.phrase).as_str(),
            &input.seal.salt,
            input.seal.memory_kib,
            input.seal.iterations,
            input.seal.parallelism,
        )?,
        &input.seal.nonce,
        aad.as_bytes(),
        &canonical,
    )?;
    let record = RecoveryRecordV2 {
        recovery_revision: input.recovery_revision,
        recovery_key_id: input.recovery_key_id,
        user_uuid: input.user_uuid,
        primary_key_epoch_id: primary,
        epoch_set_revision: input.epoch_set_revision,
        epoch_set_hash_base64_url,
        wordlist_id: RECOVERY_WORDLIST_ID_V2.to_owned(),
        wordlist_words_count: RECOVERY_WORDS_COUNT_V2,
        kdf: backup_kdf_metadata_v2(input.seal),
        aead: backup_aead_metadata_v2(input.seal),
        ciphertext_base64_url: encode_base64url_v2(&ciphertext),
        created_at: seal_timestamp("createdAt", input.created_at)?.to_owned(),
        updated_at: seal_timestamp("updatedAt", input.updated_at)?.to_owned(),
        used_at: None,
    };
    if seal_canonical_len(&record.to_json_v2())? > crate::v2::backup::FSCP_V2_MAX_BACKUP_BYTES {
        return Err(BackupSealError::TooLarge);
    }
    Ok(record)
}

fn backup_kdf_metadata_v2(seal: &BackupSealParamsV2) -> BackupKdfMetadataV2 {
    BackupKdfMetadataV2 {
        name: fscp_core::v2::BACKUP_KDF_NAME_V2.to_owned(),
        memory_kib: seal.memory_kib,
        iterations: seal.iterations,
        parallelism: seal.parallelism,
        salt_base64_url: encode_base64url_v2(&seal.salt),
    }
}

fn backup_aead_metadata_v2(seal: &BackupSealParamsV2) -> BackupAeadMetadataV2 {
    BackupAeadMetadataV2 {
        name: fscp_core::v2::BACKUP_AEAD_NAME_V2.to_owned(),
        nonce_base64_url: encode_base64url_v2(&seal.nonce),
    }
}

fn recovery_record_aad(
    user_uuid: &str,
    recovery_revision: u64,
    recovery_key_id: &str,
    primary_key_epoch_id: &str,
    epoch_set_revision: u64,
    epoch_set_hash_base64_url: &str,
    seal: &BackupSealParamsV2,
) -> Result<String, BackupSealError> {
    let kdf = backup_kdf_metadata_v2(seal);
    let aead = backup_aead_metadata_v2(seal);
    recovery_aad_v2(&RecoveryAadInputV2 {
        user_uuid,
        recovery_revision,
        recovery_key_id,
        primary_key_epoch_id,
        epoch_set_revision,
        epoch_set_hash_base64_url,
        wordlist_id: RECOVERY_WORDLIST_ID_V2,
        wordlist_words_count: RECOVERY_WORDS_COUNT_V2,
        kdf: kdf.params_v2(),
        aead_name: &aead.name,
    })
    .map_err(BackupSealError::Plaintext)
}

/// A recovery record whose plaintext opened and passed every §10.2 check.
#[derive(PartialEq, Eq)]
pub struct OpenedRecoveryV2 {
    record: RecoveryRecordV2,
    record_json: Value,
    plaintext: Value,
    aad: String,
}

impl OpenedRecoveryV2 {
    /// Parsed outer record.
    #[must_use]
    pub fn record(&self) -> &RecoveryRecordV2 {
        &self.record
    }

    /// Exact outer record the server returned.
    #[must_use]
    pub fn record_json(&self) -> &Value {
        &self.record_json
    }

    /// Validated plaintext; private key material — never log or store it in
    /// plaintext.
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
    pub fn into_parts(self) -> (RecoveryRecordV2, Value) {
        (self.record, self.plaintext)
    }
}

impl core::fmt::Debug for OpenedRecoveryV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("OpenedRecoveryV2")
            .field("recovery_key_id", &self.record.recovery_key_id)
            .field("recovery_revision", &self.record.recovery_revision)
            .field("primary_key_epoch_id", &self.record.primary_key_epoch_id)
            .finish_non_exhaustive()
    }
}

/// Open a §10.2 recovery record with a user-entered phrase.
///
/// The phrase is normalized (trim → lowercase → NFC → collapse whitespace)
/// and used as the recovery KDF input. Hosts call
/// [`validate_recovery_phrase_v2`] first for the BIP39 word-count/checksum
/// feedback; a wrong or v1 phrase then simply fails authentication. A v1
/// record fails with [`BackupOpenError::UnsupportedVersion`] — both are
/// decrypt-class.
///
/// # Errors
///
/// [`BackupOpenError`] for any malformed, downgraded, tampered or mismatching
/// record.
pub fn open_recovery_v2(
    record: &Value,
    phrase: &str,
    expectation: &BackupOpenExpectationV2,
) -> Result<OpenedRecoveryV2, BackupOpenError> {
    let normalized = normalize_recovery_phrase_v2(phrase);
    if normalized.is_empty() {
        return Err(BackupOpenError::Decrypt);
    }
    let parsed = RecoveryRecordV2::from_json_v2(record)?;
    if parsed.user_uuid != expectation.user_uuid {
        return Err(BackupOpenError::UserMismatch);
    }
    if let Some(expected) = expectation.backup_key_id
        && parsed.recovery_key_id != expected
    {
        return Err(BackupOpenError::ManifestMismatch("recoveryKeyId"));
    }
    if let Some(expected) = expectation.backup_revision
        && parsed.recovery_revision != expected
    {
        return Err(BackupOpenError::RevisionMismatch {
            expected,
            found: parsed.recovery_revision,
        });
    }
    if let Some(expected) = expectation.primary_key_epoch_id
        && parsed.primary_key_epoch_id != expected
    {
        return Err(BackupOpenError::EpochMismatch);
    }
    let salt = decode_base64url_strict_v2(&parsed.kdf.salt_base64_url)
        .map_err(|_| BackupOpenError::KdfNotAllowed("kdf.saltBase64Url"))?;
    let nonce: [u8; AEAD_NONCE_BYTES] = decode_base64url_strict_v2(&parsed.aead.nonce_base64_url)
        .map_err(|_| BackupOpenError::KdfNotAllowed("aead.nonceBase64Url"))?
        .try_into()
        .map_err(|_| BackupOpenError::KdfNotAllowed("aead.nonceBase64Url"))?;
    let ciphertext = decode_base64url_strict_v2(&parsed.ciphertext_base64_url)
        .map_err(|_| BackupOpenError::Malformed("ciphertextBase64Url"))?;
    let aad = parsed.aad_v2()?;
    let key = derive_recovery_key_v2(
        &normalized,
        &salt,
        parsed.kdf.memory_kib,
        parsed.kdf.iterations,
        parsed.kdf.parallelism,
    )?;
    let plaintext_bytes = aead_decrypt_v2(&key, &nonce, aad.as_bytes(), &ciphertext)
        .map_err(|_| BackupOpenError::Decrypt)?;
    let plaintext: Value = serde_json::from_slice(&plaintext_bytes)
        .map_err(|_| BackupOpenError::Malformed("plaintext is not JSON"))?;
    let canonical = canonical_json_v2_bytes(&plaintext)
        .map_err(|_| BackupOpenError::Malformed("plaintext has no canonical JSON form"))?;
    if canonical != plaintext_bytes {
        return Err(BackupOpenError::Malformed(
            "plaintext is not canonical JSON",
        ));
    }
    validate_backup_plaintext_v2(&plaintext).map_err(BackupOpenError::from)?;
    if crate::v2::backup::backup_plaintext_primary_key_epoch_id_v2(&plaintext)?
        != parsed.primary_key_epoch_id
    {
        return Err(BackupOpenError::EpochMismatch);
    }
    if epoch_set_hash_for_plaintext_v2(&plaintext)? != parsed.epoch_set_hash_base64_url {
        return Err(BackupOpenError::ManifestMismatch("epochSetHashBase64Url"));
    }
    Ok(OpenedRecoveryV2 {
        record: parsed,
        record_json: record.clone(),
        plaintext,
        aad,
    })
}

// ---------------------------------------------------------------------------
// unlock-complete.v2
// ---------------------------------------------------------------------------

/// One signature half pair returned by the host signer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpochUnlockSignatureHalvesV2 {
    /// Ed25519 signature over the payload (base64url, 64 bytes).
    pub ed25519_base64_url: String,
    /// ML-DSA-65 signature over the same payload (base64url, 3309 bytes).
    pub ml_dsa65_base64_url: String,
}

/// Signer port for `unlock-complete.v2` (§10.3).
///
/// The kernel never holds account identity private keys: the host unseals them
/// and signs the exact payload string with both halves.
pub trait UnlockCompleteSignerV2 {
    /// Sign `payload` with the account identity of `key_epoch_id`.
    ///
    /// # Errors
    ///
    /// Caller-defined; surfaced as [`UnlockCompleteError::Signer`].
    fn sign_unlock_complete(
        &self,
        key_epoch_id: &Uuid,
        payload: &str,
    ) -> Result<EpochUnlockSignatureHalvesV2, String>;
}

/// Payload + commitment hashes of one `unlock-complete.v2` request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlockCompleteAssemblyV2 {
    /// Exact §10.3 pipe payload (signed by every recovered epoch identity).
    pub payload: String,
    /// `b64u(UTF8(payload))` as carried by some DTO versions.
    pub payload_base64_url: String,
    /// Recovered epoch ids, lowercase and sorted.
    pub recovered_key_epoch_ids: Vec<String>,
    /// `epochIdentityPublicKeys[]`, both halves, sorted by `keyEpochId`.
    pub epoch_identity_public_keys: Vec<Value>,
    /// `epochIdentityPublicKeysHashBase64Url`.
    pub epoch_identity_public_keys_hash_base64_url: String,
    /// `newDeviceKeyBundleHashBase64Url`.
    pub new_device_key_bundle_hash_base64_url: String,
}

/// Assemble the §10.3 payload from the **outer** `keyBackup` record and its
/// authenticated plaintext.
///
/// The epoch identity public keys come from the decrypted plaintext (the
/// authoritative copy) and are checked against the outer `epochSetHashBase64Url`
/// before signing; the signed payload repeats the outer
/// `backupKeyId`/`backupRevision`/`primaryKeyEpochId`/`epochSetRevision`/
/// `epochSetHashBase64Url`, which is the outer-binding rule of §10.3.
///
/// # Errors
///
/// [`UnlockCompleteError`] for a malformed record, a missing/mismatching epoch
/// set, an empty or foreign recovered set.
pub fn unlock_complete_assembly_v2(
    key_backup: &Value,
    plaintext: &Value,
    reset_request_id: Uuid,
    challenge_id: Uuid,
    recovered_key_epoch_ids: Option<&[Uuid]>,
    new_device_key_bundle_canonical: &[u8],
) -> Result<UnlockCompleteAssemblyV2, UnlockCompleteError> {
    let record = BackupRecordV2::from_json_v2(key_backup)?;
    validate_backup_plaintext_v2(plaintext)?;
    if crate::v2::backup::backup_plaintext_primary_key_epoch_id_v2(plaintext)?
        != record.primary_key_epoch_id
    {
        return Err(UnlockCompleteError::Backup(BackupOpenError::EpochMismatch));
    }
    if epoch_set_hash_for_plaintext_v2(plaintext)? != record.epoch_set_hash_base64_url {
        return Err(UnlockCompleteError::Backup(
            BackupOpenError::ManifestMismatch("epochSetHashBase64Url"),
        ));
    }

    let entries = epoch_set_entries_v2(plaintext)?;
    let mut recovered: Vec<String> = match recovered_key_epoch_ids {
        Some(ids) => ids.iter().map(Uuid::to_string).collect(),
        None => entries
            .iter()
            .map(|entry| entry.key_epoch_id.clone())
            .collect(),
    };
    recovered.sort();
    recovered.dedup();
    let requested = recovered_key_epoch_ids.map_or(entries.len(), |ids| ids.len());
    if recovered.is_empty() || recovered.len() != requested {
        return Err(UnlockCompleteError::RecoveredEpochs);
    }

    let mut identity_keys = Vec::with_capacity(recovered.len());
    let mut unlock_keys = Vec::with_capacity(recovered.len());
    for epoch_id in &recovered {
        let entry = entries
            .iter()
            .find(|entry| &entry.key_epoch_id == epoch_id)
            .ok_or(UnlockCompleteError::RecoveredEpochs)?;
        identity_keys.push(unlock_identity_public_key_v2(entry));
        unlock_keys.push(unlock_identity_key_view_v2(entry));
    }
    let identity_hash = unlock_identity_keys_hash_v2(&unlock_keys)?;
    let bundle_hash = fscp_core::v2::new_device_key_bundle_hash_v2(new_device_key_bundle_canonical);

    let user_uuid = record.user_uuid.to_string();
    let reset = reset_request_id.to_string();
    let challenge = challenge_id.to_string();
    let backup_key_id = record.backup_key_id.to_string();
    let primary = record.primary_key_epoch_id.to_string();
    let recovered_refs: Vec<&str> = recovered.iter().map(String::as_str).collect();
    let payload = unlock_complete_payload_v2(&UnlockCompleteFieldsV2 {
        user_uuid: &user_uuid,
        reset_request_id: &reset,
        challenge_id: &challenge,
        backup_key_id: &backup_key_id,
        backup_revision: record.backup_revision,
        primary_key_epoch_id: &primary,
        epoch_set_revision: record.epoch_set_revision,
        epoch_set_hash_base64_url: &record.epoch_set_hash_base64_url,
        recovered_key_epoch_ids: &recovered_refs,
        epoch_identity_public_keys_hash_base64_url: &identity_hash,
        new_device_key_bundle_hash_base64_url: &bundle_hash,
    })?;
    let payload_base64_url = encode_base64url_v2(payload.as_bytes());
    Ok(UnlockCompleteAssemblyV2 {
        payload,
        payload_base64_url,
        recovered_key_epoch_ids: recovered,
        epoch_identity_public_keys: identity_keys,
        epoch_identity_public_keys_hash_base64_url: identity_hash,
        new_device_key_bundle_hash_base64_url: bundle_hash,
    })
}

fn unlock_identity_public_key_v2(entry: &EpochEntryOwnedV2) -> Value {
    json!({
        "keyEpochId": entry.key_epoch_id,
        "epochAccountIdentityPublicKeyBase64Url": entry.ed25519_public_key_base64_url,
        "epochAccountIdentityMlDsa65PublicKeyBase64Url": entry.ml_dsa65_public_key_base64_url,
    })
}

fn unlock_identity_key_view_v2(
    entry: &EpochEntryOwnedV2,
) -> fscp_core::v2::UnlockIdentityKeyV2<'_> {
    fscp_core::v2::UnlockIdentityKeyV2 {
        key_epoch_id: &entry.key_epoch_id,
        ed25519_public_key_base64_url: &entry.ed25519_public_key_base64_url,
        ml_dsa65_public_key_base64_url: &entry.ml_dsa65_public_key_base64_url,
    }
}

/// A complete `unlock-complete.v2` request: signed payload, both halves per
/// epoch, and the outer `keyBackup` the payload is bound to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlockCompleteRequestV2 {
    /// Payload and hashes.
    pub assembly: UnlockCompleteAssemblyV2,
    /// `epochUnlockSignatures[]`, both halves, sorted by `keyEpochId`.
    pub epoch_unlock_signatures: Vec<Value>,
    /// Exact outer record sent as `keyBackup`.
    pub key_backup: Value,
}

/// Sign the payload with every recovered epoch identity (both halves).
///
/// # Errors
///
/// [`UnlockCompleteError::Signer`] when the host signer refuses or returns a
/// half that is not a base64url Ed25519/ML-DSA-65 signature.
pub fn build_unlock_complete_v2<S>(
    key_backup: &Value,
    plaintext: &Value,
    reset_request_id: Uuid,
    challenge_id: Uuid,
    recovered_key_epoch_ids: Option<&[Uuid]>,
    new_device_key_bundle_canonical: &[u8],
    signer: &S,
) -> Result<UnlockCompleteRequestV2, UnlockCompleteError>
where
    S: UnlockCompleteSignerV2 + ?Sized,
{
    let assembly = unlock_complete_assembly_v2(
        key_backup,
        plaintext,
        reset_request_id,
        challenge_id,
        recovered_key_epoch_ids,
        new_device_key_bundle_canonical,
    )?;
    let mut signatures = Vec::with_capacity(assembly.recovered_key_epoch_ids.len());
    for epoch_id in &assembly.recovered_key_epoch_ids {
        let parsed =
            Uuid::parse_str(epoch_id).map_err(|_| UnlockCompleteError::Malformed("keyEpochId"))?;
        let halves = signer
            .sign_unlock_complete(&parsed, &assembly.payload)
            .map_err(UnlockCompleteError::Signer)?;
        require_signature_half_v2(
            &halves.ed25519_base64_url,
            FSCP_V2_ED25519_SIGNATURE_BYTES,
            "ed25519Base64Url",
        )?;
        require_signature_half_v2(
            &halves.ml_dsa65_base64_url,
            FSCP_V2_ML_DSA_65_SIGNATURE_BYTES,
            "mlDsa65Base64Url",
        )?;
        signatures.push(json!({
            "keyEpochId": epoch_id,
            "ed25519Base64Url": halves.ed25519_base64_url,
            "mlDsa65Base64Url": halves.ml_dsa65_base64_url,
        }));
    }
    Ok(UnlockCompleteRequestV2 {
        assembly,
        epoch_unlock_signatures: signatures,
        key_backup: key_backup.clone(),
    })
}

fn require_signature_half_v2(
    value: &str,
    expected: usize,
    field: &'static str,
) -> Result<(), UnlockCompleteError> {
    let decoded =
        decode_base64url_strict_v2(value).map_err(|_| UnlockCompleteError::Malformed(field))?;
    if decoded.len() != expected {
        return Err(UnlockCompleteError::Malformed(field));
    }
    Ok(())
}

/// Verify that a claimed payload is exactly the one the outer `keyBackup` and
/// the plaintext produce (`epoch_mismatch`/`manifest_mismatch` on mismatch).
///
/// # Errors
///
/// [`UnlockCompleteError::BackupBinding`] when the payload differs, plus the
/// assembly errors.
pub fn verify_unlock_complete_payload_v2(
    claimed_payload: &str,
    key_backup: &Value,
    plaintext: &Value,
    reset_request_id: Uuid,
    challenge_id: Uuid,
    recovered_key_epoch_ids: Option<&[Uuid]>,
    new_device_key_bundle_canonical: &[u8],
) -> Result<(), UnlockCompleteError> {
    let expected = unlock_complete_assembly_v2(
        key_backup,
        plaintext,
        reset_request_id,
        challenge_id,
        recovered_key_epoch_ids,
        new_device_key_bundle_canonical,
    )?;
    if expected.payload != claimed_payload {
        return Err(UnlockCompleteError::BackupBinding);
    }
    Ok(())
}

/// Domain of the payload (re-exported for tests/adapters).
pub const UNLOCK_COMPLETE_PAYLOAD_DOMAIN_V2: &str = UNLOCK_COMPLETE_DOMAIN_V2;
