//! Bootstrap key-backup plaintext — parity with the two helpers of
//! `products/fscp/ts/src/key_backup.ts` (`bootstrapPlaintextFromLocalMaterial`,
//! `restoreLocalMaterialFromBackupPlaintext`).
//!
//! Both are pure: they build or read the kernel's [`KeyBackupPlaintext`] (the decrypted-backup
//! shape) and touch no store, no network and no clock. The key halves are wrapped in the kernel's
//! [`FscpLocalMaterial`], so secrets stay zeroizing and redacted, and the epoch id, the base64url
//! codec and the record-decode rules are reused from `fscp_crypto` / `fscp_client` rather than
//! duplicated.

use fscp_client::{
    FscpLocalMaterial, FscpLocalMaterialError, FscpProfileRecord,
    local_material_from_profile_record,
};
use fscp_crypto::ed25519::ED25519_SEED_BYTES;
use fscp_crypto::{BOOTSTRAP_KEY_EPOCH_ID, base64url};

// The kernel's decrypted-backup shape, re-exported so a caller can read (and inspect) what this
// module produces without reaching into `fscp-client` directly.
pub use fscp_client::{
    ConversationKeyBackup, KeyBackupPlaintext, KeyEpochBackupEntry, KeyEpochStatus,
};

/// Failure of [`restore_local_material_from_backup_plaintext`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum FscpKeyBackupBootstrapError {
    /// The plaintext carries no epoch whose id equals its `primaryKeyEpochId` (TS: `throw new
    /// Error("Эпоха ключей не найдена в бэкапе.")`).
    #[error("Эпоха ключей не найдена в бэкапе.")]
    MissingPrimaryEpoch,
    /// A key field of the primary epoch could not be decoded: not canonical unpadded base64url, or
    /// an unexpected agreement/signing key length.
    #[error(transparent)]
    Material(#[from] FscpLocalMaterialError),
}

/// `bootstrapPlaintextFromLocalMaterial`: a one-epoch bootstrap [`KeyBackupPlaintext`].
///
/// The single epoch is the SoT bootstrap epoch (`fscp_crypto::BOOTSTRAP_KEY_EPOCH_ID`) with
/// `active` status; it carries the 32-byte agreement scalar as `rootKeyBase64Url`, the 64-byte
/// signing secret as `epochAccountIdentityPrivateKeyBase64Url` and its public half (the trailing
/// [`ED25519_SEED_BYTES`]..64 tail of the `seed ‖ public` secret) as
/// `epochAccountIdentityPublicKeyBase64Url`; conversation backups are empty.
///
/// The SoT computes the agreement public key here and then never uses it; that dead computation is
/// not carried over.
#[must_use]
pub fn bootstrap_plaintext_from_local_material(material: &FscpLocalMaterial) -> KeyBackupPlaintext {
    let signing_private_key = material.signing_private_key();
    let key_epoch_id = BOOTSTRAP_KEY_EPOCH_ID.to_string();
    KeyBackupPlaintext {
        primary_key_epoch_id: key_epoch_id.clone(),
        key_epochs: vec![KeyEpochBackupEntry {
            key_epoch_id,
            status: KeyEpochStatus::Active,
            root_key_base64_url: base64url::encode(material.agreement_private_key()),
            epoch_account_identity_private_key_base64_url: base64url::encode(signing_private_key),
            epoch_account_identity_public_key_base64_url: base64url::encode(
                &signing_private_key[ED25519_SEED_BYTES..],
            ),
            conversation_key_backups: Vec::new(),
        }],
    }
}

/// `restoreLocalMaterialFromBackupPlaintext`: the two key halves back out of the primary epoch.
///
/// Finds the epoch whose `keyEpochId` equals `primaryKeyEpochId`; a missing one is
/// [`FscpKeyBackupBootstrapError::MissingPrimaryEpoch`]. Both fields decode with the kernel's
/// canonical unpadded base64url rules and the agreement field follows the SoT scalar rule (a
/// 32-byte scalar, or a 64-byte `crypto_box` secret reduced to its scalar) through
/// [`local_material_from_profile_record`], so a non-canonical or wrong-length field is a typed
/// error rather than a silently truncated key.
///
/// The returned material carries no device id (`None`): the plaintext holds none, and the SoT
/// likewise returns only the two halves.
///
/// # Errors
///
/// [`FscpKeyBackupBootstrapError::MissingPrimaryEpoch`] when no epoch matches the primary id, and
/// [`FscpKeyBackupBootstrapError::Material`] when a key field is not decodable local material.
pub fn restore_local_material_from_backup_plaintext(
    plaintext: &KeyBackupPlaintext,
) -> Result<FscpLocalMaterial, FscpKeyBackupBootstrapError> {
    let epoch = plaintext
        .key_epochs
        .iter()
        .find(|epoch| epoch.key_epoch_id == plaintext.primary_key_epoch_id)
        .ok_or(FscpKeyBackupBootstrapError::MissingPrimaryEpoch)?;

    let record = FscpProfileRecord {
        agreement_private_b64: epoch.root_key_base64_url.clone(),
        signing_private_b64: epoch.epoch_account_identity_private_key_base64_url.clone(),
        device_uuid_from_server: None,
        device_agreement_private_b64: None,
        device_signing_private_b64: None,
        pending_device_epoch: None,
    };
    Ok(local_material_from_profile_record(&record)?)
}
