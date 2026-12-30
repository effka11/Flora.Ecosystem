#![cfg(feature = "fcs2")]

//! Device-material D2D roundtrip: `FscpV2DeviceMaterialV2` signs a real
//! kernel-built envelope through `D2dRecoverySignerV2`, and the target-side
//! `open_d2d_recovery_for_device_v2` helper opens it with the same material's
//! borrowed unwrap keys. Every signature, bundle and wrap is verified by the
//! kernel; no crypto is mocked.

use flora_client_fscp::v2::{
    FscpV2SessionRecordV2, FscpV2SessionStatus, decode_base64url_strict_v2, encode_base64url_v2,
};
use flora_client_fscp::v2_d2d::{
    D2dRecoveryError, D2dTargetExpectationV2, open_d2d_recovery_for_device_v2,
};
use flora_client_fscp::v2_material::{FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialV2};
use fscp_client::v2::{
    BackupAccountIdentityKeysV2, D2dBuildInputV2, D2dEpochInputV2, D2dRecoverySignerV2,
    D2dSealParamsV2, D2dUserConfirmationV2, build_d2d_recovery_v2, resolve_d2d_target_v2,
};
use fscp_core::v2::{canonical_json_v2_bytes, verify_active_device_bundle_v2};
use fscp_crypto::v2::{RootKey, SecureRandom, X25519SecretKey};
use serde_json::{Value, json};
use uuid::Uuid;

const USER: &str = "11111111-1111-4111-8111-111111111111";
const SOURCE_DEVICE: &str = "11111111-1111-4111-8111-111111111112";
const TARGET_DEVICE: &str = "11111111-1111-4111-8111-111111111113";
const EPOCH: &str = "11111111-1111-4111-8111-111111111114";
const SOURCE_SIGNED_PRE_KEY: &str = "11111111-1111-4111-8111-111111111115";
const TARGET_SIGNED_PRE_KEY: &str = "11111111-1111-4111-8111-111111111116";
const RECOVERY_REQUEST: &str = "11111111-1111-4111-8111-111111111117";
const CONVERSATION: &str = "11111111-1111-4111-8111-111111111118";

const SOURCE_IDENTITY_DH: [u8; 32] = [0x11; 32];
const SOURCE_SIGNING_ED25519: [u8; 32] = [0x12; 32];
const SOURCE_SIGNING_ML_DSA: [u8; 32] = [0x13; 32];
const SOURCE_SIGNED_PRE_KEY_DH: [u8; 32] = [0x14; 32];
const SOURCE_SIGNED_PRE_KEY_ML_KEM: [u8; 64] = [0x15; 64];
const SOURCE_ACCOUNT_ED25519: [u8; 32] = [0x51; 32];
const SOURCE_ACCOUNT_ML_DSA: [u8; 32] = [0x52; 32];

const TARGET_IDENTITY_DH: [u8; 32] = [0x21; 32];
const TARGET_SIGNING_ED25519: [u8; 32] = [0x22; 32];
const TARGET_SIGNING_ML_DSA: [u8; 32] = [0x23; 32];
const TARGET_SIGNED_PRE_KEY_DH: [u8; 32] = [0x24; 32];
const TARGET_SIGNED_PRE_KEY_ML_KEM: [u8; 64] = [0x25; 64];
const TARGET_ACCOUNT_ED25519: [u8; 32] = [0x61; 32];
const TARGET_ACCOUNT_ML_DSA: [u8; 32] = [0x62; 32];

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("fixture uuid")
}

struct SeedRandom;

impl SecureRandom for SeedRandom {
    fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), fscp_crypto::CryptoError> {
        for (index, byte) in dst.iter_mut().enumerate() {
            *byte = 0x70_u8.wrapping_add(index as u8);
        }
        Ok(())
    }
}

fn source_parts() -> FscpV2DeviceMaterialPartsV2<'static> {
    FscpV2DeviceMaterialPartsV2 {
        user_uuid: uuid(USER),
        device_uuid: uuid(SOURCE_DEVICE),
        key_epoch_id: uuid(EPOCH),
        signed_pre_key_id: uuid(SOURCE_SIGNED_PRE_KEY),
        identity_dh_secret_key: &SOURCE_IDENTITY_DH,
        signing_ed25519_secret_key: &SOURCE_SIGNING_ED25519,
        signing_ml_dsa_65_seed: &SOURCE_SIGNING_ML_DSA,
        signed_pre_key_dh_secret_key: &SOURCE_SIGNED_PRE_KEY_DH,
        signed_pre_key_ml_kem_seed: &SOURCE_SIGNED_PRE_KEY_ML_KEM,
        one_time_pre_keys: &[],
        account_identity_ed25519_secret_key: &SOURCE_ACCOUNT_ED25519,
        account_identity_ml_dsa_65_seed: &SOURCE_ACCOUNT_ML_DSA,
        preview_key: None,
    }
}

fn target_parts() -> FscpV2DeviceMaterialPartsV2<'static> {
    FscpV2DeviceMaterialPartsV2 {
        user_uuid: uuid(USER),
        device_uuid: uuid(TARGET_DEVICE),
        key_epoch_id: uuid(EPOCH),
        signed_pre_key_id: uuid(TARGET_SIGNED_PRE_KEY),
        identity_dh_secret_key: &TARGET_IDENTITY_DH,
        signing_ed25519_secret_key: &TARGET_SIGNING_ED25519,
        signing_ml_dsa_65_seed: &TARGET_SIGNING_ML_DSA,
        signed_pre_key_dh_secret_key: &TARGET_SIGNED_PRE_KEY_DH,
        signed_pre_key_ml_kem_seed: &TARGET_SIGNED_PRE_KEY_ML_KEM,
        one_time_pre_keys: &[],
        account_identity_ed25519_secret_key: &TARGET_ACCOUNT_ED25519,
        account_identity_ml_dsa_65_seed: &TARGET_ACCOUNT_ML_DSA,
        preview_key: None,
    }
}

/// One §10.1 `conversationSessions[]` object with a valid ratchet state.
fn session_entry() -> Value {
    let session_id = encode_base64url_v2(&[0x90; 32]);
    let dh_self_private = X25519SecretKey::from_bytes([0x72; 32]);
    let state = json!({
        "version": 2,
        "sessionIdBase64Url": session_id,
        "initiatorDeviceUuid": uuid(SOURCE_DEVICE).to_string(),
        "initiatorKeyEpochId": uuid(EPOCH).to_string(),
        "responderKeyEpochId": uuid(EPOCH).to_string(),
        "rootKey": encode_base64url_v2(&[0x61; 32]),
        "dhSelfPrivate": encode_base64url_v2(dh_self_private.as_bytes()),
        "dhSelfPublic": encode_base64url_v2(dh_self_private.public_key().as_bytes()),
        "dhPeerPublic": encode_base64url_v2(&[0x64; 32]),
        "sendChainKey": encode_base64url_v2(&[0x65; 32]),
        "recvChainKey": encode_base64url_v2(&[0x66; 32]),
        "sendN": 0,
        "recvN": 0,
        "pn": 0,
        "skipped": [],
    });
    let canonical = canonical_json_v2_bytes(&state).expect("state canonical");
    json!({
        "ownDeviceUuid": uuid(TARGET_DEVICE).to_string(),
        "conversationUuid": uuid(CONVERSATION).to_string(),
        "peerUserUuid": uuid(USER).to_string(),
        "peerDeviceUuid": uuid(SOURCE_DEVICE).to_string(),
        "sessionIdBase64Url": session_id,
        "initiatorDeviceUuid": uuid(SOURCE_DEVICE).to_string(),
        "initiatorKeyEpochId": uuid(EPOCH).to_string(),
        "responderKeyEpochId": uuid(EPOCH).to_string(),
        "ratchetStateBase64Url": encode_base64url_v2(&canonical),
    })
}

fn build_envelope(
    source: &FscpV2DeviceMaterialV2,
    target_material: &FscpV2DeviceMaterialV2,
    sessions: &[Value],
) -> (Value, Value) {
    let source_bundle = source.active_device_bundle().expect("source active bundle");
    let target_bundle = target_material
        .active_device_bundle()
        .expect("target active bundle");
    let target = resolve_d2d_target_v2(
        uuid(USER),
        target_material.device_uuid(),
        target_material.device_key_id(),
        &target_bundle,
        None,
        None,
    )
    .expect("resolve target");
    let source_parts = source.export_parts();
    let (source_ed25519_public, source_ml_dsa_public) = source.account_identity_public();
    let root_key = RootKey::from_bytes([0x71; 32]);
    let epochs = [D2dEpochInputV2 {
        key_epoch_id: uuid(EPOCH),
        root_key: &root_key,
        identity: BackupAccountIdentityKeysV2 {
            ed25519_private_key: &source_parts.account_identity_ed25519_secret_key[..],
            ml_dsa65_private_key: &source_parts.account_identity_ml_dsa_65_seed[..],
            ed25519_public_key: &source_ed25519_public,
            ml_dsa65_public_key: &source_ml_dsa_public,
        },
        conversation_sessions: sessions,
    }];
    let confirmation = D2dUserConfirmationV2::confirmed(target.fingerprint(uuid(USER)).hex);
    let seal = D2dSealParamsV2 {
        salt: [0x51; 32],
        nonce: [0x52; 24],
    };
    let input = D2dBuildInputV2 {
        recovery_request_id: uuid(RECOVERY_REQUEST),
        user_uuid: uuid(USER),
        source_device_uuid: source.device_uuid(),
        target: &target,
        confirmation: Some(&confirmation),
        epochs: &epochs,
        seal: &seal,
    };
    let built = build_d2d_recovery_v2(&input, source, &mut SeedRandom).expect("build envelope");
    (built.into_envelope(), source_bundle)
}

fn expectation(target: &FscpV2DeviceMaterialV2) -> D2dTargetExpectationV2 {
    D2dTargetExpectationV2 {
        user_uuid: uuid(USER),
        device_uuid: target.device_uuid(),
        device_key_id: target.device_key_id(),
        recovery_request_id: uuid(RECOVERY_REQUEST),
        source_device_uuid: uuid(SOURCE_DEVICE),
        expires_at_unix_seconds: 2_000_000_000,
        now_unix_seconds: 1_999_999_999,
    }
}

#[test]
fn device_material_signs_and_opens_a_d2d_envelope_roundtrip() {
    let source = FscpV2DeviceMaterialV2::from_parts(source_parts()).expect("source material");
    let target = FscpV2DeviceMaterialV2::from_parts(target_parts()).expect("target material");
    let public = D2dRecoverySignerV2::signing_public_key(&source);
    assert_eq!(
        public.ed25519_base64_url,
        encode_base64url_v2(&source.signing_ed25519_public_key())
    );
    assert_eq!(
        public.ml_dsa65_base64_url,
        encode_base64url_v2(&source.signing_ml_dsa_65_public_key())
    );

    let sessions = [session_entry()];
    let (envelope, source_bundle) = build_envelope(&source, &target, &sessions);
    assert_eq!(
        envelope["sourceSigningPublicKey"]["ed25519Base64Url"],
        public.ed25519_base64_url
    );
    assert_eq!(
        envelope["sourceSigningPublicKey"]["mlDsa65Base64Url"],
        public.ml_dsa65_base64_url
    );

    let opened =
        open_d2d_recovery_for_device_v2(&envelope, &expectation(&target), &source_bundle, &target)
            .expect("open with device material");
    assert_eq!(opened.recovery_request_id(), uuid(RECOVERY_REQUEST));
    assert_eq!(opened.source_device_uuid(), uuid(SOURCE_DEVICE));
    assert_eq!(opened.target_device_uuid(), target.device_uuid());
    assert_eq!(opened.target_device_key_id(), target.device_key_id());
    assert_eq!(opened.transferred_key_epoch_ids(), &[uuid(EPOCH)]);

    let epochs = opened.epochs();
    assert_eq!(epochs.len(), 1);
    let epoch = &epochs[0];
    assert_eq!(epoch.key_epoch_id, uuid(EPOCH));
    assert_eq!(
        encode_base64url_v2(epoch.root_key.as_bytes()),
        encode_base64url_v2(&[0x71; 32])
    );
    let (source_ed25519, source_ml_dsa) = source.account_identity_public();
    assert_eq!(epoch.ed25519_public_key, source_ed25519);
    assert_eq!(epoch.ml_dsa_65_public_key, source_ml_dsa);
    assert_eq!(epoch.ed25519_private_key(), &SOURCE_ACCOUNT_ED25519);
    assert_eq!(epoch.ml_dsa_65_private_key(), &SOURCE_ACCOUNT_ML_DSA);
    assert_eq!(epoch.conversation_sessions(), &sessions[..]);

    let recovered = target
        .with_recovered_account_identity(
            epoch.ed25519_private_key(),
            epoch.ml_dsa_65_private_key(),
            &epoch.ed25519_public_key,
            &epoch.ml_dsa_65_public_key,
        )
        .expect("recovered material");
    assert_eq!(recovered.device_uuid(), target.device_uuid());
    assert_eq!(recovered.device_key_id(), target.device_key_id());
    assert_eq!(
        recovered.account_identity_public(),
        (source_ed25519, source_ml_dsa.clone())
    );
    assert_ne!(
        recovered.account_identity_public(),
        target.account_identity_public()
    );
    let active = recovered
        .active_device_bundle()
        .expect("recovered active bundle");
    let verified = verify_active_device_bundle_v2(&active).expect("kernel verifies active bundle");
    assert_eq!(verified.account_identity_ed25519_public_key, source_ed25519);
    assert_eq!(
        verified.account_identity_ml_dsa_65_public_key,
        source_ml_dsa
    );
}

#[test]
fn open_helper_rejects_expiry_target_and_source_bundle_before_unwrap() {
    let source = FscpV2DeviceMaterialV2::from_parts(source_parts()).expect("source material");
    let target = FscpV2DeviceMaterialV2::from_parts(target_parts()).expect("target material");
    let (envelope, source_bundle) = build_envelope(&source, &target, &[session_entry()]);

    let mut expired = expectation(&target);
    expired.now_unix_seconds = expired.expires_at_unix_seconds;
    let error = open_d2d_recovery_for_device_v2(&envelope, &expired, &source_bundle, &target)
        .expect_err("the TTL boundary rejects");
    assert_eq!(error, D2dRecoveryError::Expired);

    let mut wrong_target = expectation(&target);
    wrong_target.device_uuid = uuid(SOURCE_DEVICE);
    let error = open_d2d_recovery_for_device_v2(&envelope, &wrong_target, &source_bundle, &target)
        .expect_err("another target device rejects");
    assert_eq!(
        error,
        D2dRecoveryError::EnvelopeRejected("targetDeviceUuid")
    );

    let error =
        open_d2d_recovery_for_device_v2(&envelope, &expectation(&target), &json!({}), &target)
            .expect_err("malformed source bundle rejects");
    assert!(
        matches!(
            &error,
            D2dRecoveryError::EnvelopeRejectedOwned(detail) if detail.starts_with("source bundle:")
        ),
        "expected source bundle rejection, got {error:?}"
    );
}

#[test]
fn session_record_conversion_validates_the_ratchet_state_before_returning() {
    let valid = session_entry();
    let record = FscpV2SessionRecordV2::from_backup_json_v2(&valid).expect("valid session");
    assert_eq!(record.status, FscpV2SessionStatus::Ready);
    assert_eq!(record.consecutive_key_mismatches, 0);
    assert_eq!(
        record.session_id,
        valid["sessionIdBase64Url"].as_str().expect("session id")
    );
    assert!(record.into_session().is_ok());

    let mut broken = valid;
    let encoded = broken["ratchetStateBase64Url"]
        .as_str()
        .expect("encoded state");
    let bytes = decode_base64url_strict_v2(encoded).expect("state bytes");
    let mut state: Value = serde_json::from_slice(&bytes).expect("state json");
    state["dhSelfPublic"] = json!(encode_base64url_v2(&[0x99; 32]));
    let canonical = canonical_json_v2_bytes(&state).expect("canonical state");
    broken["ratchetStateBase64Url"] = json!(encode_base64url_v2(&canonical));
    assert!(FscpV2SessionRecordV2::from_backup_json_v2(&broken).is_err());

    let mut missing_state = json!({
        "ownDeviceUuid": uuid(TARGET_DEVICE).to_string(),
        "sessionIdBase64Url": encode_base64url_v2(&[0x90; 32]),
    });
    assert!(FscpV2SessionRecordV2::from_backup_json_v2(&missing_state).is_err());
    missing_state["ratchetStateBase64Url"] = json!("not base64url!");
    assert!(FscpV2SessionRecordV2::from_backup_json_v2(&missing_state).is_err());
}
