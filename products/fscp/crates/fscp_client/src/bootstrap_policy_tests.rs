//! Unit tests for the pure bootstrap policy (`bootstrap.ts` / `bootstrap.test.ts` parity).
//!
//! The TS suite can only reach the pure helpers through the orchestrator's mocks, so the
//! four `accountRequiresKeyRestore` cases are ported verbatim and the remaining helpers —
//! key equality, flexible base64 decoding, the decrypt/send gate and the
//! backup-over-local preference — are pinned directly.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use fscp_crypto::ed25519::Ed25519Keypair;

use crate::bootstrap_policy::{
    AccountRequiresKeyRestoreParams, AgreementPublicKeyError, E2E_STATE_NOT_INITIALIZED,
    FscpBootstrapResult, FscpBootstrapStatus, FscpPendingOperation, FscpTransportFailureClass,
    account_requires_key_restore, agreement_pubkeys_equal, can_decrypt_fscp, can_send_fscp,
    decode_agreement_public_key_bytes, has_decrypt_material, should_prefer_backup_over_local,
};
use crate::local_material::{
    AGREEMENT_PRIVATE_KEY_BYTES, FscpLocalMaterial, agreement_public_key_base64_url,
    derive_agreement_public_key_bytes,
};

/// Material whose agreement public key is driven by `seed`: distinct seeds give distinct keys.
fn material_with_agreement_scalar(seed: u8) -> FscpLocalMaterial {
    let agreement: [u8; AGREEMENT_PRIVATE_KEY_BYTES] =
        core::array::from_fn(|index| seed.wrapping_add(index as u8));
    let signing_seed: [u8; 32] = core::array::from_fn(|index| 7 + index as u8);
    let signing = Ed25519Keypair::from_seed(&signing_seed);
    FscpLocalMaterial::new(agreement, *signing.secret_key_bytes(), None)
}

/// The derived public key of `material` in the canonical unpadded base64url form.
fn public_key_b64(material: &FscpLocalMaterial) -> String {
    agreement_public_key_base64_url(material)
}

fn result_with(
    status: FscpBootstrapStatus,
    material: Option<FscpLocalMaterial>,
) -> FscpBootstrapResult {
    FscpBootstrapResult {
        status,
        material,
        local_pub_key: None,
        server_pub_key: None,
        pending_operation: None,
        failure: None,
    }
}

#[test]
fn status_strings_are_frozen() {
    let expected = [
        (FscpBootstrapStatus::Ready, "ready"),
        (FscpBootstrapStatus::NotInitialized, "not_initialized"),
        (FscpBootstrapStatus::NeedsRestore, "needs_restore"),
        (FscpBootstrapStatus::WrongPassword, "wrong_password"),
        (FscpBootstrapStatus::BackupNotFound, "backup_not_found"),
        (FscpBootstrapStatus::KeyMismatch, "key_mismatch"),
        (
            FscpBootstrapStatus::OrphanLocalProfile,
            "orphan_local_profile",
        ),
        (
            FscpBootstrapStatus::RegistrationPending,
            "registration_pending",
        ),
        (FscpBootstrapStatus::TransientError, "transient_error"),
    ];

    for (status, text) in expected {
        assert_eq!(status.as_str(), text);
        assert_eq!(status.to_string(), text);
        assert_eq!(
            serde_json::to_string(&status).expect("status serializes"),
            format!("\"{text}\"")
        );
    }
}

#[test]
fn pending_operation_strings_are_frozen() {
    let expected = [
        (FscpPendingOperation::Publish, "publish"),
        (FscpPendingOperation::SyncDeviceUuid, "sync_device_uuid"),
    ];

    for (operation, text) in expected {
        assert_eq!(operation.as_str(), text);
        assert_eq!(operation.to_string(), text);
        assert_eq!(
            serde_json::to_string(&operation).expect("operation serializes"),
            format!("\"{text}\"")
        );
    }
}

#[test]
fn failure_class_strings_are_frozen() {
    let expected = [
        (FscpTransportFailureClass::Transient, "transient"),
        (FscpTransportFailureClass::WrongPassword, "wrong_password"),
        (FscpTransportFailureClass::NotFound, "not_found"),
        (FscpTransportFailureClass::Permanent, "permanent"),
    ];

    for (failure, text) in expected {
        assert_eq!(failure.as_str(), text);
        assert_eq!(failure.to_string(), text);
        assert_eq!(
            serde_json::to_string(&failure).expect("failure class serializes"),
            format!("\"{text}\"")
        );
    }
}

#[test]
fn e2e_state_sentinel_is_pinned() {
    assert_eq!(E2E_STATE_NOT_INITIALIZED, "not_initialized");
}

#[test]
fn agreement_pubkeys_equal_compares_32_byte_values() {
    let key: [u8; 32] = core::array::from_fn(|index| index as u8);
    assert!(agreement_pubkeys_equal(&key, &key));

    let mut other = key;
    other[31] ^= 1;
    assert!(!agreement_pubkeys_equal(&key, &other));

    let mut first_byte_differs = key;
    first_byte_differs[0] ^= 0x80;
    assert!(!agreement_pubkeys_equal(&key, &first_byte_differs));
}

#[test]
fn agreement_pubkeys_equal_rejects_wrong_lengths() {
    let key: [u8; 32] = core::array::from_fn(|index| index as u8);

    let shorter = &key[..31];
    let longer = {
        let mut buffer = [0_u8; 33];
        buffer[..32].copy_from_slice(&key);
        buffer
    };

    assert!(!agreement_pubkeys_equal(shorter, &key));
    assert!(!agreement_pubkeys_equal(&key, shorter));
    assert!(!agreement_pubkeys_equal(&longer, &key));
    assert!(!agreement_pubkeys_equal(&key, &longer));
    assert!(!agreement_pubkeys_equal(&[], &[]));
    assert!(!agreement_pubkeys_equal(shorter, shorter));
}

#[test]
fn decodes_canonical_unpadded_base64url() {
    let key: [u8; 32] = core::array::from_fn(|index| (index as u8).wrapping_mul(7));
    let encoded = fscp_crypto::base64url::encode(&key);

    assert!(
        !encoded.contains('='),
        "fixture must be unpadded: {encoded}"
    );
    assert_eq!(
        decode_agreement_public_key_bytes(&encoded).expect("canonical base64url decodes"),
        key
    );
}

#[test]
fn decodes_standard_alphabet_with_padding() {
    let key = [0xFF_u8; 32];
    let encoded = STANDARD.encode(key);

    assert!(
        encoded.contains('/'),
        "fixture must use the standard alphabet"
    );
    assert!(encoded.ends_with('='), "fixture must be padded: {encoded}");
    assert_eq!(
        decode_agreement_public_key_bytes(&encoded).expect("standard base64 decodes"),
        key
    );
}

#[test]
fn decodes_padded_url_safe_alphabet() {
    let key = [0xFF_u8; 32];
    let padded_url_safe = STANDARD.encode(key).replace('+', "-").replace('/', "_");

    assert!(
        padded_url_safe.contains('_'),
        "fixture must use the URL-safe alphabet"
    );
    assert_eq!(
        decode_agreement_public_key_bytes(&padded_url_safe).expect("padded base64url decodes"),
        key
    );
}

#[test]
fn trims_surrounding_whitespace() {
    let key: [u8; 32] = core::array::from_fn(|index| index as u8);
    let encoded = format!("  \t{}\n", fscp_crypto::base64url::encode(&key));

    assert_eq!(
        decode_agreement_public_key_bytes(&encoded).expect("trimmed value decodes"),
        key
    );
}

#[test]
fn rejects_keys_that_are_not_32_bytes() {
    let short = [0xAB_u8; 16];
    let long = [0xCD_u8; 33];

    for encoded in [
        fscp_crypto::base64url::encode(&short),
        fscp_crypto::base64url::encode(&long),
        String::new(),
        STANDARD.encode([0u8; 16]),
    ] {
        assert_eq!(
            decode_agreement_public_key_bytes(&encoded),
            Err(AgreementPublicKeyError::WrongLength),
            "{encoded}"
        );
    }
}

#[test]
fn wrong_length_error_keeps_the_frozen_message() {
    let error: &dyn std::error::Error = &AgreementPublicKeyError::WrongLength;
    assert_eq!(
        error.to_string(),
        "FSCP: agreement public key must be 32 bytes."
    );
}

#[test]
fn rejects_values_that_are_not_base64() {
    for encoded in ["!!!!", "A", "not base64!", "кли"] {
        assert_eq!(
            decode_agreement_public_key_bytes(encoded),
            Err(AgreementPublicKeyError::NotBase64),
            "{encoded}"
        );
    }
}

#[test]
fn can_decrypt_and_can_send_require_ready_with_material() {
    let ready = result_with(
        FscpBootstrapStatus::Ready,
        Some(material_with_agreement_scalar(0x10)),
    );
    assert!(can_decrypt_fscp(&ready));
    assert!(can_send_fscp(&ready));
    assert!(has_decrypt_material(&ready));

    let ready_without_material = result_with(FscpBootstrapStatus::Ready, None);
    assert!(!can_decrypt_fscp(&ready_without_material));
    assert!(!can_send_fscp(&ready_without_material));
    assert!(!has_decrypt_material(&ready_without_material));
}

#[test]
fn can_decrypt_is_false_outside_ready_even_with_material() {
    for status in [
        FscpBootstrapStatus::NotInitialized,
        FscpBootstrapStatus::NeedsRestore,
        FscpBootstrapStatus::WrongPassword,
        FscpBootstrapStatus::BackupNotFound,
        FscpBootstrapStatus::KeyMismatch,
        FscpBootstrapStatus::OrphanLocalProfile,
        FscpBootstrapStatus::RegistrationPending,
        FscpBootstrapStatus::TransientError,
    ] {
        let result = result_with(status, Some(material_with_agreement_scalar(0x10)));
        assert!(!can_decrypt_fscp(&result), "{status}");
        assert!(!can_send_fscp(&result), "{status}");
        // Diagnostics still see the material: `transient_error` must keep working keys.
        assert!(has_decrypt_material(&result), "{status}");
    }
}

#[test]
fn requires_restore_when_server_already_has_a_pubkey() {
    assert!(account_requires_key_restore(
        AccountRequiresKeyRestoreParams {
            has_server_pub_key: true,
            e2e_state: E2E_STATE_NOT_INITIALIZED,
            has_key_backup: false,
        }
    ));
}

#[test]
fn requires_restore_when_messaging_e2e_is_initialized() {
    assert!(account_requires_key_restore(
        AccountRequiresKeyRestoreParams {
            has_server_pub_key: false,
            e2e_state: "active",
            has_key_backup: false,
        }
    ));
}

#[test]
fn requires_restore_when_key_backup_exists_on_server() {
    assert!(account_requires_key_restore(
        AccountRequiresKeyRestoreParams {
            has_server_pub_key: false,
            e2e_state: E2E_STATE_NOT_INITIALIZED,
            has_key_backup: true,
        }
    ));
}

#[test]
fn allows_new_identity_only_for_a_fresh_account() {
    assert!(!account_requires_key_restore(
        AccountRequiresKeyRestoreParams {
            has_server_pub_key: false,
            e2e_state: E2E_STATE_NOT_INITIALIZED,
            has_key_backup: false,
        }
    ));
}

#[test]
fn any_state_other_than_the_sentinel_requires_restore() {
    for e2e_state in ["active", "disabled", "pending", "", "Not_Initialized"] {
        assert!(
            account_requires_key_restore(AccountRequiresKeyRestoreParams {
                has_server_pub_key: false,
                e2e_state,
                has_key_backup: false,
            }),
            "{e2e_state}"
        );
    }
}

#[test]
fn prefers_neither_side_when_both_materials_are_the_same_keys() {
    let local = material_with_agreement_scalar(0x10);
    let restored = material_with_agreement_scalar(0x10);
    assert_eq!(
        derive_agreement_public_key_bytes(&local),
        derive_agreement_public_key_bytes(&restored)
    );

    assert_eq!(
        should_prefer_backup_over_local(&local, &restored, None),
        Ok(false)
    );
    assert_eq!(
        should_prefer_backup_over_local(&local, &restored, Some("ignored")),
        Ok(false)
    );
}

#[test]
fn prefers_the_backup_when_no_server_key_is_known() {
    let local = material_with_agreement_scalar(0x10);
    let restored = material_with_agreement_scalar(0x20);
    assert_ne!(
        derive_agreement_public_key_bytes(&local),
        derive_agreement_public_key_bytes(&restored)
    );

    for server_key in [None, Some(""), Some("   ")] {
        assert_eq!(
            should_prefer_backup_over_local(&local, &restored, server_key),
            Ok(true),
            "{server_key:?}"
        );
    }
}

#[test]
fn returns_true_when_only_the_backup_matches_the_server() {
    let local = material_with_agreement_scalar(0x10);
    let restored = material_with_agreement_scalar(0x20);
    let server_key = public_key_b64(&restored);

    assert_eq!(
        should_prefer_backup_over_local(&local, &restored, Some(server_key.as_str())),
        Ok(true)
    );
}

#[test]
fn returns_true_when_only_the_local_material_matches_the_server() {
    let local = material_with_agreement_scalar(0x10);
    let restored = material_with_agreement_scalar(0x20);
    let server_key = public_key_b64(&local);

    assert_eq!(
        should_prefer_backup_over_local(&local, &restored, Some(server_key.as_str())),
        Ok(true)
    );
}

#[test]
fn server_key_forms_are_compared_after_flexible_decoding() {
    let local = material_with_agreement_scalar(0x10);
    let restored = material_with_agreement_scalar(0x20);
    let padded_standard = STANDARD.encode(derive_agreement_public_key_bytes(&restored));
    let padded_url_safe = padded_standard.replace('+', "-").replace('/', "_");
    let surrounded = format!("  {padded_standard}  ");

    for server_key in [padded_standard, padded_url_safe, surrounded] {
        assert_eq!(
            should_prefer_backup_over_local(&local, &restored, Some(server_key.as_str())),
            Ok(true),
            "{server_key}"
        );
    }
}

#[test]
fn keeps_local_material_when_the_server_key_matches_neither() {
    let local = material_with_agreement_scalar(0x10);
    let restored = material_with_agreement_scalar(0x20);
    let third_party = material_with_agreement_scalar(0x30);
    let server_key = public_key_b64(&third_party);

    assert_ne!(server_key, public_key_b64(&local));
    assert_ne!(server_key, public_key_b64(&restored));
    assert_eq!(
        should_prefer_backup_over_local(&local, &restored, Some(server_key.as_str())),
        Ok(false)
    );
}

#[test]
fn rejects_an_unparsable_server_key_instead_of_picking_a_side() {
    let local = material_with_agreement_scalar(0x10);
    let restored = material_with_agreement_scalar(0x20);
    let short_key = fscp_crypto::base64url::encode(&[0xAB_u8; 16]);

    assert_eq!(
        should_prefer_backup_over_local(&local, &restored, Some("!!!")),
        Err(AgreementPublicKeyError::NotBase64)
    );
    assert_eq!(
        should_prefer_backup_over_local(&local, &restored, Some(short_key.as_str())),
        Err(AgreementPublicKeyError::WrongLength)
    );
}
