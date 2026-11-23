//! Tests for the bootstrap key-backup plaintext helpers (`src/key_backup_bootstrap.rs`).
//!
//! These two functions are pure — no store, no clock, no RNG — so the tests need neither fakes nor
//! an executor: they build a plaintext from kernel material, read it back, and pin the TS shape.

use flora_client_fscp::{
    FscpKeyBackupBootstrapError, FscpLocalMaterial, FscpLocalMaterialError, KeyEpochStatus,
    bootstrap_plaintext_from_local_material, restore_local_material_from_backup_plaintext,
};
use fscp_crypto::ed25519::ED25519_SEED_BYTES;
use fscp_crypto::{BOOTSTRAP_KEY_EPOCH_ID, base64url};
use serde_json::json;

/// A material whose halves are easy to tell apart.
fn material() -> FscpLocalMaterial {
    FscpLocalMaterial::new([0x11; 32], [0x22; 64], None)
}

#[test]
fn bootstrap_builds_one_active_epoch_with_the_so_t_epoch_id() {
    let material = material();
    let plaintext = bootstrap_plaintext_from_local_material(&material);

    assert_eq!(
        plaintext.primary_key_epoch_id,
        BOOTSTRAP_KEY_EPOCH_ID.to_string()
    );
    assert_eq!(plaintext.key_epochs.len(), 1);

    let epoch = &plaintext.key_epochs[0];
    assert_eq!(epoch.key_epoch_id, plaintext.primary_key_epoch_id);
    assert_eq!(epoch.status, KeyEpochStatus::Active);
    assert_eq!(
        epoch.root_key_base64_url,
        base64url::encode(material.agreement_private_key())
    );
    assert_eq!(
        epoch.epoch_account_identity_private_key_base64_url,
        base64url::encode(material.signing_private_key())
    );
    assert_eq!(
        epoch.epoch_account_identity_public_key_base64_url,
        base64url::encode(&material.signing_private_key()[ED25519_SEED_BYTES..])
    );
    assert!(epoch.conversation_key_backups.is_empty());
}

#[test]
fn bootstrap_plaintext_serialises_with_the_ts_camel_case_shape() {
    let plaintext = bootstrap_plaintext_from_local_material(&material());
    let value = serde_json::to_value(&plaintext).expect("serialise plaintext");

    assert_eq!(
        value["primaryKeyEpochId"],
        json!(BOOTSTRAP_KEY_EPOCH_ID.to_string())
    );

    let epoch = value["keyEpochs"][0].as_object().expect("epoch object");
    assert_eq!(epoch.len(), 6);
    assert_eq!(
        epoch["keyEpochId"],
        json!(BOOTSTRAP_KEY_EPOCH_ID.to_string())
    );
    assert_eq!(epoch["status"], json!("active"));
    assert!(epoch["rootKeyBase64Url"].is_string());
    assert!(epoch["epochAccountIdentityPrivateKeyBase64Url"].is_string());
    assert!(epoch["epochAccountIdentityPublicKeyBase64Url"].is_string());
    assert_eq!(epoch["conversationKeyBackups"], json!([]));
    // No snake_case leaked into the wire shape.
    assert!(!epoch.contains_key("root_key_base64_url"));
    assert!(!epoch.contains_key("conversation_key_backups"));
}

#[test]
fn bootstrap_then_restore_returns_the_same_key_halves() {
    let material = material();
    let plaintext = bootstrap_plaintext_from_local_material(&material);

    let restored =
        restore_local_material_from_backup_plaintext(&plaintext).expect("restore from bootstrap");

    assert_eq!(
        restored.agreement_private_key(),
        material.agreement_private_key()
    );
    assert_eq!(
        restored.signing_private_key(),
        material.signing_private_key()
    );
    assert_eq!(restored.device_uuid_from_server(), None);
}

#[test]
fn restore_selects_the_epoch_matching_the_primary_id() {
    let material = material();
    let mut plaintext = bootstrap_plaintext_from_local_material(&material);

    // A decoy epoch first, so a positional read would pick the wrong key halves.
    let mut decoy = plaintext.key_epochs[0].clone();
    decoy.key_epoch_id = "00000000-0000-4000-8000-0000000000ff".to_owned();
    decoy.root_key_base64_url = base64url::encode(&[0x99_u8; 32]);
    plaintext.key_epochs.insert(0, decoy);

    let restored =
        restore_local_material_from_backup_plaintext(&plaintext).expect("restore from bootstrap");
    assert_eq!(restored.agreement_private_key(), &[0x11_u8; 32]);
}

#[test]
fn restore_reports_a_missing_primary_epoch() {
    let mut plaintext = bootstrap_plaintext_from_local_material(&material());
    plaintext.key_epochs.clear();
    assert!(matches!(
        restore_local_material_from_backup_plaintext(&plaintext),
        Err(FscpKeyBackupBootstrapError::MissingPrimaryEpoch)
    ));

    // An epoch exists, but its id is not the primary one.
    let mut plaintext = bootstrap_plaintext_from_local_material(&material());
    plaintext.key_epochs[0].key_epoch_id = "00000000-0000-4000-8000-0000000000ff".to_owned();
    assert!(matches!(
        restore_local_material_from_backup_plaintext(&plaintext),
        Err(FscpKeyBackupBootstrapError::MissingPrimaryEpoch)
    ));
}

#[test]
fn restore_rejects_a_non_canonical_base64url_field() {
    let mut plaintext = bootstrap_plaintext_from_local_material(&material());
    // `=` padding is not canonical unpadded base64url.
    plaintext.key_epochs[0].root_key_base64_url =
        "ERERERERERERERERERERERERERERERERERERERERERE=".to_owned();
    assert!(matches!(
        restore_local_material_from_backup_plaintext(&plaintext),
        Err(FscpKeyBackupBootstrapError::Material(
            FscpLocalMaterialError::Decode(_)
        ))
    ));

    let mut plaintext = bootstrap_plaintext_from_local_material(&material());
    plaintext.key_epochs[0].epoch_account_identity_private_key_base64_url =
        "not+canonical".to_owned();
    assert!(matches!(
        restore_local_material_from_backup_plaintext(&plaintext),
        Err(FscpKeyBackupBootstrapError::Material(
            FscpLocalMaterialError::Decode(_)
        ))
    ));
}

#[test]
fn restore_rejects_a_wrong_length_key() {
    let mut plaintext = bootstrap_plaintext_from_local_material(&material());
    // 16 bytes: neither a 32-byte scalar nor a 64-byte box secret.
    plaintext.key_epochs[0].root_key_base64_url = base64url::encode(&[0x11_u8; 16]);
    assert!(matches!(
        restore_local_material_from_backup_plaintext(&plaintext),
        Err(FscpKeyBackupBootstrapError::Material(
            FscpLocalMaterialError::UnexpectedAgreementSecretLength
        ))
    ));

    let mut plaintext = bootstrap_plaintext_from_local_material(&material());
    // 32 bytes: not the 64-byte `seed ‖ public` signing secret.
    plaintext.key_epochs[0].epoch_account_identity_private_key_base64_url =
        base64url::encode(&[0x22_u8; 32]);
    assert!(matches!(
        restore_local_material_from_backup_plaintext(&plaintext),
        Err(FscpKeyBackupBootstrapError::Material(
            FscpLocalMaterialError::UnexpectedSigningSecretLength
        ))
    ));
}
