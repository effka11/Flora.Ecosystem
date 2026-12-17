use std::collections::HashSet;

use serde_json::{Value, json};
use uuid::Uuid;

use super::*;
use crate::{AeadParamsDto, KdfParamsDto, WordlistInfoDto};

fn uuid(value: u128) -> Uuid {
    Uuid::from_u128(value)
}

fn hybrid_signature(tag: &str) -> HybridSignatureV2Dto {
    HybridSignatureV2Dto {
        ed25519_base64_url: format!("ed25519-{tag}"),
        ml_dsa65_base64_url: format!("ml-dsa65-{tag}"),
    }
}

fn account_identity() -> AccountIdentityV2Dto {
    AccountIdentityV2Dto {
        ed25519_public_key_base64_url: "identity-ed25519".into(),
        ml_dsa65_public_key_base64_url: "identity-ml-dsa65".into(),
        signature: hybrid_signature("account"),
    }
}

fn device_bundle(account_identity: Option<AccountIdentityV2Dto>) -> UserDeviceKeyV2Dto {
    UserDeviceKeyV2Dto {
        version: 2,
        bundle_revision: 1,
        device_key_id: uuid(3),
        user_uuid: uuid(1),
        device_uuid: uuid(2),
        key_epoch_id: uuid(4),
        identity_dh_public_key_base64_url: "identity-dh".into(),
        signing_ed25519_public_key_base64_url: "signing-ed25519".into(),
        signing_ml_dsa65_public_key_base64_url: "signing-ml-dsa65".into(),
        signed_pre_key_id: uuid(5),
        signed_pre_key_dh_public_key_base64_url: "signed-pre-key-dh".into(),
        signed_pre_key_ml_kem_public_key_base64_url: "signed-pre-key-ml-kem".into(),
        one_time_pre_keys: vec![OneTimePreKeyV2Dto {
            pre_key_id: uuid(6),
            dh_public_key_base64_url: "one-time-dh".into(),
            ml_kem_public_key_base64_url: "one-time-ml-kem".into(),
        }],
        preview_key: None,
        device_signature: hybrid_signature("device"),
        account_identity,
    }
}

fn active_bundle() -> UserDeviceKeyV2Dto {
    device_bundle(Some(account_identity()))
}

fn key_backup() -> KeyBackupV2Dto {
    KeyBackupV2Dto {
        version: 2,
        backup_format_version: 2,
        backup_revision: 1,
        backup_key_id: uuid(7),
        user_uuid: uuid(1),
        primary_key_epoch_id: uuid(4),
        epoch_set_revision: 1,
        epoch_set_hash_base64_url: "a".repeat(43),
        kdf: KdfParamsDto {
            name: "argon2id".into(),
            memory_ki_b: 65_536,
            iterations: 3,
            parallelism: 1,
            salt_base64_url: "salt".into(),
        },
        aead: AeadParamsDto {
            name: "xchacha20-poly1305".into(),
            nonce_base64_url: "nonce".into(),
        },
        ciphertext_base64_url: "ciphertext".into(),
        created_at: "2026-11-28T00:00:00.000Z".into(),
        updated_at: "2026-11-28T00:00:00.000Z".into(),
    }
}

fn object_keys(value: &Value) -> Vec<String> {
    let mut keys: Vec<String> = value
        .as_object()
        .expect("JSON object")
        .keys()
        .cloned()
        .collect();
    keys.sort();
    keys
}

fn assert_keys(value: &Value, expected: &[&str]) {
    let mut expected: Vec<String> = expected.iter().map(|key| (*key).to_string()).collect();
    expected.sort();
    assert_eq!(object_keys(value), expected);
}

#[test]
fn active_device_bundle_uses_spec_field_names() {
    let bundle = active_bundle();
    let value = serde_json::to_value(&bundle).expect("bundle serializes");

    assert_keys(
        &value,
        &[
            "version",
            "bundleRevision",
            "deviceKeyId",
            "userUuid",
            "deviceUuid",
            "keyEpochId",
            "identityDhPublicKeyBase64Url",
            "signingEd25519PublicKeyBase64Url",
            "signingMlDsa65PublicKeyBase64Url",
            "signedPreKeyId",
            "signedPreKeyDhPublicKeyBase64Url",
            "signedPreKeyMlKemPublicKeyBase64Url",
            "oneTimePreKeys",
            "previewKey",
            "deviceSignature",
            "accountIdentity",
        ],
    );
    assert_eq!(value["version"], json!(2));
    assert_eq!(value["bundleRevision"], json!(1));
    assert!(
        value["previewKey"].is_null(),
        "previewKey is always present"
    );
    assert_keys(
        &value["oneTimePreKeys"][0],
        &[
            "preKeyId",
            "dhPublicKeyBase64Url",
            "mlKemPublicKeyBase64Url",
        ],
    );
    assert_keys(
        &value["deviceSignature"],
        &["ed25519Base64Url", "mlDsa65Base64Url"],
    );
    assert_keys(
        &value["accountIdentity"],
        &[
            "ed25519PublicKeyBase64Url",
            "mlDsa65PublicKeyBase64Url",
            "signature",
        ],
    );

    let parsed: UserDeviceKeyV2Dto = serde_json::from_value(value).expect("bundle deserializes");
    assert_eq!(parsed, bundle);
}

#[test]
fn pending_bundle_omits_account_identity() {
    let pending = device_bundle(None);
    let value = serde_json::to_value(&pending).expect("pending bundle serializes");
    assert!(
        value.get("accountIdentity").is_none(),
        "pending bundle carries no accountIdentity placeholder"
    );
    assert!(value["previewKey"].is_null());

    let parsed: UserDeviceKeyV2Dto =
        serde_json::from_value(value).expect("pending bundle deserializes");
    assert!(parsed.account_identity.is_none());
    assert_eq!(parsed, pending);

    let mut with_preview = active_bundle();
    with_preview.preview_key = Some(PreviewKeyV2Dto {
        key_id: uuid(8),
        dh_public_key_base64_url: "preview-dh".into(),
        ml_kem_public_key_base64_url: "preview-ml-kem".into(),
    });
    let value = serde_json::to_value(&with_preview).expect("preview bundle serializes");
    assert_keys(
        &value["previewKey"],
        &["keyId", "dhPublicKeyBase64Url", "mlKemPublicKeyBase64Url"],
    );
}

#[test]
fn pre_key_lease_request_descriptor_and_response() {
    let request = PreKeyLeaseRequestV2Dto {
        recipient_user_uuid: uuid(1),
        recipient_device_uuid: uuid(2),
        recipient_device_key_id: uuid(3),
        idempotency_key: uuid(9),
    };
    let value = serde_json::to_value(&request).expect("lease request serializes");
    assert_keys(
        &value,
        &[
            "recipientUserUuid",
            "recipientDeviceUuid",
            "recipientDeviceKeyId",
            "idempotencyKey",
        ],
    );
    let parsed: PreKeyLeaseRequestV2Dto =
        serde_json::from_value(value).expect("lease request deserializes");
    assert_eq!(parsed, request);

    let lease = PreKeyLeaseDescriptorV2Dto {
        lease_id: uuid(10),
        reserved_by_device_uuid: uuid(11),
        expires_at: "2026-11-28T00:10:00.000Z".into(),
        pre_key_id: uuid(6),
    };
    let value = serde_json::to_value(&lease).expect("lease descriptor serializes");
    assert_keys(
        &value,
        &["leaseId", "reservedByDeviceUuid", "expiresAt", "preKeyId"],
    );

    let response = PreKeyLeaseResponseV2Dto {
        device_key_bundle: active_bundle(),
        lease,
    };
    let value = serde_json::to_value(&response).expect("lease response serializes");
    assert_keys(&value, &["deviceKeyBundle", "lease"]);
    assert_eq!(value["lease"]["preKeyId"], json!(uuid(6)));
    assert!(value["deviceKeyBundle"]["oneTimePreKeys"].is_array());
}

#[test]
fn pre_key_lease_state_covers_all_states() {
    for (state, wire) in [
        (PreKeyStateV2::Available, "available"),
        (PreKeyStateV2::Reserved, "reserved"),
        (PreKeyStateV2::Consumed, "consumed"),
        (PreKeyStateV2::Discarded, "discarded"),
    ] {
        assert_eq!(serde_json::to_value(state).expect("state"), json!(wire));
    }

    let consumed = PreKeyLeaseStateV2Dto {
        pre_key_id: uuid(6),
        recipient_device_key_id: uuid(3),
        state: PreKeyStateV2::Consumed,
        lease_id: Some(uuid(10)),
        reserved_by_device_uuid: Some(uuid(11)),
        expires_at: Some("2026-11-28T00:10:00.000Z".into()),
        consumed_sender_device_uuid: Some(uuid(11)),
        consumed_session_id: Some("session-id".into()),
        updated_at: "2026-11-28T00:05:00.000Z".into(),
    };
    let value = serde_json::to_value(&consumed).expect("lease state serializes");
    assert_eq!(value["state"], json!("consumed"));
    assert_eq!(value["consumedSenderDeviceUuid"], json!(uuid(11)));
    assert_eq!(value["consumedSessionId"], json!("session-id"));
    let parsed: PreKeyLeaseStateV2Dto =
        serde_json::from_value(value).expect("lease state deserializes");
    assert_eq!(parsed, consumed);

    let available = PreKeyLeaseStateV2Dto {
        pre_key_id: uuid(6),
        recipient_device_key_id: uuid(3),
        state: PreKeyStateV2::Available,
        lease_id: None,
        reserved_by_device_uuid: None,
        expires_at: None,
        consumed_sender_device_uuid: None,
        consumed_session_id: None,
        updated_at: "2026-11-28T00:00:00.000Z".into(),
    };
    let value = serde_json::to_value(&available).expect("available state serializes");
    assert!(value.get("leaseId").is_none());
    assert!(value.get("consumedSessionId").is_none());
}

#[test]
fn device_record_keeps_status_out_of_signed_bundle() {
    let record = UserDeviceKeyV2RecordDto {
        bundle: active_bundle(),
        status: DeviceKeyStatusV2::Active,
        created_at: "2026-11-28T00:00:00.000Z".into(),
        updated_at: "2026-11-28T00:00:00.000Z".into(),
        last_seen_at: None,
        revoked_at: None,
    };
    let value = serde_json::to_value(&record).expect("device record serializes");
    assert!(value.get("bundle").is_none(), "bundle fields are flattened");
    assert_eq!(value["status"], json!("active"));
    assert_eq!(value["bundleRevision"], json!(1));
    assert!(value.get("lastSeenAt").is_none());

    let parsed: UserDeviceKeyV2RecordDto =
        serde_json::from_value(value).expect("device record deserializes");
    assert_eq!(parsed, record);
}

#[test]
fn approve_v2_carries_both_signature_halves() {
    let value = json!({
        "approvingDeviceUuid": uuid(12),
        "approvalSignatureBase64Url": "ed25519-approval",
        "approvalMlDsa65SignatureBase64Url": "ml-dsa65-approval",
        "newDeviceKeyId": uuid(3),
        "newDeviceSigningEd25519PublicKeyBase64Url": "signing-ed25519",
        "newDeviceSigningMlDsa65PublicKeyBase64Url": "signing-ml-dsa65",
    });
    let parsed: ApproveDeviceV2RequestDto =
        serde_json::from_value(value).expect("approve deserializes");
    assert_eq!(parsed.approving_device_uuid, uuid(12));
    assert_eq!(parsed.approval_signature_base64_url, "ed25519-approval");
    assert_eq!(
        parsed.approval_ml_dsa65_signature_base64_url,
        "ml-dsa65-approval"
    );

    let without_ml_dsa = json!({
        "approvingDeviceUuid": uuid(12),
        "approvalSignatureBase64Url": "ed25519-approval",
        "newDeviceKeyId": uuid(3),
        "newDeviceSigningEd25519PublicKeyBase64Url": "signing-ed25519",
        "newDeviceSigningMlDsa65PublicKeyBase64Url": "signing-ml-dsa65",
    });
    assert!(serde_json::from_value::<ApproveDeviceV2RequestDto>(without_ml_dsa).is_err());
}

#[test]
fn pending_devices_carries_auto_approve_uuids_and_defaults_when_absent() {
    let dto = PendingDevicesV2Dto {
        devices: vec![UserDeviceRefV2Dto {
            device_uuid: uuid(2),
            device_key_id: uuid(3),
        }],
        auto_approve_device_uuids: vec![uuid(2), uuid(8)],
    };
    let value = serde_json::to_value(&dto).expect("pending devices serialize");
    assert_keys(&value, &["devices", "autoApproveDeviceUuids"]);
    assert_eq!(value["autoApproveDeviceUuids"], json!([uuid(2), uuid(8)]));

    let parsed: PendingDevicesV2Dto = serde_json::from_value(value).expect("deserializes");
    assert_eq!(parsed, dto);

    let legacy = json!({ "devices": [] });
    let parsed: PendingDevicesV2Dto =
        serde_json::from_value(legacy).expect("payload without autoApproveDeviceUuids parses");
    assert!(parsed.auto_approve_device_uuids.is_empty());
}

#[test]
fn auto_approve_consent_request_is_closed_camel_case_and_requires_step_up_token() {
    let parsed: AutoApproveConsentV2RequestDto =
        serde_json::from_value(json!({ "stepUpToken": "opaque" })).expect("valid request");
    assert_eq!(parsed.step_up_token, "opaque");

    assert!(
        serde_json::from_value::<AutoApproveConsentV2RequestDto>(json!({
            "stepUpToken": "opaque",
            "deviceUuid": uuid(2).to_string(),
        }))
        .is_err(),
        "unknown keys are rejected"
    );
    assert!(
        serde_json::from_value::<AutoApproveConsentV2RequestDto>(json!({})).is_err(),
        "stepUpToken is required"
    );
    assert!(
        serde_json::from_value::<AutoApproveConsentV2RequestDto>(json!({
            "step_up_token": "opaque"
        }))
        .is_err(),
        "snake_case is not the wire name"
    );
    assert!(
        serde_json::from_value::<AutoApproveConsentV2RequestDto>(json!({
            "stepUpToken": "   "
        }))
        .is_err(),
        "blank stepUpToken is rejected"
    );
}

#[test]
fn epoch_set_manifest_uses_commitment_field_names() {
    let manifest = EpochSetManifestV2Dto {
        primary_key_epoch_id: uuid(4),
        epoch_set_revision: 1,
        key_epochs: vec![EpochSetManifestEntryV2Dto {
            key_epoch_id: uuid(4),
            status: EpochStatusV2::Locked,
            account_identity_ed25519_public_key_base64_url: "identity-ed25519".into(),
            account_identity_ml_dsa65_public_key_base64_url: "identity-ml-dsa65".into(),
        }],
    };
    let value = serde_json::to_value(&manifest).expect("manifest serializes");
    assert_keys(
        &value,
        &["primaryKeyEpochId", "epochSetRevision", "keyEpochs"],
    );
    assert_keys(
        &value["keyEpochs"][0],
        &[
            "keyEpochId",
            "status",
            "accountIdentityEd25519PublicKeyBase64Url",
            "accountIdentityMlDsa65PublicKeyBase64Url",
        ],
    );
    assert_eq!(value["keyEpochs"][0]["status"], json!("locked"));
    let parsed: EpochSetManifestV2Dto =
        serde_json::from_value(value).expect("manifest deserializes");
    assert_eq!(parsed, manifest);

    let request = json!({
        "keyBackup": key_backup(),
        "epochSetManifest": manifest,
    });
    let parsed: PutKeyBackupV2RequestDto =
        serde_json::from_value(request).expect("PUT key-backup deserializes");
    assert_eq!(parsed.epoch_set_manifest.epoch_set_revision, 1);
    assert_eq!(parsed.key_backup.backup_key_id, uuid(7));
}

#[test]
fn backup_v2_outer_fields_and_watermark() {
    let backup = key_backup();
    let value = serde_json::to_value(&backup).expect("key backup serializes");
    for key in [
        "version",
        "backupFormatVersion",
        "backupRevision",
        "backupKeyId",
        "userUuid",
        "primaryKeyEpochId",
        "epochSetRevision",
        "epochSetHashBase64Url",
        "kdf",
        "aead",
        "ciphertextBase64Url",
        "createdAt",
        "updatedAt",
    ] {
        assert!(value.get(key).is_some(), "missing {key}");
    }
    let parsed: KeyBackupV2Dto =
        serde_json::from_value(value.clone()).expect("key backup deserializes");
    assert_eq!(
        serde_json::to_value(&parsed).expect("reserialize"),
        value,
        "key backup round-trips"
    );

    let recovery = RecoveryBackupV2Dto {
        version: 2,
        recovery_format_version: 2,
        recovery_revision: 1,
        recovery_key_id: uuid(13),
        user_uuid: uuid(1),
        primary_key_epoch_id: uuid(4),
        epoch_set_revision: 1,
        epoch_set_hash_base64_url: "a".repeat(43),
        wordlist: WordlistInfoDto {
            id: "flora-recovery-en-v2".into(),
            words_count: 24,
        },
        kdf: backup.kdf.clone(),
        aead: backup.aead.clone(),
        ciphertext_base64_url: "ciphertext".into(),
        created_at: "2026-11-28T00:00:00.000Z".into(),
        updated_at: "2026-11-28T00:00:00.000Z".into(),
        used_at: None,
    };
    let value = serde_json::to_value(&recovery).expect("recovery backup serializes");
    assert_eq!(value["recoveryFormatVersion"], json!(2));
    assert!(value["usedAt"].is_null(), "usedAt is present as null");
    assert_keys(&value["wordlist"], &["id", "wordsCount"]);
    let parsed: RecoveryBackupV2Dto =
        serde_json::from_value(value.clone()).expect("recovery backup deserializes");
    assert_eq!(serde_json::to_value(&parsed).expect("reserialize"), value);

    let watermark = KeyBackupWatermarkV2Dto {
        primary_key_epoch_id: uuid(4),
        last_backup_revision: 3,
        last_recovery_revision: 2,
        updated_at: "2026-11-28T00:00:00.000Z".into(),
    };
    let value = serde_json::to_value(&watermark).expect("watermark serializes");
    assert_keys(
        &value,
        &[
            "primaryKeyEpochId",
            "lastBackupRevision",
            "lastRecoveryRevision",
            "updatedAt",
        ],
    );
    let parsed: KeyBackupWatermarkV2Dto =
        serde_json::from_value(value).expect("watermark deserializes");
    assert_eq!(parsed, watermark);

    let response = GetRecoveryBackupV2ResponseDto {
        recovery_backup: recovery,
        watermark,
        recovery_unlock_token: None,
        recovery_unlock_token_expires_at: None,
    };
    let value = serde_json::to_value(&response).expect("recovery response serializes");
    assert!(value.get("recoveryUnlockToken").is_none());
    assert!(value.get("watermark").is_some());
}

#[test]
fn unlock_complete_v2_carries_both_halves() {
    let value = json!({
        "resetRequestId": uuid(14),
        "idempotencyKey": uuid(15),
        "challengeId": uuid(16),
        "recoveredKeyEpochIds": [uuid(4)],
        "epochIdentityPublicKeys": [{
            "keyEpochId": uuid(4),
            "epochAccountIdentityPublicKeyBase64Url": "identity-ed25519",
            "epochAccountIdentityMlDsa65PublicKeyBase64Url": "identity-ml-dsa65",
        }],
        "epochUnlockSignatures": [{
            "keyEpochId": uuid(4),
            "ed25519Base64Url": "ed25519-unlock",
            "mlDsa65Base64Url": "ml-dsa65-unlock",
        }],
        "keyBackup": key_backup(),
        "newDeviceKeyId": uuid(3),
        "newDeviceKeyBundle": active_bundle(),
        "recoveryUnlockToken": "proof-token",
    });
    let parsed: UnlockCompleteV2RequestDto =
        serde_json::from_value(value).expect("unlock-complete deserializes");
    assert_eq!(
        parsed.epoch_identity_public_keys[0].epoch_account_identity_ml_dsa65_public_key_base64_url,
        "identity-ml-dsa65"
    );
    assert_eq!(
        parsed.epoch_unlock_signatures[0].ml_dsa65_base64_url,
        "ml-dsa65-unlock"
    );
    assert!(parsed.trusted_device_approval_token.is_none());

    let v1_signature = json!({
        "resetRequestId": uuid(14),
        "idempotencyKey": uuid(15),
        "challengeId": uuid(16),
        "recoveredKeyEpochIds": [uuid(4)],
        "epochIdentityPublicKeys": [{
            "keyEpochId": uuid(4),
            "epochAccountIdentityPublicKeyBase64Url": "identity-ed25519",
            "epochAccountIdentityMlDsa65PublicKeyBase64Url": "identity-ml-dsa65",
        }],
        "epochUnlockSignatures": [{
            "keyEpochId": uuid(4),
            "signatureBase64Url": "v1-signature",
        }],
        "keyBackup": key_backup(),
        "newDeviceKeyId": uuid(3),
        "newDeviceKeyBundle": active_bundle(),
    });
    assert!(
        serde_json::from_value::<UnlockCompleteV2RequestDto>(v1_signature).is_err(),
        "v1 signatureBase64Url is not accepted by the v2 DTO"
    );
}

#[test]
fn create_epoch_v2_covers_cutover_and_new_account() {
    let cutover = json!({
        "idempotencyKey": uuid(15),
        "uxConfirmationId": uuid(17),
        "accountRecoverySessionId": uuid(18),
        "stepUpToken": "step-up",
        "newKeyEpochId": uuid(4),
        "newEpochAccountIdentityPublicKeyBase64Url": "identity-ed25519",
        "newEpochAccountIdentityMlDsa65PublicKeyBase64Url": "identity-ml-dsa65",
        "newDeviceKeyId": uuid(3),
        "newDeviceKeyBundle": active_bundle(),
        "keyBackup": key_backup(),
    });
    let parsed: CreateEpochV2RequestDto =
        serde_json::from_value(cutover).expect("cutover bootstrap deserializes");
    assert_eq!(parsed.step_up_token.as_deref(), Some("step-up"));
    assert_eq!(parsed.account_recovery_session_id, Some(uuid(18)));

    let new_account = json!({
        "idempotencyKey": uuid(15),
        "uxConfirmationId": uuid(17),
        "newKeyEpochId": uuid(4),
        "newEpochAccountIdentityPublicKeyBase64Url": "identity-ed25519",
        "newEpochAccountIdentityMlDsa65PublicKeyBase64Url": "identity-ml-dsa65",
        "newDeviceKeyId": uuid(3),
        "newDeviceKeyBundle": active_bundle(),
        "keyBackup": key_backup(),
    });
    let parsed: CreateEpochV2RequestDto =
        serde_json::from_value(new_account).expect("new-account init deserializes");
    assert!(parsed.step_up_token.is_none());
    assert!(parsed.account_recovery_session_id.is_none());
    assert_eq!(parsed.new_device_key_bundle, active_bundle());
}

#[test]
fn create_epoch_v2_rejects_unknown_and_v1_fields() {
    let base = json!({
        "idempotencyKey": uuid(15),
        "uxConfirmationId": uuid(17),
        "newKeyEpochId": uuid(4),
        "newEpochAccountIdentityPublicKeyBase64Url": "identity-ed25519",
        "newEpochAccountIdentityMlDsa65PublicKeyBase64Url": "identity-ml-dsa65",
        "newDeviceKeyId": uuid(3),
        "newDeviceKeyBundle": active_bundle(),
        "keyBackup": key_backup(),
    });
    assert!(serde_json::from_value::<CreateEpochV2RequestDto>(base.clone()).is_ok());

    for field in [
        "newDeviceSigningPublicKeyBase64Url",
        "newDeviceAgreementPublicKeyBase64Url",
        "newDeviceKeyBundleHashBase64Url",
        "deviceSignature",
        "unexpectedField",
    ] {
        let mut body = base.clone();
        body[field] = json!("v1-value");
        assert!(
            serde_json::from_value::<CreateEpochV2RequestDto>(body).is_err(),
            "{field} must be rejected, not ignored (D46)"
        );
    }
}

#[test]
fn d2d_recovery_envelope_v2_single_envelope_fields() {
    let envelope = DeviceToDeviceRecoveryEnvelopeV2Dto {
        version: 2,
        recovery_request_id: uuid(19),
        user_uuid: uuid(1),
        source_device_uuid: uuid(20),
        target_device_uuid: uuid(21),
        target_device_key_id: uuid(22),
        transferred_key_epoch_ids: vec![uuid(4)],
        subset_key_epoch_ids: vec![uuid(4)],
        subset_index: 0,
        subset_count: 1,
        ephemeral_public_key_base64_url: "ephemeral".into(),
        kem_ciphertext_base64_url: "kem-ciphertext".into(),
        salt_base64_url: "salt".into(),
        aead: AeadParamsDto {
            name: "xchacha20-poly1305".into(),
            nonce_base64_url: "nonce".into(),
        },
        ciphertext_base64_url: "ciphertext".into(),
        source_signing_public_key: HybridPublicKeyV2Dto {
            ed25519_base64_url: "source-ed25519".into(),
            ml_dsa65_base64_url: "source-ml-dsa65".into(),
        },
        source_device_signature: hybrid_signature("source"),
    };
    let value = serde_json::to_value(&envelope).expect("D2D envelope serializes");
    assert_keys(
        &value,
        &[
            "version",
            "recoveryRequestId",
            "userUuid",
            "sourceDeviceUuid",
            "targetDeviceUuid",
            "targetDeviceKeyId",
            "transferredKeyEpochIds",
            "subsetKeyEpochIds",
            "subsetIndex",
            "subsetCount",
            "ephemeralPublicKeyBase64Url",
            "kemCiphertextBase64Url",
            "saltBase64Url",
            "aead",
            "ciphertextBase64Url",
            "sourceSigningPublicKey",
            "sourceDeviceSignature",
        ],
    );
    assert_eq!(value["subsetCount"], json!(1));
    assert_eq!(value["subsetIndex"], json!(0));
    assert_keys(&value["aead"], &["name", "nonceBase64Url"]);
    assert_keys(
        &value["sourceDeviceSignature"],
        &["ed25519Base64Url", "mlDsa65Base64Url"],
    );
    let parsed: DeviceToDeviceRecoveryEnvelopeV2Dto =
        serde_json::from_value(value.clone()).expect("D2D envelope deserializes");
    assert_eq!(
        serde_json::to_value(&parsed).expect("reserialize"),
        value,
        "D2D envelope round-trips"
    );
}

#[test]
fn error_codes_are_exact_spec_strings() {
    let expected: [(&str, u16); 30] = [
        ("messaging.e2e.wire.unsupported_suite", 400),
        ("messaging.e2e.wire.recipients_limit_exceeded", 400),
        ("messaging.e2e.wire.envelope_too_large", 400),
        ("messaging.e2e.wire.malformed_envelope", 400),
        ("messaging.e2e.wire.message_uuid_conflict", 409),
        ("messaging.e2e.wire.recipients_incomplete", 409),
        ("messaging.e2e.wire.prekey_lease_expired", 400),
        ("messaging.e2e.devices.prekey_lease_request_invalid", 400),
        ("messaging.e2e.devices.pending_limit_exceeded", 409),
        ("messaging.e2e.devices.bundle_revision_conflict", 409),
        ("messaging.e2e.devices.recover_key_envelope_invalid", 400),
        ("messaging.e2e.devices.recover_key_envelope_too_large", 413),
        ("messaging.e2e.devices.recover_key_subset_conflict", 409),
        ("messaging.e2e.epochs.step_up_required", 403),
        (
            "messaging.e2e.epochs.not_allowed_in_current_account_state",
            409,
        ),
        ("messaging.e2e.key_backup.unsupported_version", 400),
        ("messaging.e2e.key_backup.kdf_not_allowed", 400),
        ("messaging.e2e.key_backup.revision_below_watermark", 409),
        ("messaging.e2e.key_backup.revision_conflict", 409),
        ("messaging.e2e.key_backup.epoch_mismatch", 409),
        ("messaging.e2e.key_backup.identity_conflict", 409),
        ("messaging.e2e.key_backup.merge_conflict", 409),
        ("messaging.e2e.key_backup.manifest_mismatch", 409),
        ("messaging.e2e.key_backup.too_large", 413),
        ("messaging.e2e.recovery_backup.unsupported_version", 400),
        ("messaging.e2e.recovery_backup.kdf_not_allowed", 400),
        (
            "messaging.e2e.recovery_backup.revision_below_watermark",
            409,
        ),
        ("messaging.e2e.recovery_backup.revision_conflict", 409),
        ("messaging.e2e.recovery_backup.epoch_mismatch", 409),
        ("messaging.e2e.recovery_backup.not_found", 404),
    ];

    assert_eq!(FscpV2ErrorCode::ALL.len(), expected.len());
    let mut seen = HashSet::new();
    for (code, (wire, status)) in FscpV2ErrorCode::ALL.into_iter().zip(expected) {
        assert_eq!(code.as_str(), wire);
        assert_eq!(code.http_status(), status);
        assert_eq!(code.to_string(), wire);
        assert!(seen.insert(wire), "duplicate code {wire}");
    }
}

#[test]
fn limits_match_frozen_spec() {
    assert_eq!(FSCP_V2_MAX_DEVICE_BUNDLE_BYTES, 131_072);
    assert_eq!(FSCP_V2_MAX_ONE_TIME_PREKEYS, 48);
    assert_eq!(FSCP_V2_MAX_ACTIVE_DEVICES_PER_EPOCH, 16);
    assert_eq!(FSCP_V2_MAX_PENDING_DEVICES_PER_EPOCH, 16);
    assert_eq!(FSCP_V2_PENDING_DEVICE_TTL_SECONDS, 86_400);
    assert_eq!(FSCP_V2_MAX_RECIPIENTS, 32);
    assert_eq!(FSCP_V2_RESERVED_PREKEY_TTL_SECONDS, 600);
    assert_eq!(FSCP_V2_RETAINED_BUNDLE_REVISION_WINDOW_SECONDS, 1_800);
    assert_eq!(FSCP_V2_MAX_BACKUP_BYTES, 12_582_912);
    assert_eq!(FSCP_V2_MAX_BACKUP_PLAINTEXT_BYTES, 8_388_608);
    assert_eq!(FSCP_V2_MAX_BACKUP_EPOCH_BYTES, 4_194_304);
    assert_eq!(FSCP_V2_MAX_SESSION_STATE_BYTES, 98_304);
    assert_eq!(FSCP_V2_MAX_SESSIONS_PER_EPOCH, 256);
    assert_eq!(FSCP_V2_MAX_SKIPPED_KEYS, 512);
    assert_eq!(FSCP_V2_MAX_RATCHET_JUMP, 512);
    assert_eq!(FSCP_V2_MAX_D2D_ENVELOPE_BYTES, 4_194_304);
    assert_eq!(FSCP_V2_MAX_D2D_EPOCH_PLAINTEXT_BYTES, 2_097_152);
    assert_eq!(FSCP_V2_MAX_MEDIA_IMAGE_BYTES, 5_242_880);
    assert_eq!(FSCP_V2_MAX_MEDIA_VOICE_BYTES, 14_680_064);
    assert_eq!(FSCP_V2_MAX_MEDIA_VIDEO_BYTES, 37_748_736);
}

#[test]
fn backup_plaintext_sessions_carry_epochs_and_redact_secrets() {
    let plaintext = KeyBackupPlaintextV2Dto {
        primary_key_epoch_id: uuid(4),
        key_epochs: vec![KeyBackupEpochPlaintextV2Dto {
            key_epoch_id: uuid(4),
            status: EpochStatusV2::Active,
            root_key_base64_url: "root-secret".into(),
            account_identity_ed25519_private_key_base64_url: "ed-secret".into(),
            account_identity_ml_dsa65_private_key_base64_url: "ml-secret".into(),
            account_identity_ed25519_public_key_base64_url: "ed-public".into(),
            account_identity_ml_dsa65_public_key_base64_url: "ml-public".into(),
            conversation_sessions: vec![BackupConversationSessionV2Dto {
                own_device_uuid: uuid(2),
                conversation_uuid: uuid(23),
                peer_user_uuid: uuid(24),
                peer_device_uuid: uuid(25),
                session_id_base64_url: "session-id".into(),
                initiator_device_uuid: uuid(2),
                initiator_key_epoch_id: uuid(4),
                responder_key_epoch_id: uuid(26),
                ratchet_state_base64_url: "ratchet-secret".into(),
            }],
        }],
    };

    let value = serde_json::to_value(&plaintext).expect("plaintext serializes");
    assert_keys(&value, &["primaryKeyEpochId", "keyEpochs"]);
    assert_keys(
        &value["keyEpochs"][0],
        &[
            "keyEpochId",
            "status",
            "rootKeyBase64Url",
            "accountIdentityEd25519PrivateKeyBase64Url",
            "accountIdentityMlDsa65PrivateKeyBase64Url",
            "accountIdentityEd25519PublicKeyBase64Url",
            "accountIdentityMlDsa65PublicKeyBase64Url",
            "conversationSessions",
        ],
    );
    assert_keys(
        &value["keyEpochs"][0]["conversationSessions"][0],
        &[
            "ownDeviceUuid",
            "conversationUuid",
            "peerUserUuid",
            "peerDeviceUuid",
            "sessionIdBase64Url",
            "initiatorDeviceUuid",
            "initiatorKeyEpochId",
            "responderKeyEpochId",
            "ratchetStateBase64Url",
        ],
    );
    assert_eq!(
        value["keyEpochs"][0]["conversationSessions"][0]["initiatorKeyEpochId"],
        json!(uuid(4))
    );

    let parsed: KeyBackupPlaintextV2Dto =
        serde_json::from_value(value).expect("plaintext deserializes");
    assert_eq!(parsed, plaintext);

    let debug = format!("{plaintext:?}");
    for secret in ["root-secret", "ed-secret", "ml-secret", "ratchet-secret"] {
        assert!(!debug.contains(secret), "Debug leaks {secret}");
    }
    assert!(debug.contains(&uuid(4).to_string()), "ids stay inspectable");
}
