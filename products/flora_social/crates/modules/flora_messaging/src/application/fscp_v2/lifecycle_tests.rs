//! FCS2-3a-2b tests: backup/recovery, `POST epochs`, unlock-complete, device
//! bundle/approve, D2D recovery v2 (`fscp_v2.md` §3.2–§3.7/§10).
//!
//! Все ветки — на in-memory `FakeStore` (без PostgreSQL). Подписи строятся
//! тестовыми Ed25519/ML-DSA-65 ключами и проверяются теми же `fscp_core::v2`
//! верификаторами, что и в production-пути.

use std::sync::{Arc, Mutex};

use flora_auth_contracts::{
    AccountRecoverySessionError, AccountRecoverySessionVerifier, BoxFuture as AuthBoxFuture,
    DeviceApprovalPolicy, StepUpTokenError, StepUpTokenVerifier, TrustedDeviceVerifier,
    VerifiedAccountRecoverySession, VerifiedStepUpToken,
};
use flora_messaging_contracts::{
    AeadParamsDto, ApproveDeviceV2RequestDto, CreateEpochV2RequestDto, DeviceKeyStatusV2,
    EpochIdentityPublicKeyV2Dto, EpochSetManifestEntryV2Dto, EpochSetManifestV2Dto, EpochStatusV2,
    EpochUnlockSignatureV2Dto, FscpV2ErrorCode, HistoryBackupAeadParamsV2Dto,
    HistoryBackupKdfParamsV2Dto, HistoryBackupRecordV2Dto, KdfParamsDto, KeyBackupV2Dto,
    PostDeviceRecoveryEnvelopeRequestDto, PutKeyBackupV2RequestDto, RecoveryBackupV2Dto,
    UnlockCompleteV2RequestDto, UserDeviceKeyV2Dto, WordlistInfoDto,
};
use flora_shared::time_fmt::format_utc_millis;
use fscp_core::v2::backup::{EpochSetEntryV2, epoch_set_hash_v2};
use fscp_core::v2::bundle::{ACCOUNT_DEVICE_BINDING_DOMAIN, DEVICE_KEY_BUNDLE_DOMAIN};
use fscp_core::v2::canonical::canonical_json_v2_bytes;
use fscp_core::v2::d2d::{d2d_canonical_without_signature_v2, d2d_signature_preimage_v2};
use fscp_core::v2::device_proof::{DeviceRequestProofFieldsV2, device_request_proof_preimage_v2};
use fscp_core::v2::ids::{device_key_id_v2, encode_base64url_v2};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    FakeIdempotencyRecord, FakeState, FakeStore, FakeUnlockChallenge, RECEIVER, RECEIVER_DEVICE,
    RECEIVER_DEVICE_KEY_ID, RECEIVER_EPOCH, SENDER, SENDER_DEVICE, SENDER_DEVICE_KEY_ID,
    SENDER_EPOCH, block_on, now, record, seed_epoch, store,
};
use crate::application::fscp_v2::backup::FscpV2BackupService;
use crate::application::fscp_v2::d2d::FscpV2D2dService;
use crate::application::fscp_v2::devices::{DEVICE_APPROVE_DOMAIN_V2, FscpV2DeviceService};
use crate::application::fscp_v2::epochs::FscpV2EpochService;
use crate::application::fscp_v2::error::FscpV2LifecycleReject;
use crate::application::fscp_v2::proof::{
    DeviceProofReject, FscpV2DeviceProofService, VerifiedV2Device,
};
use crate::application::fscp_v2::recovery_gate::RecoverySessionGate;
use crate::application::fscp_v2::step_up::StepUpGate;
use crate::application::fscp_v2::types::{
    BoxFuture, FscpV2AcceptedSend, FscpV2AccountState, FscpV2ActiveDevice, FscpV2ApproveOutcome,
    FscpV2ApproveWrite, FscpV2D2dEnvelopeWrite, FscpV2D2dStoreError, FscpV2DeviceBundleOutcome,
    FscpV2DeviceBundleWrite, FscpV2DeviceRecord, FscpV2EpochIdentity, FscpV2EpochIdentityWrite,
    FscpV2EpochRecord, FscpV2EpochWrite, FscpV2EpochWriteOutcome, FscpV2GenesisDevice,
    FscpV2HistoryBackupWrite, FscpV2HistoryWriteOutcome, FscpV2Idempotency, FscpV2KeyBackupWrite,
    FscpV2LeaseKey, FscpV2LeaseRow, FscpV2PendingDevice, FscpV2PersistOutcome,
    FscpV2RecoveryBackupWrite, FscpV2ReserveLease, FscpV2ReserveOutcome, FscpV2RetainedBundle,
    FscpV2StateTransition, FscpV2Store, FscpV2StoredApproval, FscpV2StoredD2dEnvelope,
    FscpV2StoredHistoryBackup, FscpV2StoredKeyBackup, FscpV2StoredRecoveryBackup, FscpV2StoredSend,
    FscpV2UnlockWrite, FscpV2UnlockWriteOutcome, FscpV2WriteOutcome,
};
use crate::application::fscp_v2::unlock::{FscpV2UnlockService, UNLOCK_V2_IDEMPOTENCY_SCOPE};
use crate::infrastructure::E2eProofTokens;

// ── Signing fixtures ────────────────────────────────────────────────────────

struct TestSigner {
    ed_seed: [u8; 32],
    ml_seed: [u8; 32],
}

impl TestSigner {
    fn from_seed(seed: u8) -> Self {
        Self {
            ed_seed: [seed; 32],
            ml_seed: [seed ^ 0x5a; 32],
        }
    }

    fn ed_public_b64(&self) -> String {
        let key = ed25519_dalek::SigningKey::from_bytes(&self.ed_seed);
        encode_base64url_v2(&key.verifying_key().to_bytes())
    }

    fn ml_public_b64(&self) -> String {
        use ml_dsa::Keypair as _;
        encode_base64url_v2(ml_key(self).verifying_key().encode().as_slice())
    }
}

fn ml_key(signer: &TestSigner) -> ml_dsa::SigningKey<ml_dsa::MlDsa65> {
    ml_dsa::SigningKey::from_seed(&ml_dsa::Seed::from(signer.ml_seed))
}

fn hybrid_sign(signer: &TestSigner, message: &[u8]) -> (String, String) {
    let ed_key = ed25519_dalek::SigningKey::from_bytes(&signer.ed_seed);
    let ed_signature = ed25519_dalek::Signer::sign(&ed_key, message);
    let ml_signature = ml_dsa::Signer::try_sign(&ml_key(signer), message).expect("ml-dsa sign");
    (
        encode_base64url_v2(&ed_signature.to_bytes()),
        encode_base64url_v2(ml_signature.encode().as_slice()),
    )
}

fn key32(byte: u8) -> String {
    encode_base64url_v2(&[byte; 32])
}

fn hash32(byte: u8) -> String {
    encode_base64url_v2(&[byte; 32])
}

struct BundleSpec<'a> {
    user_uuid: Uuid,
    device_uuid: Uuid,
    key_epoch_id: Uuid,
    bundle_revision: u64,
    signed_pre_key_id: Uuid,
    device_signer: &'a TestSigner,
    identity: Option<&'a TestSigner>,
    pre_key_ids: Vec<Uuid>,
}

fn device_bundle(spec: &BundleSpec<'_>) -> Value {
    let device_key_id = device_key_id_v2(&spec.user_uuid, &spec.device_uuid, &spec.key_epoch_id);
    let mut bundle = json!({
        "version": 2,
        "bundleRevision": spec.bundle_revision,
        "deviceKeyId": device_key_id.to_string(),
        "userUuid": spec.user_uuid.to_string(),
        "deviceUuid": spec.device_uuid.to_string(),
        "keyEpochId": spec.key_epoch_id.to_string(),
        "identityDhPublicKeyBase64Url": key32(0x11),
        "signingEd25519PublicKeyBase64Url": spec.device_signer.ed_public_b64(),
        "signingMlDsa65PublicKeyBase64Url": spec.device_signer.ml_public_b64(),
        "signedPreKeyId": spec.signed_pre_key_id.to_string(),
        "signedPreKeyDhPublicKeyBase64Url": key32(0x22),
        "signedPreKeyMlKemPublicKeyBase64Url": encode_base64url_v2(&[0x33; 1184]),
        "oneTimePreKeys": spec.pre_key_ids.iter().map(|pre_key_id| json!({
            "preKeyId": pre_key_id.to_string(),
            "dhPublicKeyBase64Url": key32(0x44),
            "mlKemPublicKeyBase64Url": encode_base64url_v2(&[0x55; 1184]),
        })).collect::<Vec<_>>(),
        "previewKey": Value::Null,
    });
    if let Some(identity) = spec.identity {
        bundle["accountIdentity"] = json!({
            "ed25519PublicKeyBase64Url": identity.ed_public_b64(),
            "mlDsa65PublicKeyBase64Url": identity.ml_public_b64(),
        });
    }
    let mut preimage = bundle.clone();
    let object = preimage.as_object_mut().expect("bundle object");
    object.remove("deviceSignature");
    if let Some(account) = object.get_mut("accountIdentity") {
        account
            .as_object_mut()
            .expect("account identity")
            .remove("signature");
    }
    let canonical = canonical_json_v2_bytes(&preimage).expect("bundle canonical");
    let device_preimage = [
        DEVICE_KEY_BUNDLE_DOMAIN.as_bytes(),
        b" | ",
        canonical.as_slice(),
    ]
    .concat();
    let (ed25519, ml_dsa) = hybrid_sign(spec.device_signer, &device_preimage);
    bundle["deviceSignature"] = json!({
        "ed25519Base64Url": ed25519,
        "mlDsa65Base64Url": ml_dsa,
    });
    if let Some(identity) = spec.identity {
        let account_preimage = [
            ACCOUNT_DEVICE_BINDING_DOMAIN.as_bytes(),
            b" | ",
            canonical.as_slice(),
        ]
        .concat();
        let (ed25519, ml_dsa) = hybrid_sign(identity, &account_preimage);
        bundle["accountIdentity"]["signature"] = json!({
            "ed25519Base64Url": ed25519,
            "mlDsa65Base64Url": ml_dsa,
        });
    }
    bundle
}

fn bundle_dto(spec: &BundleSpec<'_>) -> UserDeviceKeyV2Dto {
    serde_json::from_value(device_bundle(spec)).expect("bundle dto")
}

// ── Backup fixtures ─────────────────────────────────────────────────────────

fn kdf(iterations: i32) -> KdfParamsDto {
    KdfParamsDto {
        name: "argon2id".into(),
        memory_ki_b: 65536,
        iterations,
        parallelism: 1,
        salt_base64_url: encode_base64url_v2(&[0x66; 16]),
    }
}

fn aead() -> AeadParamsDto {
    AeadParamsDto {
        name: "xchacha20-poly1305".into(),
        nonce_base64_url: encode_base64url_v2(&[0x77; 24]),
    }
}

fn key_backup(primary: Uuid, revision: u64, epoch_revision: u64, hash: &str) -> KeyBackupV2Dto {
    KeyBackupV2Dto {
        version: 2,
        backup_format_version: 2,
        backup_revision: revision,
        backup_key_id: Uuid::from_u128(0xbacc_aaaa_aaaa_aaaa_aaaa_aaaa_aaaa_aaaa),
        user_uuid: SENDER,
        primary_key_epoch_id: primary,
        epoch_set_revision: epoch_revision,
        epoch_set_hash_base64_url: hash.to_string(),
        kdf: kdf(3),
        aead: aead(),
        ciphertext_base64_url: encode_base64url_v2(b"opaque-ciphertext"),
        created_at: "2026-11-28T00:00:00.000Z".into(),
        updated_at: "2026-11-28T00:00:00.000Z".into(),
    }
}

fn manifest(
    primary: Uuid,
    epoch_revision: u64,
    entries: &[(Uuid, EpochStatusV2, String, String)],
) -> EpochSetManifestV2Dto {
    EpochSetManifestV2Dto {
        primary_key_epoch_id: primary,
        epoch_set_revision: epoch_revision,
        key_epochs: entries
            .iter()
            .map(
                |(key_epoch_id, status, ed25519, ml_dsa65)| EpochSetManifestEntryV2Dto {
                    key_epoch_id: *key_epoch_id,
                    status: *status,
                    account_identity_ed25519_public_key_base64_url: ed25519.clone(),
                    account_identity_ml_dsa65_public_key_base64_url: ml_dsa65.clone(),
                },
            )
            .collect(),
    }
}

fn manifest_hash(primary: Uuid, entries: &[(Uuid, EpochStatusV2, String, String)]) -> String {
    let ids: Vec<String> = entries.iter().map(|entry| entry.0.to_string()).collect();
    let statuses: Vec<&'static str> = entries
        .iter()
        .map(|entry| match entry.1 {
            EpochStatusV2::Active => "active",
            EpochStatusV2::Locked => "locked",
            EpochStatusV2::Recovered => "recovered",
            EpochStatusV2::Retired => "retired",
        })
        .collect();
    let commitment: Vec<EpochSetEntryV2<'_>> = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| EpochSetEntryV2 {
            key_epoch_id: &ids[index],
            status: statuses[index],
            ed25519_public_key_base64_url: &entry.2,
            ml_dsa65_public_key_base64_url: &entry.3,
        })
        .collect();
    epoch_set_hash_v2(&primary.to_string(), &commitment).expect("manifest hash")
}

fn identity_entry(epoch: Uuid, identity: &TestSigner) -> (Uuid, EpochStatusV2, String, String) {
    (
        epoch,
        EpochStatusV2::Active,
        identity.ed_public_b64(),
        identity.ml_public_b64(),
    )
}

// ── Services ────────────────────────────────────────────────────────────────

struct StubStepUp {
    user_uuid: Uuid,
    valid: bool,
}

impl StepUpTokenVerifier for StubStepUp {
    fn verify_step_up_token<'a>(
        &'a self,
        _user_uuid: Uuid,
        token: &'a str,
    ) -> AuthBoxFuture<'a, Result<VerifiedStepUpToken, StepUpTokenError>> {
        let user_uuid = self.user_uuid;
        let valid = self.valid && token == "step-up-token";
        Box::pin(async move {
            if valid {
                Ok(VerifiedStepUpToken { user_uuid })
            } else {
                Err(StepUpTokenError::Malformed)
            }
        })
    }
}

fn tokens() -> Arc<E2eProofTokens> {
    Arc::new(E2eProofTokens::new(Some(b"fscp-v2-test-secret".to_vec())))
}

/// Auth-owned recovery session stub: valid for the configured session id,
/// otherwise the configured verdict.
struct StubRecoverySession {
    session_id: Uuid,
    verdict: Result<VerifiedAccountRecoverySession, AccountRecoverySessionError>,
}

impl AccountRecoverySessionVerifier for StubRecoverySession {
    fn verify_account_recovery_session<'a>(
        &'a self,
        _user_uuid: Uuid,
        session_id: Uuid,
    ) -> AuthBoxFuture<'a, Result<VerifiedAccountRecoverySession, AccountRecoverySessionError>>
    {
        let verdict = if session_id == self.session_id {
            self.verdict
        } else {
            Err(AccountRecoverySessionError::Invalid)
        };
        Box::pin(async move { verdict })
    }
}

fn recovery_for(user_uuid: Uuid, session_id: Uuid) -> RecoverySessionGate {
    RecoverySessionGate::new(Some(Arc::new(StubRecoverySession {
        session_id,
        verdict: Ok(VerifiedAccountRecoverySession { user_uuid }),
    })))
}

fn backup_service(store: Arc<FakeStore>) -> FscpV2BackupService {
    FscpV2BackupService::new(store, tokens())
}

fn epoch_service(store: Arc<FakeStore>, user_uuid: Uuid, valid_token: bool) -> FscpV2EpochService {
    FscpV2EpochService::new(
        store,
        Arc::new(StepUpGate::new(Some(Arc::new(StubStepUp {
            user_uuid,
            valid: valid_token,
        })))),
        // The v1 recovery flow hands the client a real session id; the default
        // stub accepts the one the fixtures use.
        Arc::new(recovery_for(user_uuid, Uuid::from_u128(0x5151))),
    )
}

fn epoch_service_with_recovery(
    store: Arc<FakeStore>,
    user_uuid: Uuid,
    recovery: RecoverySessionGate,
) -> FscpV2EpochService {
    FscpV2EpochService::new(
        store,
        Arc::new(StepUpGate::new(Some(Arc::new(StubStepUp {
            user_uuid,
            valid: false,
        })))),
        Arc::new(recovery),
    )
}

fn device_service(store: Arc<FakeStore>) -> FscpV2DeviceService {
    FscpV2DeviceService::new(store, tokens())
}

struct StubDeviceApprovalPolicy {
    required: Result<bool, String>,
}

impl DeviceApprovalPolicy for StubDeviceApprovalPolicy {
    fn requires_new_device_approval<'a>(
        &'a self,
        _user_uuid: Uuid,
    ) -> AuthBoxFuture<'a, Result<bool, String>> {
        let required = self.required.clone();
        Box::pin(async move { required })
    }

    fn requires_chat_protection<'a>(
        &'a self,
        _user_uuid: Uuid,
    ) -> AuthBoxFuture<'a, Result<bool, String>> {
        Box::pin(async { Ok(false) })
    }
}

fn device_service_with_policy(
    store: Arc<FakeStore>,
    policy: Option<Arc<dyn DeviceApprovalPolicy>>,
) -> FscpV2DeviceService {
    device_service(store).with_device_approval_policy(policy)
}

struct StubTrustedDevices(bool);

impl TrustedDeviceVerifier for StubTrustedDevices {
    fn is_trusted_device<'a>(
        &'a self,
        _user_uuid: Uuid,
        _device_uuid: Uuid,
    ) -> AuthBoxFuture<'a, Result<bool, String>> {
        let trusted = self.0;
        Box::pin(async move { Ok(trusted) })
    }
}

fn history_record_for(user_uuid: Uuid, history_revision: u64) -> HistoryBackupRecordV2Dto {
    HistoryBackupRecordV2Dto {
        version: 2,
        history_format_version: 2,
        history_revision,
        history_backup_key_id: Uuid::from_u128(0x0102_0304_0506_4708_890a_0b0c_0d0e_0f10),
        user_uuid,
        primary_key_epoch_id: SENDER_EPOCH,
        kdf: HistoryBackupKdfParamsV2Dto {
            name: "argon2id".into(),
            memory_ki_b: 65_536,
            iterations: 3,
            parallelism: 1,
            salt_base64_url: encode_base64url_v2(&[7_u8; 16]),
        },
        aead: HistoryBackupAeadParamsV2Dto {
            name: "xchacha20-poly1305".into(),
            nonce_base64_url: encode_base64url_v2(&[9_u8; 24]),
        },
        ciphertext_base64_url: encode_base64url_v2(&[1_u8; 32]),
        created_at: "2026-12-18T12:00:00.000Z".into(),
        updated_at: "2026-12-18T12:00:00.000Z".into(),
    }
}

fn d2d_service(store: Arc<FakeStore>) -> FscpV2D2dService {
    FscpV2D2dService::new(store, tokens())
}

fn unlock_service(store: Arc<FakeStore>) -> FscpV2UnlockService {
    FscpV2UnlockService::new(store, tokens())
}

fn seed_primary(state: &mut FakeState, identity: &TestSigner) {
    seed_epoch(
        state,
        SENDER,
        FscpV2EpochRecord {
            key_epoch_id: SENDER_EPOCH,
            status: EpochStatusV2::Active,
            is_primary: true,
            ed25519_public_key_base64_url: identity.ed_public_b64(),
            ml_dsa65_public_key_base64_url: identity.ml_public_b64(),
            last_backup_revision: 0,
            last_recovery_revision: 0,
            updated_at: now(),
        },
    );
}

fn expect_code<T: std::fmt::Debug>(
    result: Result<T, FscpV2LifecycleReject>,
    code: FscpV2ErrorCode,
) {
    match result {
        Err(reject) => assert_eq!(reject.code(), Some(code), "{reject:?}"),
        Ok(value) => panic!("ожидался {code}, получено {value:?}"),
    }
}

fn expect_status<T: std::fmt::Debug>(result: Result<T, FscpV2LifecycleReject>, status: u16) {
    match result {
        Err(reject) => assert_eq!(reject.status(), status, "{reject:?}"),
        Ok(value) => panic!("ожидался статус {status}, получено {value:?}"),
    }
}

// ── Backup / recovery ───────────────────────────────────────────────────────

#[test]
fn key_backup_cas_and_manifest_roundtrip() {
    let identity = TestSigner::from_seed(1);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(
        SENDER,
        FscpV2AccountState {
            state: "Active".into(),
            freeze: false,
        },
    );
    let service = backup_service(store(state));

    let entries = vec![identity_entry(SENDER_EPOCH, &identity)];
    let hash = manifest_hash(SENDER_EPOCH, &entries);
    let request = PutKeyBackupV2RequestDto {
        key_backup: key_backup(SENDER_EPOCH, 1, 1, &hash),
        epoch_set_manifest: manifest(SENDER_EPOCH, 1, &entries),
    };
    block_on(service.put_key_backup(SENDER, request, now())).expect("first backup");

    let stored = block_on(service.get_key_backup(SENDER)).expect("get");
    assert_eq!(stored.key_backup.backup_revision, 1);
    assert_eq!(stored.watermark.last_backup_revision, 1);

    let request = PutKeyBackupV2RequestDto {
        key_backup: key_backup(SENDER_EPOCH, 3, 1, &hash),
        epoch_set_manifest: manifest(SENDER_EPOCH, 1, &entries),
    };
    expect_code(
        block_on(service.put_key_backup(SENDER, request, now())),
        FscpV2ErrorCode::KeyBackupRevisionConflict,
    );

    // Cosmetic bump запрещён: epochSetRevision вырос, hash тот же (§10.3).
    let request = PutKeyBackupV2RequestDto {
        key_backup: key_backup(SENDER_EPOCH, 2, 2, &hash),
        epoch_set_manifest: manifest(SENDER_EPOCH, 2, &entries),
    };
    expect_code(
        block_on(service.put_key_backup(SENDER, request, now())),
        FscpV2ErrorCode::KeyBackupManifestMismatch,
    );
}

#[test]
fn key_backup_manifest_hash_mismatch_and_below_watermark() {
    let identity = TestSigner::from_seed(2);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.epochs[0].last_backup_revision = 4;
    let service = backup_service(store(state));

    let entries = vec![identity_entry(SENDER_EPOCH, &identity)];

    let request = PutKeyBackupV2RequestDto {
        key_backup: key_backup(SENDER_EPOCH, 5, 1, &hash32(0xEE)),
        epoch_set_manifest: manifest(SENDER_EPOCH, 1, &entries),
    };
    expect_code(
        block_on(service.put_key_backup(SENDER, request, now())),
        FscpV2ErrorCode::KeyBackupManifestMismatch,
    );

    let hash = manifest_hash(SENDER_EPOCH, &entries);
    let request = PutKeyBackupV2RequestDto {
        key_backup: key_backup(SENDER_EPOCH, 3, 1, &hash),
        epoch_set_manifest: manifest(SENDER_EPOCH, 1, &entries),
    };
    expect_code(
        block_on(service.put_key_backup(SENDER, request, now())),
        FscpV2ErrorCode::KeyBackupRevisionBelowWatermark,
    );

    // Manifest без primary epoch не может покрывать plaintext (§10.3).
    let locked_only = vec![identity_entry(RECEIVER_EPOCH, &identity)];
    let hash = manifest_hash(SENDER_EPOCH, &locked_only);
    let request = PutKeyBackupV2RequestDto {
        key_backup: key_backup(SENDER_EPOCH, 5, 1, &hash),
        epoch_set_manifest: manifest(SENDER_EPOCH, 1, &locked_only),
    };
    expect_code(
        block_on(service.put_key_backup(SENDER, request, now())),
        FscpV2ErrorCode::KeyBackupManifestMismatch,
    );
}

#[test]
fn key_backup_rejects_version_kdf_and_foreign_user() {
    let identity = TestSigner::from_seed(3);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    let service = backup_service(store(state));
    let entries = vec![identity_entry(SENDER_EPOCH, &identity)];
    let hash = manifest_hash(SENDER_EPOCH, &entries);

    let mut v1 = key_backup(SENDER_EPOCH, 1, 1, &hash);
    v1.version = 1;
    expect_code(
        block_on(service.put_key_backup(
            SENDER,
            PutKeyBackupV2RequestDto {
                key_backup: v1,
                epoch_set_manifest: manifest(SENDER_EPOCH, 1, &entries),
            },
            now(),
        )),
        FscpV2ErrorCode::KeyBackupUnsupportedVersion,
    );

    let mut weak_kdf = key_backup(SENDER_EPOCH, 1, 1, &hash);
    weak_kdf.kdf = kdf(2);
    expect_code(
        block_on(service.put_key_backup(
            SENDER,
            PutKeyBackupV2RequestDto {
                key_backup: weak_kdf,
                epoch_set_manifest: manifest(SENDER_EPOCH, 1, &entries),
            },
            now(),
        )),
        FscpV2ErrorCode::KeyBackupKdfNotAllowed,
    );

    let mut foreign = key_backup(SENDER_EPOCH, 1, 1, &hash);
    foreign.user_uuid = RECEIVER;
    expect_status(
        block_on(service.put_key_backup(
            SENDER,
            PutKeyBackupV2RequestDto {
                key_backup: foreign,
                epoch_set_manifest: manifest(SENDER_EPOCH, 1, &entries),
            },
            now(),
        )),
        403,
    );
}

#[test]
fn key_backup_identity_conflict_and_epoch_mismatch() {
    let identity = TestSigner::from_seed(4);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    let service = backup_service(store(state));

    let other = TestSigner::from_seed(40);
    let conflicting = vec![identity_entry(SENDER_EPOCH, &other)];
    let hash = manifest_hash(SENDER_EPOCH, &conflicting);
    expect_code(
        block_on(service.put_key_backup(
            SENDER,
            PutKeyBackupV2RequestDto {
                key_backup: key_backup(SENDER_EPOCH, 1, 1, &hash),
                epoch_set_manifest: manifest(SENDER_EPOCH, 1, &conflicting),
            },
            now(),
        )),
        FscpV2ErrorCode::KeyBackupIdentityConflict,
    );

    let entries = vec![
        identity_entry(SENDER_EPOCH, &identity),
        identity_entry(RECEIVER_EPOCH, &identity),
    ];
    let hash = manifest_hash(RECEIVER_EPOCH, &entries);
    let mut wrong_primary = key_backup(SENDER_EPOCH, 1, 1, &hash);
    wrong_primary.primary_key_epoch_id = RECEIVER_EPOCH;
    expect_code(
        block_on(service.put_key_backup(
            SENDER,
            PutKeyBackupV2RequestDto {
                key_backup: wrong_primary,
                epoch_set_manifest: manifest(RECEIVER_EPOCH, 1, &entries),
            },
            now(),
        )),
        FscpV2ErrorCode::KeyBackupEpochMismatch,
    );
}

#[test]
fn key_backup_merge_conflict_for_duplicate_epoch_with_different_identity() {
    let identity = TestSigner::from_seed(5);
    let other = TestSigner::from_seed(50);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    let service = backup_service(store(state));

    let entries = vec![
        identity_entry(SENDER_EPOCH, &identity),
        identity_entry(SENDER_EPOCH, &other),
    ];
    let request = PutKeyBackupV2RequestDto {
        key_backup: key_backup(SENDER_EPOCH, 1, 1, &hash32(0x01)),
        epoch_set_manifest: manifest(SENDER_EPOCH, 1, &entries),
    };
    expect_code(
        block_on(service.put_key_backup(SENDER, request, now())),
        FscpV2ErrorCode::KeyBackupMergeConflict,
    );
}

fn recovery_backup_body(
    recovery_key: Uuid,
    revision: u64,
    kdf_iterations: i32,
) -> RecoveryBackupV2Dto {
    RecoveryBackupV2Dto {
        version: 2,
        recovery_format_version: 2,
        recovery_revision: revision,
        recovery_key_id: recovery_key,
        user_uuid: SENDER,
        primary_key_epoch_id: SENDER_EPOCH,
        epoch_set_revision: 1,
        epoch_set_hash_base64_url: hash32(0x12),
        wordlist: WordlistInfoDto {
            id: "flora-recovery-en-v2".into(),
            words_count: 24,
        },
        kdf: kdf(kdf_iterations),
        aead: aead(),
        ciphertext_base64_url: encode_base64url_v2(b"opaque-recovery"),
        created_at: "2026-11-28T00:00:00.000Z".into(),
        updated_at: "2026-11-28T00:00:00.000Z".into(),
        used_at: None,
    }
}

#[test]
fn recovery_backup_rotation_and_not_found() {
    let identity = TestSigner::from_seed(6);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(
        SENDER,
        FscpV2AccountState {
            state: "Active".into(),
            freeze: false,
        },
    );
    let service = backup_service(store(state));

    let recovery_key = Uuid::from_u128(0xdead_beef_0001);
    let body = recovery_backup_body(recovery_key, 1, 4);
    block_on(service.put_recovery_backup(SENDER, body.clone(), now())).expect("put");

    let fetched = block_on(service.get_recovery_backup(SENDER, recovery_key)).expect("get");
    assert_eq!(fetched.watermark.last_recovery_revision, 1);
    assert_eq!(fetched.recovery_backup.recovery_key_id, recovery_key);

    expect_code(
        block_on(service.get_recovery_backup(SENDER, Uuid::from_u128(0x1))),
        FscpV2ErrorCode::RecoveryBackupNotFound,
    );

    let mut replay = body;
    replay.recovery_revision = 3;
    expect_code(
        block_on(service.put_recovery_backup(SENDER, replay, now())),
        FscpV2ErrorCode::RecoveryBackupRevisionConflict,
    );

    let mut v1 = fetched.recovery_backup.clone();
    v1.version = 1;
    expect_code(
        block_on(service.put_recovery_backup(SENDER, v1, now())),
        FscpV2ErrorCode::RecoveryBackupUnsupportedVersion,
    );
}

#[test]
fn recovery_backup_kdf_minimum_is_four_iterations() {
    let identity = TestSigner::from_seed(7);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    let service = backup_service(store(state));
    let body = recovery_backup_body(Uuid::from_u128(0x7777), 1, 3);
    expect_code(
        block_on(service.put_recovery_backup(SENDER, body, now())),
        FscpV2ErrorCode::RecoveryBackupKdfNotAllowed,
    );
}

// ── Recovery negatives: watermark, primary epoch, rotation (FCS2-6-A) ───────

/// Current recovery watermark on the sender's primary epoch row.
fn recovery_watermark(state: &FakeState) -> u64 {
    state
        .epochs
        .iter()
        .find(|epoch| {
            state.epoch_owners.get(&epoch.key_epoch_id) == Some(&SENDER) && epoch.is_primary
        })
        .expect("sender primary epoch")
        .last_recovery_revision
}

#[test]
fn recovery_revision_below_watermark_is_rejected_without_a_write() {
    let identity = TestSigner::from_seed(8);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, active_state());
    let store = store(state);
    let service = backup_service(store.clone());

    let recovery_key = Uuid::from_u128(0xdead_beef_0002);
    block_on(service.put_recovery_backup(SENDER, recovery_backup_body(recovery_key, 1, 4), now()))
        .expect("revision 1");
    block_on(service.put_recovery_backup(SENDER, recovery_backup_body(recovery_key, 2, 4), now()))
        .expect("revision 2");

    let stored_before = block_on(store.recovery_backup(SENDER))
        .expect("store")
        .expect("current record");
    assert_eq!(stored_before.recovery_revision, 2);
    assert_eq!(store.with(|state| recovery_watermark(state)), 2);

    // Revision 1 is below the watermark 2: rejected before the CAS baseline.
    expect_code(
        block_on(service.put_recovery_backup(
            SENDER,
            recovery_backup_body(recovery_key, 1, 4),
            now(),
        )),
        FscpV2ErrorCode::RecoveryBackupRevisionBelowWatermark,
    );

    let stored_after = block_on(store.recovery_backup(SENDER))
        .expect("store")
        .expect("current record");
    assert_eq!(
        stored_after.recovery_revision, 2,
        "rejected write keeps the stored revision"
    );
    assert_eq!(stored_after.recovery_key_id, recovery_key);
    assert_eq!(
        stored_after.record_canonical_json, stored_before.record_canonical_json,
        "rejected write keeps the stored body byte-identical"
    );
    store.with(|state| {
        assert_eq!(
            state.recovery_backups.len(),
            1,
            "rejected write adds no record"
        );
        assert_eq!(
            recovery_watermark(state),
            2,
            "rejected write keeps the watermark"
        );
    });
}

#[test]
fn recovery_primary_epoch_mismatch_is_rejected_without_a_write() {
    let identity = TestSigner::from_seed(9);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, active_state());
    let store = store(state);
    let service = backup_service(store.clone());

    let mut body = recovery_backup_body(Uuid::from_u128(0xdead_beef_0003), 1, 4);
    body.primary_key_epoch_id = RECEIVER_EPOCH;
    expect_code(
        block_on(service.put_recovery_backup(SENDER, body, now())),
        FscpV2ErrorCode::RecoveryBackupEpochMismatch,
    );

    assert!(
        block_on(store.recovery_backup(SENDER))
            .expect("store")
            .is_none(),
        "epoch mismatch writes no record"
    );
    store.with(|state| {
        assert!(
            state.recovery_backups.is_empty(),
            "epoch mismatch leaves the store empty"
        );
        assert_eq!(
            recovery_watermark(state),
            0,
            "epoch mismatch keeps the watermark"
        );
    });
}

#[test]
fn recovery_rotation_to_a_new_key_id_keeps_one_v2_record() {
    let identity = TestSigner::from_seed(10);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, active_state());
    let store = store(state);
    let service = backup_service(store.clone());

    let first_key = Uuid::from_u128(0xdead_beef_0004);
    let rotated_key = Uuid::from_u128(0xdead_beef_0005);
    block_on(service.put_recovery_backup(SENDER, recovery_backup_body(first_key, 1, 4), now()))
        .expect("first key");

    let rotated = recovery_backup_body(rotated_key, 2, 4);
    block_on(service.put_recovery_backup(SENDER, rotated.clone(), now())).expect("rotation");

    // The fake store exposes only the single current v2 record per user and has
    // no legacy v1 row to seed, so v1 hiding is not asserted here.
    expect_code(
        block_on(service.get_recovery_backup(SENDER, first_key)),
        FscpV2ErrorCode::RecoveryBackupNotFound,
    );
    let fetched =
        block_on(service.get_recovery_backup(SENDER, rotated_key)).expect("rotated record");
    assert_eq!(fetched.recovery_backup.recovery_revision, 2);
    assert_eq!(fetched.recovery_backup.recovery_key_id, rotated_key);
    assert_eq!(fetched.watermark.last_recovery_revision, 2);

    let stored = block_on(store.recovery_backup(SENDER))
        .expect("store")
        .expect("current record");
    assert_eq!(stored.recovery_key_id, rotated_key);
    assert_eq!(stored.recovery_revision, 2);
    let expected = canonical_json_v2_bytes(&serde_json::to_value(&rotated).expect("rotated json"))
        .expect("canonical json");
    assert_eq!(
        stored.record_canonical_json,
        String::from_utf8(expected).expect("utf8"),
        "the single stored record is the rotated body"
    );
    store.with(|state| {
        assert_eq!(
            state.recovery_backups.len(),
            1,
            "rotation keeps exactly one v2 record"
        );
    });
}

// ── Recovery pre-checks: recording store double (FCS2-6-A) ─────────────────

/// Store double whose only lifecycle write is `put_recovery_backup`: every
/// call is recorded and always answered with `Written`. An empty
/// `write_attempts` therefore proves that a rejection came from the service
/// pre-check, not from a store-side CAS decision.
struct RecoveryPreCheckStore {
    primary_epoch_id: Uuid,
    last_recovery_revision: u64,
    writes: Mutex<Vec<FscpV2RecoveryBackupWrite>>,
}

impl RecoveryPreCheckStore {
    fn new(primary_epoch_id: Uuid, last_recovery_revision: u64) -> Arc<Self> {
        Arc::new(Self {
            primary_epoch_id,
            last_recovery_revision,
            writes: Mutex::new(Vec::new()),
        })
    }

    fn write_attempts(&self) -> Vec<FscpV2RecoveryBackupWrite> {
        self.writes
            .lock()
            .expect("recovery pre-check store lock")
            .clone()
    }
}

impl FscpV2Store for RecoveryPreCheckStore {
    fn stored_send<'a>(
        &'a self,
        _sender_user_uuid: Uuid,
        _wire_message_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredSend>, String>> {
        Box::pin(async { unreachable!("stored_send is outside the recovery pre-check slice") })
    }

    fn device_records<'a>(
        &'a self,
        _user_uuid: Uuid,
        _device_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2DeviceRecord>, String>> {
        Box::pin(async { unreachable!("device_records is outside the recovery pre-check slice") })
    }

    fn current_primary_epoch<'a>(
        &'a self,
        _user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<Uuid>, String>> {
        Box::pin(async {
            unreachable!("current_primary_epoch is outside the recovery pre-check slice")
        })
    }

    fn active_devices<'a>(
        &'a self,
        _user_uuid: Uuid,
        _key_epoch_id: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2ActiveDevice>, String>> {
        Box::pin(async { unreachable!("active_devices is outside the recovery pre-check slice") })
    }

    fn active_devices_outside_epoch<'a>(
        &'a self,
        _user_uuid: Uuid,
        _key_epoch_id: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2ActiveDevice>, String>> {
        Box::pin(async {
            unreachable!("active_devices_outside_epoch is outside the recovery pre-check slice")
        })
    }

    fn epoch_identity<'a>(
        &'a self,
        _user_uuid: Uuid,
        _key_epoch_id: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2EpochIdentity>, String>> {
        Box::pin(async { unreachable!("epoch_identity is outside the recovery pre-check slice") })
    }

    fn retained_bundle<'a>(
        &'a self,
        _key: FscpV2LeaseKey,
        _bundle_revision: u64,
    ) -> BoxFuture<'a, Result<Option<FscpV2RetainedBundle>, String>> {
        Box::pin(async { unreachable!("retained_bundle is outside the recovery pre-check slice") })
    }

    fn lease<'a>(
        &'a self,
        _key: FscpV2LeaseKey,
        _pre_key_id: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2LeaseRow>, String>> {
        Box::pin(async { unreachable!("lease is outside the recovery pre-check slice") })
    }

    fn reserve_lease<'a>(
        &'a self,
        _request: FscpV2ReserveLease,
    ) -> BoxFuture<'a, Result<FscpV2ReserveOutcome, String>> {
        Box::pin(async { unreachable!("reserve_lease is outside the recovery pre-check slice") })
    }

    fn persist_accepted_send<'a>(
        &'a self,
        _accepted: FscpV2AcceptedSend,
    ) -> BoxFuture<'a, Result<FscpV2PersistOutcome, String>> {
        Box::pin(async {
            unreachable!("persist_accepted_send is outside the recovery pre-check slice")
        })
    }

    fn discard_expired_reserved<'a>(
        &'a self,
        _now: time::OffsetDateTime,
    ) -> BoxFuture<'a, Result<u64, String>> {
        Box::pin(async {
            unreachable!("discard_expired_reserved is outside the recovery pre-check slice")
        })
    }

    fn account_state<'a>(
        &'a self,
        _user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2AccountState>, String>> {
        // Same Active shape the existing fake store tests insert: the FSM gate
        // must pass so only the recovery pre-checks remain under test.
        Box::pin(async { Ok(Some(active_state())) })
    }

    fn epoch_records<'a>(
        &'a self,
        _user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2EpochRecord>, String>> {
        let primary = FscpV2EpochRecord {
            key_epoch_id: self.primary_epoch_id,
            status: EpochStatusV2::Active,
            is_primary: true,
            ed25519_public_key_base64_url: String::new(),
            ml_dsa65_public_key_base64_url: String::new(),
            last_backup_revision: 0,
            last_recovery_revision: self.last_recovery_revision,
            updated_at: now(),
        };
        Box::pin(async move { Ok(vec![primary]) })
    }

    fn key_backup<'a>(
        &'a self,
        _user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredKeyBackup>, String>> {
        Box::pin(async { unreachable!("key_backup is outside the recovery pre-check slice") })
    }

    fn recovery_backup<'a>(
        &'a self,
        _user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredRecoveryBackup>, String>> {
        Box::pin(async { Ok(None) })
    }

    fn history_backup<'a>(
        &'a self,
        _user_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredHistoryBackup>, String>> {
        Box::pin(async { unreachable!("history_backup is outside the recovery pre-check slice") })
    }

    fn put_history_backup<'a>(
        &'a self,
        _write: FscpV2HistoryBackupWrite,
    ) -> BoxFuture<'a, Result<FscpV2HistoryWriteOutcome, String>> {
        Box::pin(async {
            unreachable!("put_history_backup is outside the recovery pre-check slice")
        })
    }

    fn put_key_backup<'a>(
        &'a self,
        _write: FscpV2KeyBackupWrite,
    ) -> BoxFuture<'a, Result<FscpV2WriteOutcome, String>> {
        Box::pin(async { unreachable!("put_key_backup is outside the recovery pre-check slice") })
    }

    fn put_recovery_backup<'a>(
        &'a self,
        write: FscpV2RecoveryBackupWrite,
    ) -> BoxFuture<'a, Result<FscpV2WriteOutcome, String>> {
        Box::pin(async move {
            self.writes
                .lock()
                .expect("recovery pre-check store lock")
                .push(write);
            Ok(FscpV2WriteOutcome::Written)
        })
    }

    fn create_epoch<'a>(
        &'a self,
        _write: FscpV2EpochWrite,
    ) -> BoxFuture<'a, Result<FscpV2EpochWriteOutcome, String>> {
        Box::pin(async { unreachable!("create_epoch is outside the recovery pre-check slice") })
    }

    fn unlock_complete<'a>(
        &'a self,
        _write: FscpV2UnlockWrite,
    ) -> BoxFuture<'a, Result<FscpV2UnlockWriteOutcome, String>> {
        Box::pin(async { unreachable!("unlock_complete is outside the recovery pre-check slice") })
    }

    fn idempotency<'a>(
        &'a self,
        _user_uuid: Uuid,
        _idempotency_key: Uuid,
        _operation: &'a str,
        _body_hash: &'a str,
        _now: OffsetDateTime,
    ) -> BoxFuture<'a, Result<FscpV2Idempotency, String>> {
        Box::pin(async { unreachable!("idempotency is outside the recovery pre-check slice") })
    }

    fn pending_devices<'a>(
        &'a self,
        _user_uuid: Uuid,
        _key_epoch_id: Uuid,
    ) -> BoxFuture<'a, Result<Vec<FscpV2PendingDevice>, String>> {
        Box::pin(async { unreachable!("pending_devices is outside the recovery pre-check slice") })
    }

    fn put_device_bundle<'a>(
        &'a self,
        _write: FscpV2DeviceBundleWrite,
    ) -> BoxFuture<'a, Result<FscpV2DeviceBundleOutcome, String>> {
        Box::pin(async {
            unreachable!("put_device_bundle is outside the recovery pre-check slice")
        })
    }

    fn approve_device<'a>(
        &'a self,
        _write: FscpV2ApproveWrite,
    ) -> BoxFuture<'a, Result<FscpV2ApproveOutcome, String>> {
        Box::pin(async { unreachable!("approve_device is outside the recovery pre-check slice") })
    }

    fn device_approval<'a>(
        &'a self,
        _user_uuid: Uuid,
        _device_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredApproval>, String>> {
        Box::pin(async { unreachable!("device_approval is outside the recovery pre-check slice") })
    }

    fn store_recovery_envelope_v2<'a>(
        &'a self,
        _write: FscpV2D2dEnvelopeWrite,
    ) -> BoxFuture<'a, Result<time::OffsetDateTime, FscpV2D2dStoreError>> {
        Box::pin(async {
            unreachable!("store_recovery_envelope_v2 is outside the recovery pre-check slice")
        })
    }

    fn recovery_envelope_v2<'a>(
        &'a self,
        _user_uuid: Uuid,
        _key_epoch_id: Uuid,
        _target_device_uuid: Uuid,
    ) -> BoxFuture<'a, Result<Option<FscpV2StoredD2dEnvelope>, String>> {
        Box::pin(async {
            unreachable!("recovery_envelope_v2 is outside the recovery pre-check slice")
        })
    }

    fn consume_device_request_nonce<'a>(
        &'a self,
        _user_uuid: Uuid,
        _device_uuid: Uuid,
        _nonce_base64_url: &'a str,
        _expires_at: time::OffsetDateTime,
        _now: time::OffsetDateTime,
    ) -> BoxFuture<'a, Result<bool, String>> {
        Box::pin(async {
            unreachable!("consume_device_request_nonce is outside the recovery pre-check slice")
        })
    }
}

#[test]
fn recovery_pre_check_revision_below_watermark_rejects_before_any_store_write() {
    let store = RecoveryPreCheckStore::new(SENDER_EPOCH, 5);
    let service = FscpV2BackupService::new(store.clone(), tokens());

    let body = recovery_backup_body(Uuid::from_u128(0xdead_beef_0011), 4, 4);
    expect_code(
        block_on(service.put_recovery_backup(SENDER, body, now())),
        FscpV2ErrorCode::RecoveryBackupRevisionBelowWatermark,
    );
    assert!(
        store.write_attempts().is_empty(),
        "the watermark rejection must happen in the service before put_recovery_backup"
    );
}

#[test]
fn recovery_pre_check_primary_epoch_mismatch_rejects_before_any_store_write() {
    let store = RecoveryPreCheckStore::new(SENDER_EPOCH, 0);
    let service = FscpV2BackupService::new(store.clone(), tokens());

    let mut body = recovery_backup_body(Uuid::from_u128(0xdead_beef_0012), 1, 4);
    body.primary_key_epoch_id = RECEIVER_EPOCH;
    expect_code(
        block_on(service.put_recovery_backup(SENDER, body, now())),
        FscpV2ErrorCode::RecoveryBackupEpochMismatch,
    );
    assert!(
        store.write_attempts().is_empty(),
        "the epoch rejection must happen in the service before put_recovery_backup"
    );
}

#[test]
fn recovery_pre_check_first_revision_reaches_the_store_with_the_body_fields() {
    let store = RecoveryPreCheckStore::new(SENDER_EPOCH, 0);
    let service = FscpV2BackupService::new(store.clone(), tokens());

    let body = recovery_backup_body(Uuid::from_u128(0xdead_beef_0013), 1, 4);
    block_on(service.put_recovery_backup(SENDER, body.clone(), now())).expect("accepted write");

    let writes = store.write_attempts();
    assert_eq!(
        writes.len(),
        1,
        "the accepted revision is written exactly once"
    );
    let write = &writes[0];
    assert_eq!(write.user_uuid, SENDER);
    assert_eq!(write.primary_key_epoch_id, body.primary_key_epoch_id);
    assert_eq!(write.recovery_key_id, body.recovery_key_id);
    assert_eq!(write.recovery_revision, body.recovery_revision);
    assert_eq!(write.epoch_set_revision, body.epoch_set_revision);
    assert_eq!(
        write.epoch_set_hash_base64_url,
        body.epoch_set_hash_base64_url
    );
    assert_eq!(write.now, now());

    let expected = canonical_json_v2_bytes(&serde_json::to_value(&body).expect("body json"))
        .expect("canonical body");
    assert_eq!(
        write.record_canonical_json.as_bytes(),
        expected.as_slice(),
        "the recorded canonical record is the request body"
    );
}

// ── POST epochs ─────────────────────────────────────────────────────────────

const GENESIS_DEVICE: Uuid = uuid::uuid!("99990000-0000-4000-8000-000000000001");

fn epoch_request(
    identity: &TestSigner,
    device_signer: &TestSigner,
    epoch: Uuid,
    idempotency_key: Uuid,
) -> CreateEpochV2RequestDto {
    let bundle = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: GENESIS_DEVICE,
        key_epoch_id: epoch,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x5555),
        device_signer,
        identity: Some(identity),
        pre_key_ids: Vec::new(),
    });
    let hash = manifest_hash(epoch, &[identity_entry(epoch, identity)]);
    CreateEpochV2RequestDto {
        idempotency_key,
        ux_confirmation_id: Uuid::from_u128(0x1234),
        account_recovery_session_id: None,
        step_up_token: None,
        new_key_epoch_id: epoch,
        new_epoch_account_identity_public_key_base64_url: identity.ed_public_b64(),
        new_epoch_account_identity_ml_dsa65_public_key_base64_url: identity.ml_public_b64(),
        new_device_key_id: device_key_id_v2(&SENDER, &GENESIS_DEVICE, &epoch),
        new_device_key_bundle: bundle,
        key_backup: key_backup(epoch, 1, 1, &hash),
    }
}

#[test]
fn new_account_init_needs_no_step_up() {
    let identity = TestSigner::from_seed(8);
    let device = TestSigner::from_seed(80);
    let store = store(FakeState::default());
    let service = epoch_service(store.clone(), SENDER, false);
    let epoch = Uuid::from_u128(0xaaaa_0000_0000_0002);
    let request = epoch_request(&identity, &device, epoch, Uuid::from_u128(0x8001));
    block_on(service.create_epoch(SENDER, request, now())).expect("init");

    let epochs = block_on(store.epoch_records(SENDER)).expect("epochs");
    assert_eq!(epochs.len(), 1);
    assert!(epochs[0].is_primary);
    assert_eq!(epochs[0].key_epoch_id, epoch);
}

#[test]
fn bootstrap_from_active_requires_step_up() {
    let identity = TestSigner::from_seed(9);
    let device = TestSigner::from_seed(90);
    let mut state = FakeState::default();
    state.accounts.insert(
        SENDER,
        FscpV2AccountState {
            state: "Active".into(),
            freeze: false,
        },
    );
    let store = store(state);
    let epoch = Uuid::from_u128(0xaaaa_0000_0000_0003);
    let request = epoch_request(&identity, &device, epoch, Uuid::from_u128(0x8002));

    let no_gate = epoch_service(store.clone(), SENDER, false);
    expect_code(
        block_on(no_gate.create_epoch(SENDER, request.clone(), now())),
        FscpV2ErrorCode::EpochsStepUpRequired,
    );

    let gate = epoch_service(store.clone(), SENDER, true);
    let mut with_token = request.clone();
    with_token.step_up_token = Some("step-up-token".into());
    block_on(gate.create_epoch(SENDER, with_token, now())).expect("bootstrap");
    assert_eq!(
        block_on(store.epoch_records(SENDER)).expect("epochs").len(),
        1
    );

    let mut replay = request;
    replay.step_up_token = Some("step-up-token".into());
    replay.idempotency_key = Uuid::from_u128(0x8003);
    expect_code(
        block_on(gate.create_epoch(SENDER, replay, now())),
        FscpV2ErrorCode::EpochsNotAllowedInCurrentAccountState,
    );
}

#[test]
fn epoch_exact_replay_is_idempotent_and_different_body_conflicts() {
    let identity = TestSigner::from_seed(10);
    let device = TestSigner::from_seed(100);
    let store = store(FakeState::default());
    let service = epoch_service(store.clone(), SENDER, false);
    let epoch = Uuid::from_u128(0xaaaa_0000_0000_0004);
    let request = epoch_request(&identity, &device, epoch, Uuid::from_u128(0x8004));
    block_on(service.create_epoch(SENDER, request.clone(), now())).expect("init");
    block_on(service.create_epoch(SENDER, request, now())).expect("replay");

    let other_identity = TestSigner::from_seed(11);
    let _ = other_identity;
    let different = epoch_request(
        &identity,
        &device,
        Uuid::from_u128(0xaaaa_0000_0000_0005),
        Uuid::from_u128(0x8004),
    );
    expect_code(
        block_on(service.create_epoch(SENDER, different, now())),
        FscpV2ErrorCode::EpochsNotAllowedInCurrentAccountState,
    );
}

#[test]
fn normal_rotation_locks_the_previous_epoch_and_revokes_its_devices() {
    let old_identity = TestSigner::from_seed(12);
    let new_identity = TestSigner::from_seed(13);
    let device = TestSigner::from_seed(130);
    let mut state = FakeState::default();
    seed_primary(&mut state, &old_identity);
    state.records.push(record(
        SENDER,
        SENDER_EPOCH,
        SENDER_DEVICE,
        SENDER_DEVICE_KEY_ID,
        DeviceKeyStatusV2::Active,
        1,
        json!({
            "signingEd25519PublicKeyBase64Url": old_identity.ed_public_b64(),
            "signingMlDsa65PublicKeyBase64Url": old_identity.ml_public_b64(),
        }),
    ));
    state.accounts.insert(
        SENDER,
        FscpV2AccountState {
            state: "Locked".into(),
            freeze: false,
        },
    );
    let store = store(state);
    let service = epoch_service(store.clone(), SENDER, false);
    let epoch = Uuid::from_u128(0xaaaa_0000_0000_0006);
    let mut request = epoch_request(&new_identity, &device, epoch, Uuid::from_u128(0x8005));
    request.account_recovery_session_id = Some(Uuid::from_u128(0x5151));
    block_on(service.create_epoch(SENDER, request, now())).expect("rotation");

    let epochs = block_on(store.epoch_records(SENDER)).expect("epochs");
    let previous = epochs
        .iter()
        .find(|epoch| epoch.key_epoch_id == SENDER_EPOCH)
        .expect("previous epoch");
    assert_eq!(previous.status, EpochStatusV2::Locked);
    assert!(!previous.is_primary);
    let new = epochs
        .iter()
        .find(|row| row.key_epoch_id == epoch)
        .expect("new epoch");
    assert!(new.is_primary);

    let devices = block_on(store.device_records(SENDER, SENDER_DEVICE)).expect("devices");
    assert_eq!(devices[0].status, DeviceKeyStatusV2::Revoked);
}

#[test]
fn rotation_without_recovery_session_is_rejected() {
    let identity = TestSigner::from_seed(14);
    let device = TestSigner::from_seed(140);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(
        SENDER,
        FscpV2AccountState {
            state: "Locked".into(),
            freeze: false,
        },
    );
    let store = store(state);
    let service = epoch_service(store, SENDER, false);
    let epoch = Uuid::from_u128(0xaaaa_0000_0000_0007);
    let request = epoch_request(&identity, &device, epoch, Uuid::from_u128(0x8006));
    expect_status(block_on(service.create_epoch(SENDER, request, now())), 400);
}

#[test]
fn epoch_bundle_must_bind_to_the_requested_identity_and_revision() {
    let identity = TestSigner::from_seed(15);
    let device = TestSigner::from_seed(150);
    let other = TestSigner::from_seed(151);
    let store = store(FakeState::default());
    let service = epoch_service(store, SENDER, false);
    let epoch = Uuid::from_u128(0xaaaa_0000_0000_0008);

    let mut request = epoch_request(&identity, &device, epoch, Uuid::from_u128(0x8007));
    request.new_epoch_account_identity_public_key_base64_url = other.ed_public_b64();
    expect_status(block_on(service.create_epoch(SENDER, request, now())), 400);

    let mut request = epoch_request(&identity, &device, epoch, Uuid::from_u128(0x8008));
    request.key_backup.backup_revision = 2;
    expect_code(
        block_on(service.create_epoch(SENDER, request, now())),
        FscpV2ErrorCode::KeyBackupRevisionConflict,
    );

    let mut request = epoch_request(&identity, &device, epoch, Uuid::from_u128(0x8009));
    request.key_backup.primary_key_epoch_id = SENDER_EPOCH;
    expect_code(
        block_on(service.create_epoch(SENDER, request, now())),
        FscpV2ErrorCode::KeyBackupEpochMismatch,
    );
}

// ── Normal v2 epoch rotation (§3.7, D41) — golden `FCS2-3a-3` ────────────────

/// Independent-harness vector: new epoch identity, active genesis bundle, v2
/// backup at revision 1 and the exact `POST .../epochs` body.
const ROTATION_GOLDEN: &str = include_str!(
    "../../../../../../../../tools/fscp_harness/goldens/normal_epoch_rotation_v2.json"
);

fn rotation_golden() -> Value {
    serde_json::from_str(ROTATION_GOLDEN).expect("rotation golden")
}

fn golden_uuid(golden: &Value, pointer: &str) -> Uuid {
    golden
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("golden {pointer}"))
        .parse()
        .expect("golden uuid")
}

fn golden_rotation_request(golden: &Value) -> CreateEpochV2RequestDto {
    serde_json::from_value(golden["request"]["object"].clone()).expect("rotation request dto")
}

/// Account `locked` after fresh recovery with an old v2 primary epoch, one
/// active old device and a pre-rotation backup watermark.
fn locked_with_previous_primary(golden: &Value) -> (FakeState, Uuid, Uuid, Uuid) {
    let user = golden_uuid(golden, "/inputs/userUuid");
    let previous = golden_uuid(golden, "/inputs/previousPrimaryKeyEpochId");
    let new_epoch = golden_uuid(golden, "/inputs/newKeyEpochId");
    let old_identity = TestSigner::from_seed(31);
    let mut state = FakeState::default();
    seed_epoch(
        &mut state,
        user,
        FscpV2EpochRecord {
            key_epoch_id: previous,
            status: EpochStatusV2::Active,
            is_primary: true,
            ed25519_public_key_base64_url: old_identity.ed_public_b64(),
            ml_dsa65_public_key_base64_url: old_identity.ml_public_b64(),
            last_backup_revision: 3,
            last_recovery_revision: 2,
            updated_at: now(),
        },
    );
    state.records.push(record(
        user,
        previous,
        SENDER_DEVICE,
        SENDER_DEVICE_KEY_ID,
        DeviceKeyStatusV2::Active,
        1,
        json!({ "deviceUuid": SENDER_DEVICE.to_string() }),
    ));
    state.accounts.insert(
        user,
        FscpV2AccountState {
            state: "Locked".into(),
            freeze: false,
        },
    );
    (state, user, previous, new_epoch)
}

#[test]
fn golden_normal_rotation_locks_the_old_epoch_and_starts_the_new_one_at_revision_one() {
    let golden = rotation_golden();
    let request = golden_rotation_request(&golden);
    let (state, user, previous, new_epoch) = locked_with_previous_primary(&golden);
    let store = store(state);
    let service = epoch_service_with_recovery(
        store.clone(),
        user,
        recovery_for(
            user,
            request.account_recovery_session_id.expect("golden session"),
        ),
    );

    block_on(service.create_epoch(user, request.clone(), now())).expect("normal rotation");

    // Old primary → locked/not primary; its devices → revoked in the same write.
    let epochs = block_on(store.epoch_records(user)).expect("epochs");
    let old = epochs
        .iter()
        .find(|epoch| epoch.key_epoch_id == previous)
        .expect("previous epoch");
    assert_eq!(old.status, EpochStatusV2::Locked);
    assert!(!old.is_primary);
    assert_eq!(
        old.last_backup_revision, 3,
        "old watermark is not rewritten"
    );
    let new = epochs
        .iter()
        .find(|epoch| epoch.key_epoch_id == new_epoch)
        .expect("new epoch");
    assert_eq!(new.status, EpochStatusV2::Active);
    assert!(new.is_primary);
    assert_eq!(
        new.last_backup_revision, 1,
        "new epoch watermark starts at 1"
    );
    assert_eq!(new.last_recovery_revision, 0);

    let old_devices = block_on(store.device_records(user, SENDER_DEVICE)).expect("old devices");
    assert_eq!(old_devices[0].status, DeviceKeyStatusV2::Revoked);
    assert!(
        block_on(store.active_devices(user, previous))
            .expect("old active")
            .is_empty(),
        "no active device remains in the old epoch"
    );

    // The genesis device of the new epoch is active with `bundleRevision = 1`.
    let genesis =
        block_on(store.device_records(user, golden_uuid(&golden, "/inputs/newDeviceUuid")))
            .expect("genesis");
    assert_eq!(genesis.len(), 1);
    assert_eq!(genesis[0].status, DeviceKeyStatusV2::Active);
    assert_eq!(genesis[0].key_epoch_id, new_epoch);
    assert_eq!(genesis[0].bundle_revision, 1);
    assert_eq!(
        genesis[0].device_key_id,
        golden_uuid(&golden, "/inputs/newDeviceKeyId")
    );

    // New backup at revision 1 with the golden commitment; the identity row is
    // the new epoch hybrid identity (both halves) — no v1 identity upgrade.
    let backup = block_on(store.key_backup(user))
        .expect("key backup")
        .expect("stored backup");
    assert_eq!(backup.primary_key_epoch_id, new_epoch);
    assert_eq!(backup.backup_revision, 1);
    assert_eq!(backup.epoch_set_revision, 1);
    assert_eq!(
        backup.epoch_set_hash_base64_url,
        golden["keyBackup"]["record"]["epochSetHashBase64Url"]
            .as_str()
            .expect("golden hash")
    );
    let identity = block_on(store.epoch_identity(user, new_epoch))
        .expect("identity")
        .expect("new identity");
    assert_eq!(
        identity.ed25519_public_key_base64_url,
        golden["newEpochIdentity"]["accountIdentityEd25519PublicKeyBase64Url"]
            .as_str()
            .expect("ed25519")
    );
    assert_eq!(
        identity.ml_dsa65_public_key_base64_url,
        golden["newEpochIdentity"]["accountIdentityMlDsa65PublicKeyBase64Url"]
            .as_str()
            .expect("ml-dsa")
    );

    // `locked -> active_new_epoch`, one epoch per lock transition.
    let account = block_on(store.account_state(user))
        .expect("account state")
        .expect("row");
    assert_eq!(account.state, "ActiveNewEpoch");

    // Exact replay returns the stored result; a different idempotency key or a
    // second rotation is `409`.
    block_on(service.create_epoch(user, request.clone(), now())).expect("exact replay");
    let mut repeat = request;
    repeat.idempotency_key = Uuid::from_u128(0x9001);
    expect_code(
        block_on(service.create_epoch(user, repeat, now())),
        FscpV2ErrorCode::EpochsNotAllowedInCurrentAccountState,
    );
}

#[test]
fn golden_normal_rotation_is_refused_outside_locked_with_a_primary_epoch() {
    for state_name in [
        "Active",
        "ActiveNewEpoch",
        "Recovering",
        "Rotating",
        "Frozen",
    ] {
        let golden = rotation_golden();
        let request = golden_rotation_request(&golden);
        let (mut state, user, _, _) = locked_with_previous_primary(&golden);
        state.accounts.insert(
            user,
            FscpV2AccountState {
                state: state_name.into(),
                freeze: state_name == "Frozen",
            },
        );
        let service = epoch_service(store(state), user, false);
        expect_code(
            block_on(service.create_epoch(user, request, now())),
            FscpV2ErrorCode::EpochsNotAllowedInCurrentAccountState,
        );
    }
}

#[test]
fn golden_normal_rotation_requires_fresh_recovery_not_a_step_up_token() {
    let golden = rotation_golden();

    let (state, user, previous, _) = locked_with_previous_primary(&golden);
    let fake_store = store(state);
    let service = epoch_service(fake_store.clone(), user, false);
    let mut request = golden_rotation_request(&golden);
    let session_id = request.account_recovery_session_id.expect("golden session");
    request.account_recovery_session_id = None;
    expect_status(
        block_on(service.create_epoch(user, request.clone(), now())),
        400,
    );

    request.account_recovery_session_id = Some(Uuid::nil());
    expect_status(
        block_on(service.create_epoch(user, request.clone(), now())),
        400,
    );

    // A step-up token never substitutes for the recovery session (§3.5/D29).
    request.account_recovery_session_id = None;
    request.step_up_token = Some("step-up-token".into());
    expect_status(block_on(service.create_epoch(user, request, now())), 400);

    // None of the three refusals wrote anything.
    let epochs = block_on(fake_store.epoch_records(user)).expect("epochs");
    assert_eq!(epochs.len(), 1);
    assert_eq!(epochs[0].key_epoch_id, previous);
    assert!(epochs[0].is_primary);
    assert!(
        block_on(fake_store.key_backup(user))
            .expect("backup")
            .is_none()
    );

    // The locked path ignores the step-up token when the recovery session is
    // present (the fresh recovery is the required factor).
    let (state, user, _, _) = locked_with_previous_primary(&golden);
    let service = epoch_service_with_recovery(store(state), user, recovery_for(user, session_id));
    let mut request = golden_rotation_request(&golden);
    request.step_up_token = Some("step-up-token".into());
    block_on(service.create_epoch(user, request, now())).expect("recovery session is the factor");
}

#[test]
fn golden_normal_rotation_rejects_unknown_expired_or_foreign_recovery_sessions() {
    let golden = rotation_golden();

    for error in [
        AccountRecoverySessionError::Invalid,
        AccountRecoverySessionError::Expired,
    ] {
        let (state, user, previous, _) = locked_with_previous_primary(&golden);
        let store = store(state);
        let request = golden_rotation_request(&golden);
        let session_id = request.account_recovery_session_id.expect("golden session");
        // The verifier answers for the exact id, so the request is otherwise
        // fully valid: only the Auth verdict can reject it.
        let service = epoch_service_with_recovery(
            store.clone(),
            user,
            RecoverySessionGate::new(Some(Arc::new(StubRecoverySession {
                session_id,
                verdict: Err(error),
            }))),
        );
        let reject = block_on(service.create_epoch(user, request, now()))
            .expect_err("recovery verdict must reject");
        assert_eq!(
            reject.code(),
            Some(FscpV2ErrorCode::EpochsStepUpRequired),
            "{error:?}"
        );
        assert_eq!(reject.status(), 403);

        // No write of any kind: the old epoch stays the only primary and its
        // device stays active; no backup/genesis row appears.
        let epochs = block_on(store.epoch_records(user)).expect("epochs");
        assert_eq!(epochs.len(), 1);
        assert_eq!(epochs[0].key_epoch_id, previous);
        assert!(epochs[0].is_primary);
        assert_eq!(epochs[0].status, EpochStatusV2::Active);
        assert!(block_on(store.key_backup(user)).expect("backup").is_none());
        let devices = block_on(store.device_records(user, SENDER_DEVICE)).expect("devices");
        assert_eq!(devices[0].status, DeviceKeyStatusV2::Active);
    }

    // A session of another account: the verifier resolves a different user (or,
    // equivalently, the store has no row for this pair) — both must be refused.
    let (state, user, previous, _) = locked_with_previous_primary(&golden);
    let store = store(state);
    let request = golden_rotation_request(&golden);
    let session_id = request.account_recovery_session_id.expect("golden session");
    let service = epoch_service_with_recovery(
        store.clone(),
        user,
        RecoverySessionGate::new(Some(Arc::new(StubRecoverySession {
            session_id,
            verdict: Ok(VerifiedAccountRecoverySession {
                user_uuid: Uuid::from_u128(0x5151),
            }),
        }))),
    );
    let reject = block_on(service.create_epoch(user, request, now())).expect_err("foreign session");
    assert_eq!(reject.code(), Some(FscpV2ErrorCode::EpochsStepUpRequired));
    assert_eq!(reject.status(), 403);

    // The refusal happens before the write: the old primary, its device and the
    // absent new backup are untouched.
    let epochs = block_on(store.epoch_records(user)).expect("epochs");
    assert_eq!(epochs.len(), 1);
    assert_eq!(epochs[0].key_epoch_id, previous);
    assert!(epochs[0].is_primary);
    assert!(block_on(store.key_backup(user)).expect("backup").is_none());
    let devices = block_on(store.device_records(user, SENDER_DEVICE)).expect("devices");
    assert_eq!(devices[0].status, DeviceKeyStatusV2::Active);
}

#[test]
fn golden_normal_rotation_without_a_recovery_verifier_is_service_unavailable() {
    let golden = rotation_golden();
    let (state, user, previous, _) = locked_with_previous_primary(&golden);
    let store = store(state);
    let request = golden_rotation_request(&golden);
    let service = epoch_service_with_recovery(store.clone(), user, RecoverySessionGate::new(None));
    let reject = block_on(service.create_epoch(user, request, now())).expect_err("no verifier");
    assert_eq!(reject.status(), 503);
    assert_eq!(reject.code(), None, "no §16 code for an Auth outage");

    let epochs = block_on(store.epoch_records(user)).expect("epochs");
    assert_eq!(epochs.len(), 1);
    assert_eq!(epochs[0].key_epoch_id, previous);
    assert!(epochs[0].is_primary);
}

#[test]
fn golden_normal_rotation_rejects_epoch_set_revision_two() {
    let golden = rotation_golden();
    let (state, user, _, _) = locked_with_previous_primary(&golden);
    let store = store(state);
    let request = golden_rotation_request(&golden);
    let service = epoch_service_with_recovery(
        store,
        user,
        recovery_for(
            user,
            request.account_recovery_session_id.expect("golden session"),
        ),
    );
    let mut request = request;
    request.key_backup.epoch_set_revision = 2;
    expect_code(
        block_on(service.create_epoch(user, request, now())),
        FscpV2ErrorCode::KeyBackupRevisionConflict,
    );
}

#[test]
fn golden_normal_rotation_request_carries_no_v1_identity_fields() {
    let golden = rotation_golden();
    let object = golden["request"]["object"]
        .as_object()
        .expect("request object");
    let mut fields: Vec<&str> = object.keys().map(String::as_str).collect();
    fields.sort_unstable();
    assert_eq!(
        fields,
        [
            "accountRecoverySessionId",
            "idempotencyKey",
            "keyBackup",
            "newDeviceKeyBundle",
            "newDeviceKeyId",
            "newEpochAccountIdentityMlDsa65PublicKeyBase64Url",
            "newEpochAccountIdentityPublicKeyBase64Url",
            "newKeyEpochId",
            "uxConfirmationId",
        ]
    );
    for v1_field in [
        "stepUpToken",
        "newDeviceSigningPublicKeyBase64Url",
        "newDeviceAgreementPublicKeyBase64Url",
        "newDeviceKeyBundleHashBase64Url",
    ] {
        assert!(
            !object.contains_key(v1_field),
            "the v2 request carries no {v1_field}"
        );
    }
    // The v2 DTO rejects nothing silently, but every accepted field is the v2
    // one; the bundle identity is the new epoch identity (both halves).
    let request = golden_rotation_request(&golden);
    assert_eq!(
        request.new_epoch_account_identity_public_key_base64_url,
        golden["newEpochIdentity"]["accountIdentityEd25519PublicKeyBase64Url"]
            .as_str()
            .expect("ed25519")
    );
    assert_eq!(
        request.new_epoch_account_identity_ml_dsa65_public_key_base64_url,
        golden["newEpochIdentity"]["accountIdentityMlDsa65PublicKeyBase64Url"]
            .as_str()
            .expect("ml-dsa")
    );
}

#[test]
fn golden_normal_rotation_rejects_a_pre_rotation_backup_or_revision() {
    let golden = rotation_golden();

    let (state, user, previous, _) = locked_with_previous_primary(&golden);
    let service = epoch_service(store(state), user, false);
    let mut request = golden_rotation_request(&golden);
    request.key_backup.primary_key_epoch_id = previous;
    expect_code(
        block_on(service.create_epoch(user, request, now())),
        FscpV2ErrorCode::KeyBackupEpochMismatch,
    );

    let (state, user, _, _) = locked_with_previous_primary(&golden);
    let service = epoch_service(store(state), user, false);
    let mut request = golden_rotation_request(&golden);
    request.key_backup.backup_revision = 2;
    expect_code(
        block_on(service.create_epoch(user, request, now())),
        FscpV2ErrorCode::KeyBackupRevisionConflict,
    );

    let (state, user, _, _) = locked_with_previous_primary(&golden);
    let service = epoch_service(store(state), user, false);
    let mut request = golden_rotation_request(&golden);
    request.key_backup.epoch_set_revision = 0;
    expect_code(
        block_on(service.create_epoch(user, request, now())),
        FscpV2ErrorCode::KeyBackupRevisionConflict,
    );

    // A bundle signed for another epoch fails both signatures and the binding.
    let (state, user, previous, _) = locked_with_previous_primary(&golden);
    let service = epoch_service(store(state), user, false);
    let mut request = golden_rotation_request(&golden);
    request.new_device_key_bundle.key_epoch_id = previous;
    expect_status(block_on(service.create_epoch(user, request, now())), 400);
}

#[test]
fn golden_normal_rotation_cas_miss_writes_nothing() {
    // The service saw `Locked`; a concurrent request already moved the account.
    // The store CAS rejects the transition and no epoch/backup/device is written
    // (the PG transaction additionally rolls the old-epoch lock/revoke back).
    let golden = rotation_golden();
    let (state, user, previous, new_epoch) = locked_with_previous_primary(&golden);
    let store = store(state);
    let request = golden_rotation_request(&golden);
    let write = FscpV2EpochWrite {
        user_uuid: user,
        new_key_epoch_id: new_epoch,
        new_identity: FscpV2EpochIdentityWrite {
            key_epoch_id: new_epoch,
            status: EpochStatusV2::Active,
            ed25519_public_key_base64_url: request
                .new_epoch_account_identity_public_key_base64_url
                .clone(),
            ml_dsa65_public_key_base64_url: request
                .new_epoch_account_identity_ml_dsa65_public_key_base64_url
                .clone(),
        },
        previous_primary: Some(previous),
        backup: FscpV2KeyBackupWrite {
            user_uuid: user,
            primary_key_epoch_id: new_epoch,
            backup_key_id: request.key_backup.backup_key_id,
            backup_revision: 1,
            epoch_set_revision: 1,
            epoch_set_hash_base64_url: request.key_backup.epoch_set_hash_base64_url.clone(),
            record_canonical_json: String::new(),
            identities: Vec::new(),
            now: now(),
        },
        genesis_device: FscpV2GenesisDevice {
            device_uuid: request.new_device_key_bundle.device_uuid,
            device_key_id: request.new_device_key_bundle.device_key_id,
            bundle_canonical_json: String::new(),
            bundle_revision: 1,
        },
        // The account is no longer `Locked`.
        state_transition: Some(FscpV2StateTransition {
            from: Some("Active".into()),
            to: "ActiveNewEpoch",
        }),
        idempotency_key: request.idempotency_key,
        idempotency_body_hash: hash32(0xAA),
        now: now(),
    };
    let outcome = block_on(store.create_epoch(write)).expect("store write");
    assert!(matches!(outcome, FscpV2EpochWriteOutcome::NotAllowed));

    let epochs = block_on(store.epoch_records(user)).expect("epochs");
    assert_eq!(epochs.len(), 1, "no new epoch row");
    assert!(epochs[0].is_primary, "the old epoch stays primary");
    assert_eq!(epochs[0].status, EpochStatusV2::Active);
    assert!(block_on(store.key_backup(user)).expect("backup").is_none());
    assert!(
        block_on(store.device_records(user, request.new_device_key_bundle.device_uuid))
            .expect("genesis")
            .is_empty()
    );
    let old_devices = block_on(store.device_records(user, SENDER_DEVICE)).expect("old");
    assert_eq!(
        old_devices[0].status,
        DeviceKeyStatusV2::Active,
        "a rejected rotation does not revoke the old devices"
    );
}

// ── Devices: bundle + approve v2 ────────────────────────────────────────────

const NEW_DEVICE: Uuid = uuid::uuid!("77770000-0000-4000-8000-000000000001");

fn active_state() -> FscpV2AccountState {
    FscpV2AccountState {
        state: "Active".into(),
        freeze: false,
    }
}

fn seed_active_device(
    state: &mut FakeState,
    epoch: Uuid,
    signer: &TestSigner,
    identity: &TestSigner,
) {
    let bundle = device_bundle(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: SENDER_DEVICE,
        key_epoch_id: epoch,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x5555),
        device_signer: signer,
        identity: Some(identity),
        pre_key_ids: Vec::new(),
    });
    state.records.push(record(
        SENDER,
        epoch,
        SENDER_DEVICE,
        SENDER_DEVICE_KEY_ID,
        DeviceKeyStatusV2::Active,
        1,
        bundle,
    ));
}

fn approve_request(
    approver: &TestSigner,
    approving_device_uuid: Uuid,
    new_device: &TestSigner,
    new_device_uuid: Uuid,
    epoch: Uuid,
) -> ApproveDeviceV2RequestDto {
    let new_device_key_id = device_key_id_v2(&SENDER, &new_device_uuid, &epoch);
    let payload = [
        DEVICE_APPROVE_DOMAIN_V2,
        &SENDER.to_string(),
        &epoch.to_string(),
        &new_device_uuid.to_string(),
        &approving_device_uuid.to_string(),
        &new_device_key_id.to_string(),
        &new_device.ed_public_b64(),
        &new_device.ml_public_b64(),
    ]
    .join(" | ");
    let (ed25519, ml_dsa) = hybrid_sign(approver, payload.as_bytes());
    ApproveDeviceV2RequestDto {
        approving_device_uuid,
        approval_signature_base64_url: ed25519,
        approval_ml_dsa65_signature_base64_url: ml_dsa,
        new_device_key_id,
        new_device_signing_ed25519_public_key_base64_url: new_device.ed_public_b64(),
        new_device_signing_ml_dsa65_public_key_base64_url: new_device.ml_public_b64(),
    }
}

#[test]
fn pending_enrollment_writes_and_caps_at_sixteen() {
    let identity = TestSigner::from_seed(20);
    let device = TestSigner::from_seed(200);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, active_state());
    let store = store(state);
    let service = device_service(store.clone());

    let pending = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x5555),
        device_signer: &device,
        identity: None,
        pre_key_ids: Vec::new(),
    });
    block_on(service.put_bundle(SENDER, SENDER_EPOCH, NEW_DEVICE, pending, now())).expect("enroll");

    let records = block_on(store.device_records(SENDER, NEW_DEVICE)).expect("records");
    assert_eq!(records[0].status, DeviceKeyStatusV2::Pending);

    // Pending bundle нельзя обновить этим эндпоинтом (D42).
    let updated = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 2,
        signed_pre_key_id: Uuid::from_u128(0x5555),
        device_signer: &device,
        identity: None,
        pre_key_ids: Vec::new(),
    });
    expect_code(
        block_on(service.put_bundle(SENDER, SENDER_EPOCH, NEW_DEVICE, updated, now())),
        FscpV2ErrorCode::DevicesBundleRevisionConflict,
    );
}

#[test]
fn pending_cap_rejects_the_seventeenth_device() {
    let identity = TestSigner::from_seed(21);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, active_state());
    for index in 0..16_u128 {
        let device_uuid = Uuid::from_u128(0x1000 + index);
        state.records.push(record(
            SENDER,
            SENDER_EPOCH,
            device_uuid,
            Uuid::from_u128(0x2000 + index),
            DeviceKeyStatusV2::Pending,
            1,
            json!({}),
        ));
        state
            .pending_created
            .insert((SENDER, SENDER_EPOCH, device_uuid), now());
    }
    let store = store(state);
    let service = device_service(store);

    let device = TestSigner::from_seed(210);
    let pending = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x5555),
        device_signer: &device,
        identity: None,
        pre_key_ids: Vec::new(),
    });
    expect_code(
        block_on(service.put_bundle(SENDER, SENDER_EPOCH, NEW_DEVICE, pending, now())),
        FscpV2ErrorCode::DevicesPendingLimitExceeded,
    );
}

#[test]
fn stale_pending_devices_are_reaped_and_free_a_slot() {
    let identity = TestSigner::from_seed(22);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, active_state());
    for index in 0..16_u128 {
        let device_uuid = Uuid::from_u128(0x3000 + index);
        state.records.push(record(
            SENDER,
            SENDER_EPOCH,
            device_uuid,
            Uuid::from_u128(0x4000 + index),
            DeviceKeyStatusV2::Pending,
            1,
            json!({}),
        ));
        state.pending_created.insert(
            (SENDER, SENDER_EPOCH, device_uuid),
            now() - time::Duration::hours(25),
        );
    }
    let store = store(state);
    let service = device_service(store.clone());

    let device = TestSigner::from_seed(220);
    let pending = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x5555),
        device_signer: &device,
        identity: None,
        pre_key_ids: Vec::new(),
    });
    block_on(service.put_bundle(SENDER, SENDER_EPOCH, NEW_DEVICE, pending, now()))
        .expect("stale pending freed the slot");
}

#[test]
fn approve_v2_then_active_bundle_publishes() {
    let identity = TestSigner::from_seed(23);
    let approver = TestSigner::from_seed(161);
    let new_device = TestSigner::from_seed(162);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, active_state());
    seed_active_device(&mut state, SENDER_EPOCH, &approver, &identity);
    let store = store(state);
    let service = device_service(store.clone());

    let pending = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x6666),
        device_signer: &new_device,
        identity: None,
        pre_key_ids: Vec::new(),
    });
    block_on(service.put_bundle(SENDER, SENDER_EPOCH, NEW_DEVICE, pending, now())).expect("enroll");

    let approve = approve_request(
        &approver,
        SENDER_DEVICE,
        &new_device,
        NEW_DEVICE,
        SENDER_EPOCH,
    );
    block_on(service.approve(SENDER, SENDER_EPOCH, NEW_DEVICE, approve, now())).expect("approve");

    // Active bundle после approve сохраняет revision 1 (§3.2).
    let active = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x6666),
        device_signer: &new_device,
        identity: Some(&identity),
        pre_key_ids: Vec::new(),
    });
    block_on(service.put_bundle(SENDER, SENDER_EPOCH, NEW_DEVICE, active, now()))
        .expect("activate");

    let records = block_on(store.device_records(SENDER, NEW_DEVICE)).expect("records");
    assert_eq!(records[0].status, DeviceKeyStatusV2::Active);
    assert_eq!(records[0].bundle_revision, 1);
}

#[test]
fn approve_v2_with_a_foreign_signature_is_rejected() {
    let identity = TestSigner::from_seed(24);
    let approver = TestSigner::from_seed(163);
    let foreign = TestSigner::from_seed(164);
    let new_device = TestSigner::from_seed(165);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, active_state());
    seed_active_device(&mut state, SENDER_EPOCH, &approver, &identity);
    let store = store(state);
    let service = device_service(store);

    let pending = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x7777),
        device_signer: &new_device,
        identity: None,
        pre_key_ids: Vec::new(),
    });
    block_on(service.put_bundle(SENDER, SENDER_EPOCH, NEW_DEVICE, pending, now())).expect("enroll");

    let approve = approve_request(
        &foreign,
        SENDER_DEVICE,
        &new_device,
        NEW_DEVICE,
        SENDER_EPOCH,
    );
    match block_on(service.approve(SENDER, SENDER_EPOCH, NEW_DEVICE, approve, now())) {
        Err(reject) => {
            assert_eq!(reject.status(), 400, "{reject:?}");
            assert_eq!(
                reject.code_str(),
                Some("messaging.e2e.devices.approval_signature_invalid")
            );
        }
        Ok(value) => panic!("ожидался отказ, получено {value:?}"),
    }
}

#[test]
fn approval_off_activates_an_active_bundle_without_an_approval_row() {
    let identity = TestSigner::from_seed(28);
    let new_device = TestSigner::from_seed(171);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, active_state());
    let store = store(state);
    let service = device_service_with_policy(
        store.clone(),
        Some(Arc::new(StubDeviceApprovalPolicy {
            required: Ok(false),
        })),
    );

    let pending = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x2727),
        device_signer: &new_device,
        identity: None,
        pre_key_ids: Vec::new(),
    });
    block_on(service.put_bundle(SENDER, SENDER_EPOCH, NEW_DEVICE, pending, now())).expect("enroll");

    let active = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x2727),
        device_signer: &new_device,
        identity: Some(&identity),
        pre_key_ids: Vec::new(),
    });
    block_on(service.put_bundle(SENDER, SENDER_EPOCH, NEW_DEVICE, active, now()))
        .expect("the password-backed active bundle activates without an approval row");

    let records = block_on(store.device_records(SENDER, NEW_DEVICE)).expect("records");
    assert_eq!(records[0].status, DeviceKeyStatusV2::Active);
    assert_eq!(records[0].bundle_revision, 1);
}

#[test]
fn approval_on_requires_the_approval_row_for_an_active_bundle() {
    let identity = TestSigner::from_seed(29);
    let new_device = TestSigner::from_seed(172);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, active_state());
    let store = store(state);
    let service = device_service_with_policy(
        store.clone(),
        Some(Arc::new(StubDeviceApprovalPolicy { required: Ok(true) })),
    );

    let pending = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x2828),
        device_signer: &new_device,
        identity: None,
        pre_key_ids: Vec::new(),
    });
    block_on(service.put_bundle(SENDER, SENDER_EPOCH, NEW_DEVICE, pending, now())).expect("enroll");

    let active = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x2828),
        device_signer: &new_device,
        identity: Some(&identity),
        pre_key_ids: Vec::new(),
    });
    expect_status(
        block_on(service.put_bundle(SENDER, SENDER_EPOCH, NEW_DEVICE, active, now())),
        400,
    );
    let records = block_on(store.device_records(SENDER, NEW_DEVICE)).expect("records");
    assert_eq!(records[0].status, DeviceKeyStatusV2::Pending);
}

#[test]
fn an_unreadable_approval_setting_fails_closed() {
    let identity = TestSigner::from_seed(31);
    let new_device = TestSigner::from_seed(174);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, active_state());
    let store = store(state);
    let service = device_service_with_policy(
        store.clone(),
        Some(Arc::new(StubDeviceApprovalPolicy {
            required: Err("settings read failed".into()),
        })),
    );

    let pending = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x2929),
        device_signer: &new_device,
        identity: None,
        pre_key_ids: Vec::new(),
    });
    expect_status(
        block_on(service.put_bundle(SENDER, SENDER_EPOCH, NEW_DEVICE, pending, now())),
        500,
    );
    assert!(
        block_on(store.device_records(SENDER, NEW_DEVICE))
            .expect("records")
            .is_empty()
    );
}

#[test]
fn active_bundle_requires_pending_and_approve() {
    let identity = TestSigner::from_seed(25);
    let new_device = TestSigner::from_seed(166);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, active_state());
    let store = store(state);
    let service = device_service(store);

    let active = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x8888),
        device_signer: &new_device,
        identity: Some(&identity),
        pre_key_ids: Vec::new(),
    });
    expect_status(
        block_on(service.put_bundle(SENDER, SENDER_EPOCH, NEW_DEVICE, active, now())),
        400,
    );

    let pending = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x8888),
        device_signer: &new_device,
        identity: None,
        pre_key_ids: Vec::new(),
    });
    block_on(service.put_bundle(SENDER, SENDER_EPOCH, NEW_DEVICE, pending, now())).expect("enroll");

    let active = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x8888),
        device_signer: &new_device,
        identity: Some(&identity),
        pre_key_ids: Vec::new(),
    });
    expect_status(
        block_on(service.put_bundle(SENDER, SENDER_EPOCH, NEW_DEVICE, active, now())),
        400,
    );
}

#[test]
fn active_bundle_update_requires_stored_plus_one_and_retains_the_previous() {
    let identity = TestSigner::from_seed(26);
    let device = TestSigner::from_seed(167);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, active_state());
    seed_active_device(&mut state, SENDER_EPOCH, &device, &identity);
    let store = store(state);
    let service = device_service(store.clone());

    let updated = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: SENDER_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 2,
        signed_pre_key_id: Uuid::from_u128(0x5555),
        device_signer: &device,
        identity: Some(&identity),
        pre_key_ids: vec![Uuid::from_u128(0x1234)],
    });
    block_on(service.put_bundle(SENDER, SENDER_EPOCH, SENDER_DEVICE, updated, now()))
        .expect("update");

    let retained = block_on(store.retained_bundle(
        FscpV2LeaseKey {
            user_uuid: SENDER,
            key_epoch_id: SENDER_EPOCH,
            device_uuid: SENDER_DEVICE,
        },
        1,
    ))
    .expect("retained");
    assert!(
        retained.is_some(),
        "previous active revision retained (D42)"
    );

    // Revision +3 (пропуск) → conflict.
    let skipped = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: SENDER_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 4,
        signed_pre_key_id: Uuid::from_u128(0x5555),
        device_signer: &device,
        identity: Some(&identity),
        pre_key_ids: Vec::new(),
    });
    expect_code(
        block_on(service.put_bundle(SENDER, SENDER_EPOCH, SENDER_DEVICE, skipped, now())),
        FscpV2ErrorCode::DevicesBundleRevisionConflict,
    );
}

#[test]
fn active_bundle_update_cannot_rotate_the_signed_pre_key() {
    let identity = TestSigner::from_seed(27);
    let device = TestSigner::from_seed(168);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, active_state());
    seed_active_device(&mut state, SENDER_EPOCH, &device, &identity);
    let store = store(state);
    let service = device_service(store);

    let rotated = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: SENDER_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 2,
        signed_pre_key_id: Uuid::from_u128(0x9999),
        device_signer: &device,
        identity: Some(&identity),
        pre_key_ids: Vec::new(),
    });
    expect_status(
        block_on(service.put_bundle(SENDER, SENDER_EPOCH, SENDER_DEVICE, rotated, now())),
        400,
    );
}

// ── D2D recovery v2 ─────────────────────────────────────────────────────────

fn d2d_sign(envelope: &mut Value, source: &TestSigner) {
    let object = envelope.as_object().expect("envelope object");
    let canonical = d2d_canonical_without_signature_v2(object).expect("canonical envelope");
    let preimage = d2d_signature_preimage_v2(&canonical);
    let (ed25519, ml_dsa) = hybrid_sign(source, &preimage);
    envelope["sourceDeviceSignature"] = json!({
        "ed25519Base64Url": ed25519,
        "mlDsa65Base64Url": ml_dsa,
    });
}

fn d2d_envelope(
    source: &TestSigner,
    target_device_key_id: Uuid,
    epoch: Uuid,
    subset_count: u32,
) -> Value {
    let mut envelope = json!({
        "version": 2,
        "recoveryRequestId": Uuid::from_u128(0x0d2d).to_string(),
        "userUuid": SENDER.to_string(),
        "sourceDeviceUuid": SENDER_DEVICE.to_string(),
        "targetDeviceUuid": RECEIVER_DEVICE.to_string(),
        "targetDeviceKeyId": target_device_key_id.to_string(),
        "transferredKeyEpochIds": [epoch.to_string()],
        "subsetKeyEpochIds": [epoch.to_string()],
        "subsetIndex": 0,
        "subsetCount": subset_count,
        "ephemeralPublicKeyBase64Url": key32(0x01),
        "kemCiphertextBase64Url": encode_base64url_v2(&[0x02; 1088]),
        "saltBase64Url": key32(0x03),
        "aead": { "name": "xchacha20-poly1305", "nonceBase64Url": encode_base64url_v2(&[0x04; 24]) },
        "ciphertextBase64Url": encode_base64url_v2(&[0x05; 48]),
        "sourceSigningPublicKey": {
            "ed25519Base64Url": source.ed_public_b64(),
            "mlDsa65Base64Url": source.ml_public_b64(),
        },
    });
    let object = envelope.as_object().expect("envelope object");
    let canonical = d2d_canonical_without_signature_v2(object).expect("canonical envelope");
    let preimage = d2d_signature_preimage_v2(&canonical);
    let (ed25519, ml_dsa) = hybrid_sign(source, &preimage);
    envelope["sourceDeviceSignature"] = json!({
        "ed25519Base64Url": ed25519,
        "mlDsa65Base64Url": ml_dsa,
    });
    envelope
}

fn d2d_state(source: &TestSigner, target_signer: &TestSigner) -> FakeState {
    let mut state = FakeState::default();
    state.accounts.insert(SENDER, active_state());
    state.records.push(record(
        SENDER,
        RECEIVER_EPOCH,
        SENDER_DEVICE,
        SENDER_DEVICE_KEY_ID,
        DeviceKeyStatusV2::Active,
        1,
        json!({
            "signingEd25519PublicKeyBase64Url": source.ed_public_b64(),
            "signingMlDsa65PublicKeyBase64Url": source.ml_public_b64(),
        }),
    ));
    state.records.push(record(
        SENDER,
        RECEIVER_EPOCH,
        RECEIVER_DEVICE,
        RECEIVER_DEVICE_KEY_ID,
        DeviceKeyStatusV2::Pending,
        1,
        json!({}),
    ));
    let _ = target_signer;
    state
}

#[test]
fn d2d_single_envelope_is_stored_and_fetched() {
    let source = TestSigner::from_seed(30);
    let target = TestSigner::from_seed(31);
    let store = store(d2d_state(&source, &target));
    let service = d2d_service(store.clone());
    let envelope = d2d_envelope(&source, RECEIVER_DEVICE_KEY_ID, RECEIVER_EPOCH, 1);

    let response = block_on(service.post_envelope(
        SENDER,
        RECEIVER_EPOCH,
        RECEIVER_DEVICE,
        PostDeviceRecoveryEnvelopeRequestDto {
            envelope: envelope.clone(),
            trusted_device_approval_token: None,
        },
    ))
    .expect("post envelope");
    assert_eq!(response.recovery_request_id, Uuid::from_u128(0x0d2d));

    let fetched = block_on(service.get_envelope(SENDER, RECEIVER_EPOCH, RECEIVER_DEVICE))
        .expect("get envelope");
    assert_eq!(fetched.envelope, envelope);
    assert_eq!(fetched.trusted_device_approval_token, None);
}

#[test]
fn d2d_approval_token_is_relayed_to_the_target_and_bound_to_epoch_and_device() {
    let source = TestSigner::from_seed(32);
    let target = TestSigner::from_seed(33);
    let first_store = store(d2d_state(&source, &target));
    let service = d2d_service(first_store);
    let envelope = d2d_envelope(&source, RECEIVER_DEVICE_KEY_ID, RECEIVER_EPOCH, 1);
    let token = tokens()
        .issue_device_approval(SENDER, RECEIVER_EPOCH, RECEIVER_DEVICE, SENDER_DEVICE)
        .expect("approval token")
        .0;
    block_on(service.post_envelope(
        SENDER,
        RECEIVER_EPOCH,
        RECEIVER_DEVICE,
        PostDeviceRecoveryEnvelopeRequestDto {
            envelope,
            trusted_device_approval_token: Some(token.clone()),
        },
    ))
    .expect("post with token");
    let fetched = block_on(service.get_envelope(SENDER, RECEIVER_EPOCH, RECEIVER_DEVICE))
        .expect("get envelope");
    assert_eq!(
        fetched.trusted_device_approval_token.as_deref(),
        Some(token.as_str()),
        "the target receives the source-relayed approval token"
    );

    // A token issued for another device is refused before any store write.
    let second_store = store(d2d_state(&source, &target));
    let service = d2d_service(second_store.clone());
    let wrong = tokens()
        .issue_device_approval(SENDER, RECEIVER_EPOCH, SENDER_DEVICE, SENDER_DEVICE)
        .expect("wrong token")
        .0;
    let envelope = d2d_envelope(&source, RECEIVER_DEVICE_KEY_ID, RECEIVER_EPOCH, 1);
    expect_status(
        block_on(service.post_envelope(
            SENDER,
            RECEIVER_EPOCH,
            RECEIVER_DEVICE,
            PostDeviceRecoveryEnvelopeRequestDto {
                envelope,
                trusted_device_approval_token: Some(wrong),
            },
        )),
        403,
    );
    second_store.with(|state| assert!(state.envelopes.is_empty(), "wrong token writes nothing"));
}

/// §10.4/§17: the 15-minute transport TTL is enforced on the store read. An
/// envelope past its `expiresAt` is a typed 404 and the failed read leaves the
/// stored row and the replay map byte-equal (nothing is applied or rewritten).
#[test]
fn server_expired_d2d_envelope_is_rejected_without_writing() {
    let source = TestSigner::from_seed(40);
    let target = TestSigner::from_seed(41);
    let mut state = d2d_state(&source, &target);
    let envelope = d2d_envelope(&source, RECEIVER_DEVICE_KEY_ID, RECEIVER_EPOCH, 1);
    let canonical = canonical_json_v2_bytes(&envelope).expect("canonical envelope");
    let key = (SENDER, RECEIVER_EPOCH, RECEIVER_DEVICE);
    let stored = FscpV2StoredD2dEnvelope {
        source_device_uuid: SENDER_DEVICE,
        recovery_request_id: Uuid::from_u128(0x0d2d),
        transferred_key_epoch_ids: vec![RECEIVER_EPOCH],
        envelope_canonical_json: String::from_utf8(canonical).expect("utf8 envelope"),
        trusted_device_approval_token: None,
        created_at: now() - time::Duration::minutes(16),
        expires_at: now() - time::Duration::minutes(1),
    };
    state.envelopes.insert(key, stored.clone());
    state.d2d_now = Some(now());
    let store = store(state);
    let service = d2d_service(store.clone());
    let snapshot = |state: &mut FakeState| {
        (
            state.accounts.clone(),
            state.records.clone(),
            state.envelopes.clone(),
            state.envelope_bodies.clone(),
        )
    };
    let before = store.with(snapshot);

    let error = block_on(service.get_envelope(SENDER, RECEIVER_EPOCH, RECEIVER_DEVICE))
        .expect_err("an expired envelope is not served");
    assert_eq!(
        error,
        FscpV2LifecycleReject::NotFound("Recovery envelope not found or expired.".into())
    );
    assert_eq!(error.status(), 404);
    assert!(error.code().is_none(), "the 404 branch carries no §16 code");

    let after = store.with(snapshot);
    assert_eq!(
        before, after,
        "an expired read leaves registry, FSM, and replay state byte-equal"
    );
    assert_eq!(
        after.2.get(&key),
        Some(&stored),
        "the expired row stays byte-identical"
    );
}

#[test]
fn d2d_subset_count_above_one_is_envelope_invalid() {
    let source = TestSigner::from_seed(32);
    let target = TestSigner::from_seed(33);
    let store = store(d2d_state(&source, &target));
    let service = d2d_service(store);
    let envelope = d2d_envelope(&source, RECEIVER_DEVICE_KEY_ID, RECEIVER_EPOCH, 2);
    expect_code(
        block_on(service.post_envelope(
            SENDER,
            RECEIVER_EPOCH,
            RECEIVER_DEVICE,
            PostDeviceRecoveryEnvelopeRequestDto {
                envelope,
                trusted_device_approval_token: None,
            },
        )),
        FscpV2ErrorCode::DevicesRecoverKeyEnvelopeInvalid,
    );
}

#[test]
fn d2d_tampered_signature_is_envelope_invalid() {
    let source = TestSigner::from_seed(34);
    let target = TestSigner::from_seed(35);
    let store = store(d2d_state(&source, &target));
    let service = d2d_service(store);
    let mut envelope = d2d_envelope(&source, RECEIVER_DEVICE_KEY_ID, RECEIVER_EPOCH, 1);
    envelope["recoveryRequestId"] = json!(Uuid::from_u128(0x0d2e).to_string());
    expect_code(
        block_on(service.post_envelope(
            SENDER,
            RECEIVER_EPOCH,
            RECEIVER_DEVICE,
            PostDeviceRecoveryEnvelopeRequestDto {
                envelope,
                trusted_device_approval_token: None,
            },
        )),
        FscpV2ErrorCode::DevicesRecoverKeyEnvelopeInvalid,
    );
}

#[test]
fn d2d_target_key_id_must_match_the_registry() {
    let source = TestSigner::from_seed(36);
    let target = TestSigner::from_seed(37);
    let store = store(d2d_state(&source, &target));
    let service = d2d_service(store);
    let envelope = d2d_envelope(&source, Uuid::from_u128(0xdead), RECEIVER_EPOCH, 1);
    expect_code(
        block_on(service.post_envelope(
            SENDER,
            RECEIVER_EPOCH,
            RECEIVER_DEVICE,
            PostDeviceRecoveryEnvelopeRequestDto {
                envelope,
                trusted_device_approval_token: None,
            },
        )),
        FscpV2ErrorCode::DevicesRecoverKeyEnvelopeInvalid,
    );
}

#[test]
fn d2d_same_request_id_with_a_different_body_is_subset_conflict() {
    let source = TestSigner::from_seed(38);
    let target = TestSigner::from_seed(39);
    let store = store(d2d_state(&source, &target));
    let service = d2d_service(store);
    let envelope = d2d_envelope(&source, RECEIVER_DEVICE_KEY_ID, RECEIVER_EPOCH, 1);
    block_on(service.post_envelope(
        SENDER,
        RECEIVER_EPOCH,
        RECEIVER_DEVICE,
        PostDeviceRecoveryEnvelopeRequestDto {
            envelope: envelope.clone(),
            trusted_device_approval_token: None,
        },
    ))
    .expect("first post");

    let mut other = envelope;
    other["ciphertextBase64Url"] = json!(encode_base64url_v2(&[0x09; 48]));
    d2d_sign(&mut other, &source);
    expect_code(
        block_on(service.post_envelope(
            SENDER,
            RECEIVER_EPOCH,
            RECEIVER_DEVICE,
            PostDeviceRecoveryEnvelopeRequestDto {
                envelope: other,
                trusted_device_approval_token: None,
            },
        )),
        FscpV2ErrorCode::DevicesRecoverKeySubsetConflict,
    );
}

// ── unlock-complete v2 ──────────────────────────────────────────────────────

fn unlock_request(
    identity: &TestSigner,
    device_signer: &TestSigner,
    backup_revision: u64,
    idempotency_key: Uuid,
) -> UnlockCompleteV2RequestDto {
    let device_uuid = Uuid::from_u128(0x9999_0000_0000_0002);
    let bundle = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x5555),
        device_signer,
        identity: Some(identity),
        pre_key_ids: Vec::new(),
    });
    let mut request = UnlockCompleteV2RequestDto {
        reset_request_id: Uuid::from_u128(0x5001),
        idempotency_key,
        challenge_id: Uuid::from_u128(0x5002),
        recovered_key_epoch_ids: vec![SENDER_EPOCH],
        epoch_identity_public_keys: vec![EpochIdentityPublicKeyV2Dto {
            key_epoch_id: SENDER_EPOCH,
            epoch_account_identity_public_key_base64_url: identity.ed_public_b64(),
            epoch_account_identity_ml_dsa65_public_key_base64_url: identity.ml_public_b64(),
        }],
        epoch_unlock_signatures: vec![EpochUnlockSignatureV2Dto {
            key_epoch_id: SENDER_EPOCH,
            ed25519_base64_url: String::new(),
            ml_dsa65_base64_url: String::new(),
        }],
        key_backup: key_backup(SENDER_EPOCH, backup_revision, 1, &hash32(0x31)),
        new_device_key_id: device_key_id_v2(&SENDER, &device_uuid, &SENDER_EPOCH),
        new_device_key_bundle: bundle,
        recovery_unlock_token: Some(
            tokens()
                .issue_recovery_unlock(SENDER, Uuid::from_u128(0x6001))
                .expect("recovery unlock token")
                .0,
        ),
        trusted_device_approval_token: None,
    };
    sign_unlock(identity, &mut request);
    request
}

fn recovering_state() -> FscpV2AccountState {
    FscpV2AccountState {
        state: "Recovering".into(),
        freeze: false,
    }
}

fn seed_recovery_unlock_backup(state: &mut FakeState) {
    state.recovery_backups.insert(
        SENDER,
        FscpV2StoredRecoveryBackup {
            primary_key_epoch_id: SENDER_EPOCH,
            recovery_key_id: Uuid::from_u128(0x6001),
            recovery_revision: 1,
            epoch_set_revision: 1,
            epoch_set_hash_base64_url: hash32(0x12),
            record_canonical_json: "{}".into(),
            used_at: None,
            updated_at: now(),
        },
    );
}

fn seed_unlock_flow(state: &mut FakeState) {
    state.accounts.insert(SENDER, recovering_state());
    state.unlock_challenges.insert(
        Uuid::from_u128(0x5002),
        FakeUnlockChallenge {
            user_uuid: SENDER,
            reset_request_id: Uuid::from_u128(0x5001),
            expires_at: now() + time::Duration::minutes(15),
            is_used: false,
        },
    );
    seed_recovery_unlock_backup(state);
}

fn expect_legacy_code<T: std::fmt::Debug>(
    result: Result<T, FscpV2LifecycleReject>,
    code: &str,
    status: u16,
) {
    match result {
        Err(reject) => {
            assert_eq!(reject.code_str(), Some(code), "{reject:?}");
            assert_eq!(reject.status(), status, "{reject:?}");
        }
        Ok(value) => panic!("ожидался отказ {code}, получено {value:?}"),
    }
}

fn sign_unlock(identity: &TestSigner, request: &mut UnlockCompleteV2RequestDto) {
    let identity_ids: Vec<String> = request
        .epoch_identity_public_keys
        .iter()
        .map(|entry| entry.key_epoch_id.to_string())
        .collect();
    let identity_keys: Vec<fscp_core::v2::backup::UnlockIdentityKeyV2<'_>> = request
        .epoch_identity_public_keys
        .iter()
        .zip(identity_ids.iter())
        .map(
            |(entry, key_epoch_id)| fscp_core::v2::backup::UnlockIdentityKeyV2 {
                key_epoch_id,
                ed25519_public_key_base64_url: &entry.epoch_account_identity_public_key_base64_url,
                ml_dsa65_public_key_base64_url: &entry
                    .epoch_account_identity_ml_dsa65_public_key_base64_url,
            },
        )
        .collect();
    let identity_hash =
        fscp_core::v2::backup::unlock_identity_keys_hash_v2(&identity_keys).expect("identity hash");
    let bundle_value = serde_json::to_value(&request.new_device_key_bundle).expect("bundle value");
    let bundle_canonical = canonical_json_v2_bytes(&bundle_value).expect("bundle canonical");
    let bundle_hash = fscp_core::v2::backup::new_device_key_bundle_hash_v2(&bundle_canonical);
    let recovered_ids: Vec<String> = request
        .recovered_key_epoch_ids
        .iter()
        .map(ToString::to_string)
        .collect();
    let recovered: Vec<&str> = recovered_ids.iter().map(String::as_str).collect();
    let user_uuid = SENDER.to_string();
    let reset_request_id = request.reset_request_id.to_string();
    let challenge_id = request.challenge_id.to_string();
    let backup_key_id = request.key_backup.backup_key_id.to_string();
    let primary_key_epoch_id = request.key_backup.primary_key_epoch_id.to_string();
    let payload = fscp_core::v2::backup::unlock_complete_payload_v2(
        &fscp_core::v2::backup::UnlockCompleteFieldsV2 {
            user_uuid: &user_uuid,
            reset_request_id: &reset_request_id,
            challenge_id: &challenge_id,
            backup_key_id: &backup_key_id,
            backup_revision: request.key_backup.backup_revision,
            primary_key_epoch_id: &primary_key_epoch_id,
            epoch_set_revision: request.key_backup.epoch_set_revision,
            epoch_set_hash_base64_url: &request.key_backup.epoch_set_hash_base64_url,
            recovered_key_epoch_ids: &recovered,
            epoch_identity_public_keys_hash_base64_url: &identity_hash,
            new_device_key_bundle_hash_base64_url: &bundle_hash,
        },
    )
    .expect("payload");
    let (ed25519, ml_dsa) = hybrid_sign(identity, payload.as_bytes());
    request.epoch_unlock_signatures = vec![EpochUnlockSignatureV2Dto {
        key_epoch_id: SENDER_EPOCH,
        ed25519_base64_url: ed25519,
        ml_dsa65_base64_url: ml_dsa,
    }];
}

#[test]
fn unlock_complete_first_recovery_creates_the_identity_row() {
    let identity = TestSigner::from_seed(40);
    let device = TestSigner::from_seed(169);
    let mut state = FakeState::default();
    seed_unlock_flow(&mut state);
    let store = store(state);
    let service = unlock_service(store.clone());
    let request = unlock_request(&identity, &device, 1, Uuid::from_u128(0x9001));
    block_on(service.unlock_complete(SENDER, request, now())).expect("first recovery");

    let epochs = block_on(store.epoch_records(SENDER)).expect("epochs");
    let created = epochs
        .iter()
        .find(|epoch| epoch.key_epoch_id == SENDER_EPOCH)
        .expect("identity row created");
    assert_eq!(
        created.ed25519_public_key_base64_url,
        identity.ed_public_b64()
    );
    let account = block_on(store.account_state(SENDER))
        .expect("state")
        .expect("row");
    assert_eq!(account.state, "Active", "recovering -> active");
    store.with(|state| {
        assert!(
            state
                .unlock_challenges
                .get(&Uuid::from_u128(0x5002))
                .expect("challenge")
                .is_used,
            "the challenge is consumed with the unlock"
        );
    });
}

#[test]
fn unlock_complete_repeat_is_idempotent_and_conflicting_identity_is_rejected() {
    let identity = TestSigner::from_seed(41);
    let device = TestSigner::from_seed(170);
    let mut state = FakeState::default();
    seed_unlock_flow(&mut state);
    let store = store(state);
    let service = unlock_service(store.clone());
    let request = unlock_request(&identity, &device, 1, Uuid::from_u128(0x9002));
    block_on(service.unlock_complete(SENDER, request.clone(), now())).expect("first");
    block_on(service.unlock_complete(SENDER, request, now())).expect("replay");

    let other = TestSigner::from_seed(171);
    let conflicting = unlock_request(&other, &device, 2, Uuid::from_u128(0x9003));
    expect_code(
        block_on(service.unlock_complete(SENDER, conflicting, now())),
        FscpV2ErrorCode::KeyBackupIdentityConflict,
    );
}

#[test]
fn unlock_complete_replay_requires_the_identical_key_backup_bytes() {
    let identity = TestSigner::from_seed(41);
    let device = TestSigner::from_seed(170);
    let mut state = FakeState::default();
    seed_unlock_flow(&mut state);
    let store = store(state);
    let service = unlock_service(store.clone());
    let request = unlock_request(&identity, &device, 1, Uuid::from_u128(0x9100));
    block_on(service.unlock_complete(SENDER, request.clone(), now())).expect("first");
    let stored_after_first = store.with(|state| {
        state
            .key_backups
            .get(&SENDER)
            .expect("stored backup")
            .record_canonical_json
            .clone()
    });

    // Same idempotency key, same signed §10.3 payload and valid signatures, but the
    // outer ciphertext bytes changed: this is not an exact replay (U3-005).
    let mut changed_ciphertext = request.clone();
    changed_ciphertext.key_backup.ciphertext_base64_url = encode_base64url_v2(b"other-ciphertext");
    expect_code(
        block_on(service.unlock_complete(SENDER, changed_ciphertext, now())),
        FscpV2ErrorCode::KeyBackupRevisionConflict,
    );

    // Same for AEAD metadata outside the signed payload.
    let mut changed_nonce = request.clone();
    changed_nonce.key_backup.aead.nonce_base64_url = encode_base64url_v2(&[0x78; 24]);
    expect_code(
        block_on(service.unlock_complete(SENDER, changed_nonce, now())),
        FscpV2ErrorCode::KeyBackupRevisionConflict,
    );

    // The stored backup is untouched and the identical body still replays as a no-op.
    store.with(|state| {
        assert_eq!(
            state
                .key_backups
                .get(&SENDER)
                .expect("stored backup")
                .record_canonical_json,
            stored_after_first,
        );
    });
    block_on(service.unlock_complete(SENDER, request, now())).expect("identical replay");
}

#[test]
fn expired_idempotency_record_is_not_a_replay() {
    let identity = TestSigner::from_seed(41);
    let device = TestSigner::from_seed(170);

    // Learn the real body hash of one unlock request, then seed that exact
    // record already expired in a fresh state: replaying the request must not
    // be swallowed as a no-op (U3-005-R1).
    let mut seed_state = FakeState::default();
    seed_unlock_flow(&mut seed_state);
    let seed_store = store(seed_state);
    let seed_service = unlock_service(seed_store.clone());
    let key = Uuid::from_u128(0x9200);
    let request = unlock_request(&identity, &device, 1, key);
    block_on(seed_service.unlock_complete(SENDER, request.clone(), now())).expect("seed unlock");
    let recorded_hash = seed_store.with(|state| {
        state
            .idempotency
            .get(&key)
            .expect("recorded idempotency row")
            .body_hash
            .clone()
    });

    let mut expired_same_hash = FakeState::default();
    seed_unlock_flow(&mut expired_same_hash);
    expired_same_hash.idempotency.insert(
        key,
        FakeIdempotencyRecord {
            user_uuid: SENDER,
            operation: UNLOCK_V2_IDEMPOTENCY_SCOPE.to_string(),
            body_hash: recorded_hash.clone(),
            expires_at: now() - time::Duration::minutes(1),
        },
    );
    let store_same = store(expired_same_hash);
    let service_same = unlock_service(store_same.clone());
    block_on(service_same.unlock_complete(SENDER, request.clone(), now()))
        .expect("expired record with the same hash is not a replay");
    store_same.with(|state| {
        assert!(
            state.key_backups.contains_key(&SENDER),
            "expired record must not suppress the backup write"
        );
        assert_eq!(
            state.accounts.get(&SENDER).map(|row| row.state.as_str()),
            Some("Active"),
        );
        let refreshed = state.idempotency.get(&key).expect("fresh record");
        assert_eq!(refreshed.body_hash, recorded_hash);
        assert!(refreshed.expires_at > now(), "fresh record gets a new TTL");
    });

    // An expired record with a different hash is not a conflict either.
    let mut expired_other_hash = FakeState::default();
    seed_unlock_flow(&mut expired_other_hash);
    let other_key = Uuid::from_u128(0x9201);
    expired_other_hash.idempotency.insert(
        other_key,
        FakeIdempotencyRecord {
            user_uuid: SENDER,
            operation: UNLOCK_V2_IDEMPOTENCY_SCOPE.to_string(),
            body_hash: "0".repeat(64),
            expires_at: now() - time::Duration::minutes(1),
        },
    );
    let store_other = store(expired_other_hash);
    let service_other = unlock_service(store_other.clone());
    let other_request = unlock_request(&identity, &device, 1, other_key);
    block_on(service_other.unlock_complete(SENDER, other_request, now()))
        .expect("expired record with another hash is not a conflict");
    store_other.with(|state| {
        assert!(state.key_backups.contains_key(&SENDER), "backup written");
        assert_eq!(
            state.accounts.get(&SENDER).map(|row| row.state.as_str()),
            Some("Active"),
        );
    });
}

#[test]
fn unlock_complete_is_rejected_outside_recovering() {
    let identity = TestSigner::from_seed(44);
    let device = TestSigner::from_seed(174);
    for (state_name, freeze) in [
        ("Active", false),
        ("Locked", false),
        ("ActiveNewEpoch", false),
        ("Rotating", false),
        ("Frozen", true),
    ] {
        let mut state = FakeState::default();
        seed_unlock_flow(&mut state);
        state.accounts.insert(
            SENDER,
            FscpV2AccountState {
                state: state_name.into(),
                freeze,
            },
        );
        let store = store(state);
        let service = unlock_service(store.clone());
        let request = unlock_request(&identity, &device, 1, Uuid::from_u128(0x9010));
        expect_status(
            block_on(service.unlock_complete(SENDER, request, now())),
            403,
        );
        store.with(|state| {
            assert!(
                state.key_backups.is_empty(),
                "{state_name}: no backup write"
            );
            assert!(state.epochs.is_empty(), "{state_name}: no identity write");
        });
    }

    // No FSM row (`not_initialized`) is refused too: init is `POST epochs` (D32).
    let mut state = FakeState::default();
    seed_unlock_flow(&mut state);
    state.accounts.clear();
    let store = store(state);
    let service = unlock_service(store);
    let request = unlock_request(&identity, &device, 1, Uuid::from_u128(0x9011));
    expect_status(
        block_on(service.unlock_complete(SENDER, request, now())),
        403,
    );
}

#[test]
fn unlock_complete_requires_a_proof_token() {
    let identity = TestSigner::from_seed(45);
    let device = TestSigner::from_seed(175);
    let mut state = FakeState::default();
    seed_unlock_flow(&mut state);
    let store = store(state);
    let service = unlock_service(store.clone());

    let mut request = unlock_request(&identity, &device, 1, Uuid::from_u128(0x9020));
    request.recovery_unlock_token = None;
    request.trusted_device_approval_token = None;
    expect_legacy_code(
        block_on(service.unlock_complete(SENDER, request, now())),
        "messaging.e2e.unlock_complete.proof_token_invalid",
        403,
    );

    let mut tampered = unlock_request(&identity, &device, 2, Uuid::from_u128(0x9021));
    tampered.recovery_unlock_token = Some("fet1.bad.token".into());
    expect_legacy_code(
        block_on(service.unlock_complete(SENDER, tampered, now())),
        "messaging.e2e.unlock_complete.proof_token_invalid",
        403,
    );
    store.with(|state| assert!(state.key_backups.is_empty(), "no proof, no write"));
}

#[test]
fn recovery_token_for_another_recovery_key_is_rejected() {
    let identity = TestSigner::from_seed(45);
    let device = TestSigner::from_seed(175);
    let mut state = FakeState::default();
    seed_unlock_flow(&mut state);
    // The stored recovery record rotated to another key after the token was
    // issued for `0x6001`; the old proof must not unlock the rotated backup.
    state
        .recovery_backups
        .get_mut(&SENDER)
        .expect("seeded recovery backup")
        .recovery_key_id = Uuid::from_u128(0x6002);
    let store = store(state);
    let service = unlock_service(store.clone());
    let request = unlock_request(&identity, &device, 1, Uuid::from_u128(0x9022));
    expect_status(
        block_on(service.unlock_complete(SENDER, request, now())),
        403,
    );
    store.with(|state| {
        assert!(
            state.key_backups.is_empty(),
            "scope mismatch writes no backup"
        );
        assert!(state.epochs.is_empty(), "scope mismatch creates no epoch");
    });
}

#[test]
fn recovery_token_for_another_primary_epoch_is_rejected() {
    let identity = TestSigner::from_seed(45);
    let device = TestSigner::from_seed(175);
    let mut state = FakeState::default();
    seed_unlock_flow(&mut state);
    // The recovery key id still matches, but the stored recovery backup
    // belongs to another primary epoch than the backup being unlocked.
    state
        .recovery_backups
        .get_mut(&SENDER)
        .expect("seeded recovery backup")
        .primary_key_epoch_id = RECEIVER_EPOCH;
    let store = store(state);
    let service = unlock_service(store.clone());
    let request = unlock_request(&identity, &device, 1, Uuid::from_u128(0x9023));
    expect_status(
        block_on(service.unlock_complete(SENDER, request, now())),
        403,
    );
    store.with(|state| {
        assert!(
            state.key_backups.is_empty(),
            "epoch mismatch writes no backup"
        );
        assert!(state.epochs.is_empty(), "epoch mismatch creates no epoch");
    });
}

#[test]
fn recovery_token_without_a_stored_recovery_backup_is_rejected() {
    let identity = TestSigner::from_seed(45);
    let device = TestSigner::from_seed(175);
    let mut state = FakeState::default();
    seed_unlock_flow(&mut state);
    state.recovery_backups.clear();
    let store = store(state);
    let service = unlock_service(store.clone());
    let request = unlock_request(&identity, &device, 1, Uuid::from_u128(0x9024));
    expect_legacy_code(
        block_on(service.unlock_complete(SENDER, request, now())),
        "messaging.e2e.unlock_complete.proof_token_invalid",
        403,
    );
    store.with(|state| assert!(state.key_backups.is_empty(), "no backup write"));
}

#[test]
fn unlock_complete_rejects_missing_expired_used_or_foreign_challenge() {
    let identity = TestSigner::from_seed(46);
    let device = TestSigner::from_seed(176);
    let expected = "messaging.e2e.unlock_complete.challenge_expired_or_used";

    // No challenge row at all.
    let mut state = FakeState::default();
    state.accounts.insert(SENDER, recovering_state());
    seed_recovery_unlock_backup(&mut state);
    let missing_store = store(state);
    let service = unlock_service(missing_store);
    let request = unlock_request(&identity, &device, 1, Uuid::from_u128(0x9030));
    expect_legacy_code(
        block_on(service.unlock_complete(SENDER, request, now())),
        expected,
        400,
    );

    for (label, expires, is_used, reset_request_id) in [
        (
            "expired",
            now() - time::Duration::minutes(1),
            false,
            Uuid::from_u128(0x5001),
        ),
        (
            "used",
            now() + time::Duration::minutes(15),
            true,
            Uuid::from_u128(0x5001),
        ),
        (
            "foreign resetRequestId",
            now() + time::Duration::minutes(15),
            false,
            Uuid::from_u128(0x7777),
        ),
    ] {
        let mut state = FakeState::default();
        state.accounts.insert(SENDER, recovering_state());
        seed_recovery_unlock_backup(&mut state);
        state.unlock_challenges.insert(
            Uuid::from_u128(0x5002),
            FakeUnlockChallenge {
                user_uuid: SENDER,
                reset_request_id,
                expires_at: expires,
                is_used,
            },
        );
        let flow_store = store(state);
        let service = unlock_service(flow_store.clone());
        let request = unlock_request(&identity, &device, 1, Uuid::from_u128(0x9031));
        expect_legacy_code(
            block_on(service.unlock_complete(SENDER, request, now())),
            expected,
            400,
        );
        flow_store.with(|state| assert!(state.key_backups.is_empty(), "{label}: no write"));
    }
}

#[test]
fn unlock_complete_rejects_unchanged_epoch_set_hash() {
    let identity = TestSigner::from_seed(47);
    let device = TestSigner::from_seed(177);
    let mut state = FakeState::default();
    seed_unlock_flow(&mut state);
    state.key_backups.insert(
        SENDER,
        FscpV2StoredKeyBackup {
            primary_key_epoch_id: SENDER_EPOCH,
            backup_key_id: Uuid::from_u128(0x1111),
            backup_revision: 1,
            epoch_set_revision: 1,
            epoch_set_hash_base64_url: hash32(0x31),
            record_canonical_json: "{}".into(),
        },
    );
    let store = store(state);
    let service = unlock_service(store.clone());
    let request = unlock_request(&identity, &device, 2, Uuid::from_u128(0x9040));
    expect_legacy_code(
        block_on(service.unlock_complete(SENDER, request, now())),
        "messaging.e2e.unlock_complete.epoch_set_hash_unchanged",
        409,
    );
    store.with(|state| {
        assert_eq!(
            state
                .key_backups
                .get(&SENDER)
                .expect("stored backup")
                .backup_revision,
            1,
            "rejected unlock does not overwrite the stored backup"
        );
    });
}

#[test]
fn key_backup_put_is_rejected_in_recovering_state() {
    let identity = TestSigner::from_seed(51);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, recovering_state());
    let store = store(state);
    let service = backup_service(store.clone());
    let entries = vec![identity_entry(SENDER_EPOCH, &identity)];
    let hash = manifest_hash(SENDER_EPOCH, &entries);
    let request = PutKeyBackupV2RequestDto {
        key_backup: key_backup(SENDER_EPOCH, 1, 1, &hash),
        epoch_set_manifest: manifest(SENDER_EPOCH, 1, &entries),
    };
    expect_status(
        block_on(service.put_key_backup(SENDER, request, now())),
        403,
    );
    store.with(|state| assert!(state.key_backups.is_empty(), "no backup write"));
}

#[test]
fn unlock_complete_tampered_signature_is_rejected() {
    let identity = TestSigner::from_seed(42);
    let device = TestSigner::from_seed(172);
    let store = store(FakeState::default());
    let service = unlock_service(store);
    let mut request = unlock_request(&identity, &device, 1, Uuid::from_u128(0x9004));
    request.key_backup.backup_revision = 5;
    match block_on(service.unlock_complete(SENDER, request, now())) {
        Err(reject) => {
            assert_eq!(
                reject.code_str(),
                Some("messaging.e2e.unlock_complete.signature_invalid"),
                "{reject:?}"
            );
        }
        Ok(value) => panic!("ожидался отказ, получено {value:?}"),
    }
}

#[test]
fn unlock_complete_set_sync_precedes_the_primary_cross_check() {
    let identity = TestSigner::from_seed(43);
    let device = TestSigner::from_seed(173);
    let store = store(FakeState::default());
    let service = unlock_service(store);
    let mut request = unlock_request(&identity, &device, 1, Uuid::from_u128(0x9005));
    // Наборы recoveredKeyEpochIds/identity/signatures разошлись → §10.3 требует
    // синхронности до outer-проверок.
    request.recovered_key_epoch_ids = vec![RECEIVER_EPOCH];
    expect_code(
        block_on(service.unlock_complete(SENDER, request, now())),
        FscpV2ErrorCode::KeyBackupManifestMismatch,
    );
}

// ── B2: recovery backup без primary epoch (§10.2/D33) ───────────────────────

#[test]
fn b2_recovery_backup_get_without_a_primary_epoch_serves_the_stored_record() {
    let recovery_key = Uuid::from_u128(0xdeed_0001);
    let body = recovery_backup_body(recovery_key, 1, 4);
    let mut state = FakeState::default();
    state.accounts.insert(
        SENDER,
        FscpV2AccountState {
            state: "Recovering".into(),
            freeze: false,
        },
    );
    // First recovery после reset: epoch-строк ещё нет, но record уже загружен.
    state.recovery_backups.insert(
        SENDER,
        FscpV2StoredRecoveryBackup {
            primary_key_epoch_id: SENDER_EPOCH,
            recovery_key_id: recovery_key,
            recovery_revision: 1,
            epoch_set_revision: 1,
            epoch_set_hash_base64_url: hash32(0x12),
            record_canonical_json: serde_json::to_string(&body).expect("recovery json"),
            used_at: None,
            updated_at: now(),
        },
    );
    let service = backup_service(store(state));

    let fetched =
        block_on(service.get_recovery_backup(SENDER, recovery_key)).expect("get without primary");
    assert_eq!(fetched.watermark.primary_key_epoch_id, SENDER_EPOCH);
    assert_eq!(fetched.watermark.last_backup_revision, 0);
    assert_eq!(fetched.watermark.last_recovery_revision, 0);
    assert_eq!(fetched.recovery_backup.recovery_revision, 1);
    assert_eq!(fetched.recovery_backup.recovery_key_id, recovery_key);
}

// ── B1: FSM аккаунта в той же транзакции (§3.5–§3.7; `e2e_security.md` FSM) ──

fn epoch_write_fixture(epoch: Uuid, transition: Option<FscpV2StateTransition>) -> FscpV2EpochWrite {
    FscpV2EpochWrite {
        user_uuid: SENDER,
        new_key_epoch_id: epoch,
        new_identity: FscpV2EpochIdentityWrite {
            key_epoch_id: epoch,
            status: EpochStatusV2::Active,
            ed25519_public_key_base64_url: hash32(0x61),
            ml_dsa65_public_key_base64_url: hash32(0x62),
        },
        previous_primary: None,
        backup: FscpV2KeyBackupWrite {
            user_uuid: SENDER,
            primary_key_epoch_id: epoch,
            backup_key_id: Uuid::from_u128(0xbacc_0001),
            backup_revision: 1,
            epoch_set_revision: 1,
            epoch_set_hash_base64_url: hash32(0x63),
            record_canonical_json: "{}".into(),
            identities: Vec::new(),
            now: now(),
        },
        genesis_device: FscpV2GenesisDevice {
            device_uuid: GENESIS_DEVICE,
            device_key_id: Uuid::from_u128(0x6400),
            bundle_canonical_json: "{}".into(),
            bundle_revision: 1,
        },
        state_transition: transition,
        idempotency_key: Uuid::from_u128(0x9501),
        idempotency_body_hash: hex::encode([0xaa_u8; 32]),
        now: now(),
    }
}

fn unlock_write_fixture(transition: Option<FscpV2StateTransition>) -> FscpV2UnlockWrite {
    FscpV2UnlockWrite {
        user_uuid: SENDER,
        challenge_id: Uuid::from_u128(0x5002),
        reset_request_id: Uuid::from_u128(0x5001),
        backup: FscpV2KeyBackupWrite {
            user_uuid: SENDER,
            primary_key_epoch_id: SENDER_EPOCH,
            backup_key_id: Uuid::from_u128(0xbacc_0002),
            backup_revision: 1,
            epoch_set_revision: 1,
            epoch_set_hash_base64_url: hash32(0x64),
            record_canonical_json: "{}".into(),
            identities: Vec::new(),
            now: now(),
        },
        identities: vec![FscpV2EpochIdentityWrite {
            key_epoch_id: SENDER_EPOCH,
            status: EpochStatusV2::Active,
            ed25519_public_key_base64_url: hash32(0x65),
            ml_dsa65_public_key_base64_url: hash32(0x66),
        }],
        state_transition: transition,
        idempotency_key: Uuid::from_u128(0x9502),
        idempotency_body_hash: hex::encode([0xbb_u8; 32]),
        now: now(),
    }
}

#[test]
fn b1_epoch_state_cas_mismatch_writes_no_epoch_and_no_backup() {
    let mut state = FakeState::default();
    state.accounts.insert(SENDER, active_state());
    let store = store(state);
    let epoch = Uuid::from_u128(0xbbbb_0000_0000_0010);

    let outcome = block_on(store.create_epoch(epoch_write_fixture(
        epoch,
        Some(FscpV2StateTransition {
            from: Some("Locked".into()),
            to: "ActiveNewEpoch",
        }),
    )))
    .expect("store");

    assert!(matches!(outcome, FscpV2EpochWriteOutcome::NotAllowed));
    store.with(|state| {
        assert!(state.epochs.is_empty(), "CAS miss leaves no epoch row");
        assert!(state.key_backups.is_empty(), "CAS miss leaves no backup");
        assert_eq!(
            state.accounts.get(&SENDER).expect("state row").state,
            "Active"
        );
    });
}

#[test]
fn b1_unlock_state_cas_mismatch_writes_no_backup() {
    let mut state = FakeState::default();
    state.accounts.insert(SENDER, active_state());
    let store = store(state);

    let outcome = block_on(store.unlock_complete(unlock_write_fixture(Some(
        FscpV2StateTransition {
            from: Some("Recovering".into()),
            to: "Active",
        },
    ))))
    .expect("store");

    assert!(matches!(outcome, FscpV2UnlockWriteOutcome::StateConflict));
    store.with(|state| {
        assert!(state.epochs.is_empty(), "CAS miss leaves no identity row");
        assert!(state.key_backups.is_empty(), "CAS miss leaves no backup");
        assert_eq!(
            state.accounts.get(&SENDER).expect("state row").state,
            "Active"
        );
    });
}

#[test]
fn b1_init_not_initialized_to_active_unlocks_bundle_approve_and_key_backup() {
    let identity = TestSigner::from_seed(48);
    let genesis = TestSigner::from_seed(181);
    let new_device = TestSigner::from_seed(182);
    let store = store(FakeState::default());
    let epoch = Uuid::from_u128(0xbbbb_0000_0000_0001);
    let epochs = epoch_service(store.clone(), SENDER, false);
    block_on(epochs.create_epoch(
        SENDER,
        epoch_request(&identity, &genesis, epoch, Uuid::from_u128(0x9401)),
        now(),
    ))
    .expect("init");

    let account = block_on(store.account_state(SENDER))
        .expect("state")
        .expect("row");
    assert_eq!(
        account.state, "Active",
        "init: not_initialized -> active (D32)"
    );

    let devices = device_service(store.clone());
    let pending = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: epoch,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x6666),
        device_signer: &new_device,
        identity: None,
        pre_key_ids: Vec::new(),
    });
    block_on(devices.put_bundle(SENDER, epoch, NEW_DEVICE, pending, now()))
        .expect("pending bundle");

    let approve = approve_request(&genesis, GENESIS_DEVICE, &new_device, NEW_DEVICE, epoch);
    block_on(devices.approve(SENDER, epoch, NEW_DEVICE, approve, now())).expect("approve");

    let active = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: epoch,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x6666),
        device_signer: &new_device,
        identity: Some(&identity),
        pre_key_ids: Vec::new(),
    });
    block_on(devices.put_bundle(SENDER, epoch, NEW_DEVICE, active, now())).expect("active bundle");

    let entries = vec![identity_entry(epoch, &identity)];
    let backup = backup_service(store.clone());
    let request = PutKeyBackupV2RequestDto {
        key_backup: key_backup(epoch, 2, 1, &manifest_hash(epoch, &entries)),
        epoch_set_manifest: manifest(epoch, 1, &entries),
    };
    block_on(backup.put_key_backup(SENDER, request, now())).expect("key backup after init");

    let stored = block_on(backup.get_key_backup(SENDER)).expect("get key backup");
    assert_eq!(stored.key_backup.backup_revision, 2);
    assert_eq!(stored.watermark.last_backup_revision, 2);
}

#[test]
fn b1_rotation_locked_to_active_new_epoch_allows_device_and_backup_writes() {
    let old_identity = TestSigner::from_seed(49);
    let new_identity = TestSigner::from_seed(50);
    let genesis = TestSigner::from_seed(183);
    let new_device = TestSigner::from_seed(184);
    let mut state = FakeState::default();
    seed_primary(&mut state, &old_identity);
    state.accounts.insert(
        SENDER,
        FscpV2AccountState {
            state: "Locked".into(),
            freeze: false,
        },
    );
    let store = store(state);
    let epoch = Uuid::from_u128(0xbbbb_0000_0000_0002);
    let epochs = epoch_service(store.clone(), SENDER, false);
    let mut request = epoch_request(&new_identity, &genesis, epoch, Uuid::from_u128(0x9402));
    request.account_recovery_session_id = Some(Uuid::from_u128(0x5151));
    block_on(epochs.create_epoch(SENDER, request, now())).expect("rotation");

    let account = block_on(store.account_state(SENDER))
        .expect("state")
        .expect("row");
    assert_eq!(
        account.state, "ActiveNewEpoch",
        "rotation: locked -> active_new_epoch (D41)"
    );

    let devices = device_service(store.clone());
    let pending = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: epoch,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x6767),
        device_signer: &new_device,
        identity: None,
        pre_key_ids: Vec::new(),
    });
    block_on(devices.put_bundle(SENDER, epoch, NEW_DEVICE, pending, now()))
        .expect("pending in the new epoch");

    let entries = vec![
        (
            SENDER_EPOCH,
            EpochStatusV2::Locked,
            old_identity.ed_public_b64(),
            old_identity.ml_public_b64(),
        ),
        identity_entry(epoch, &new_identity),
    ];
    let request = PutKeyBackupV2RequestDto {
        key_backup: key_backup(epoch, 2, 2, &manifest_hash(epoch, &entries)),
        epoch_set_manifest: manifest(epoch, 2, &entries),
    };
    let backup = backup_service(store.clone());
    block_on(backup.put_key_backup(SENDER, request, now())).expect("key backup after rotation");

    let stored = block_on(backup.get_key_backup(SENDER)).expect("get key backup");
    assert_eq!(stored.key_backup.primary_key_epoch_id, epoch);
    assert_eq!(stored.watermark.last_backup_revision, 2);
}

// ── M1: active→active не меняет §3.2 security-поля (D54) ───────────────────

#[test]
fn m1_active_bundle_cannot_change_signing_keys_without_a_new_device() {
    let identity = TestSigner::from_seed(51);
    let device = TestSigner::from_seed(185);
    let replacement = TestSigner::from_seed(186);
    let other_identity = TestSigner::from_seed(187);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, active_state());
    let stored_bundle = device_bundle(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: SENDER_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x5555),
        device_signer: &device,
        identity: Some(&identity),
        pre_key_ids: Vec::new(),
    });
    state.records.push(record(
        SENDER,
        SENDER_EPOCH,
        SENDER_DEVICE,
        SENDER_DEVICE_KEY_ID,
        DeviceKeyStatusV2::Active,
        1,
        stored_bundle,
    ));
    let store = store(state);
    let service = device_service(store.clone());

    // Новые signing keys, тот же deviceUuid, revision + 1, без approve → 400.
    let rotated = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: SENDER_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 2,
        signed_pre_key_id: Uuid::from_u128(0x5555),
        device_signer: &replacement,
        identity: Some(&identity),
        pre_key_ids: Vec::new(),
    });
    expect_status(
        block_on(service.put_bundle(SENDER, SENDER_EPOCH, SENDER_DEVICE, rotated, now())),
        400,
    );

    // Account identity (обе половины) тоже не меняется без новой epoch/device.
    let rebound = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: SENDER_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 2,
        signed_pre_key_id: Uuid::from_u128(0x5555),
        device_signer: &device,
        identity: Some(&other_identity),
        pre_key_ids: Vec::new(),
    });
    expect_code(
        block_on(service.put_bundle(SENDER, SENDER_EPOCH, SENDER_DEVICE, rebound, now())),
        FscpV2ErrorCode::KeyBackupIdentityConflict,
    );

    let records = block_on(store.device_records(SENDER, SENDER_DEVICE)).expect("records");
    assert_eq!(
        records[0].bundle_revision, 1,
        "a key change without a new device/approve is never stored"
    );
}

// ── m5: неизменный epochSetRevision ⇒ неизменный epochSetHash (§10.3) ──────

#[test]
fn m5_same_epoch_set_revision_must_keep_the_same_hash() {
    let identity = TestSigner::from_seed(52);
    let extra = TestSigner::from_seed(188);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, active_state());
    let service = backup_service(store(state));

    let entries = vec![identity_entry(SENDER_EPOCH, &identity)];
    let request = PutKeyBackupV2RequestDto {
        key_backup: key_backup(SENDER_EPOCH, 1, 1, &manifest_hash(SENDER_EPOCH, &entries)),
        epoch_set_manifest: manifest(SENDER_EPOCH, 1, &entries),
    };
    block_on(service.put_key_backup(SENDER, request, now())).expect("first backup");

    // Тот же epochSetRevision, но другой epoch set: hash изменился без bump'а
    // revision — session-only merge не переписывает epoch set (§10.3).
    let other_epoch = Uuid::from_u128(0xcccc_0000_0000_0010);
    let mut grew = entries.clone();
    grew.push(identity_entry(other_epoch, &extra));
    let request = PutKeyBackupV2RequestDto {
        key_backup: key_backup(SENDER_EPOCH, 2, 1, &manifest_hash(SENDER_EPOCH, &grew)),
        epoch_set_manifest: manifest(SENDER_EPOCH, 1, &grew),
    };
    expect_code(
        block_on(service.put_key_backup(SENDER, request, now())),
        FscpV2ErrorCode::KeyBackupManifestMismatch,
    );
}

// ── D2D limits (D61/D65) ────────────────────────────────────────────────────

#[test]
fn d2d_envelope_above_the_four_mib_cap_is_too_large() {
    let source = TestSigner::from_seed(53);
    let target = TestSigner::from_seed(189);
    let store = store(d2d_state(&source, &target));
    let service = d2d_service(store);
    let mut envelope = d2d_envelope(&source, RECEIVER_DEVICE_KEY_ID, RECEIVER_EPOCH, 1);
    // Outer canonical envelope ≤ 4 MiB проверяется сервером до подписи/registry;
    // per-epoch plaintext ≤ 2 MiB — client-side (сервер ciphertext не видит).
    envelope["ciphertextBase64Url"] = json!(encode_base64url_v2(&vec![0x05_u8; 4 * 1024 * 1024]));
    expect_code(
        block_on(service.post_envelope(
            SENDER,
            RECEIVER_EPOCH,
            RECEIVER_DEVICE,
            PostDeviceRecoveryEnvelopeRequestDto {
                envelope,
                trusted_device_approval_token: None,
            },
        )),
        FscpV2ErrorCode::DevicesRecoverKeyEnvelopeTooLarge,
    );
}

// ── G1: approve record read (pending-target D2D) ───────────────────────────

fn approved_new_device(
    identity_seed: u8,
    approver_seed: u8,
    device_seed: u8,
) -> (
    Arc<FakeStore>,
    FscpV2DeviceService,
    ApproveDeviceV2RequestDto,
) {
    let identity = TestSigner::from_seed(identity_seed);
    let approver = TestSigner::from_seed(approver_seed);
    let new_device = TestSigner::from_seed(device_seed);
    let mut state = FakeState::default();
    seed_primary(&mut state, &identity);
    state.accounts.insert(SENDER, active_state());
    seed_active_device(&mut state, SENDER_EPOCH, &approver, &identity);
    let store = store(state);
    let service = device_service(store.clone());

    let pending = bundle_dto(&BundleSpec {
        user_uuid: SENDER,
        device_uuid: NEW_DEVICE,
        key_epoch_id: SENDER_EPOCH,
        bundle_revision: 1,
        signed_pre_key_id: Uuid::from_u128(0x6969),
        device_signer: &new_device,
        identity: None,
        pre_key_ids: Vec::new(),
    });
    block_on(service.put_bundle(SENDER, SENDER_EPOCH, NEW_DEVICE, pending, now())).expect("enroll");

    let approve = approve_request(
        &approver,
        SENDER_DEVICE,
        &new_device,
        NEW_DEVICE,
        SENDER_EPOCH,
    );
    block_on(service.approve(SENDER, SENDER_EPOCH, NEW_DEVICE, approve.clone(), now()))
        .expect("approve");
    (store, service, approve)
}

#[test]
fn g1_approval_record_roundtrips_to_the_client_shape() {
    let new_device = TestSigner::from_seed(193);
    let (_store, service, approve) = approved_new_device(62, 192, 193);

    let dto = block_on(service.get_approval(SENDER, NEW_DEVICE)).expect("get approval");
    assert_eq!(dto.approving_device_uuid, SENDER_DEVICE);
    assert_eq!(
        dto.new_device_key_id,
        device_key_id_v2(&SENDER, &NEW_DEVICE, &SENDER_EPOCH)
    );
    assert_eq!(
        dto.new_device_signing_ed25519_public_key_base64_url,
        new_device.ed_public_b64()
    );
    assert_eq!(
        dto.new_device_signing_ml_dsa65_public_key_base64_url,
        new_device.ml_public_b64()
    );
    assert_eq!(
        dto.approval_signature_base64_url,
        approve.approval_signature_base64_url
    );
    assert_eq!(
        dto.approval_ml_dsa65_signature_base64_url,
        approve.approval_ml_dsa65_signature_base64_url
    );
    assert_eq!(
        dto.approved_at,
        format_utc_millis(now()).expect("approvedAt format"),
        "approved_at comes from the approve transaction time"
    );

    // Exact body shape for the client adapter (key order is irrelevant).
    let json = serde_json::to_value(&dto).expect("approval json");
    let mut keys: Vec<&str> = json
        .as_object()
        .expect("approval object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "approvalMlDsa65SignatureBase64Url",
            "approvalSignatureBase64Url",
            "approvedAt",
            "approvingDeviceUuid",
            "newDeviceKeyId",
            "newDeviceSigningEd25519PublicKeyBase64Url",
            "newDeviceSigningMlDsa65PublicKeyBase64Url",
        ]
    );

    // POST approve stays idempotent and does not rewrite the record.
    block_on(service.approve(SENDER, SENDER_EPOCH, NEW_DEVICE, approve, now())).expect("replay");
    let replayed = block_on(service.get_approval(SENDER, NEW_DEVICE)).expect("get after replay");
    assert_eq!(
        serde_json::to_value(&replayed).expect("replayed json"),
        json,
        "approve replay keeps the first durable record"
    );
}

#[test]
fn g1_approval_read_is_scoped_to_the_account_owner() {
    let (_store, service, _approve) = approved_new_device(63, 194, 195);

    let foreign = Uuid::from_u128(0xdead_0100);
    match block_on(service.get_approval(foreign, NEW_DEVICE)) {
        Err(reject) => {
            assert_eq!(reject.status(), 404, "{reject:?}");
            assert_eq!(
                reject.code_str(),
                Some("messaging.e2e.devices.approval_not_found")
            );
        }
        Ok(value) => panic!("expected 404, got {value:?}"),
    }

    // Known owner, unknown device: also 404 without a record.
    match block_on(service.get_approval(SENDER, Uuid::from_u128(0xdead_0101))) {
        Err(reject) => assert_eq!(reject.status(), 404, "{reject:?}"),
        Ok(value) => panic!("expected 404, got {value:?}"),
    }
}

#[test]
fn g1_approval_read_prefers_the_primary_epoch() {
    let mut state = FakeState::default();
    seed_primary(&mut state, &TestSigner::from_seed(64));
    let stale_epoch = Uuid::from_u128(0xbbbb_0000_0000_0100);
    seed_epoch(
        &mut state,
        SENDER,
        FscpV2EpochRecord {
            key_epoch_id: stale_epoch,
            status: EpochStatusV2::Locked,
            is_primary: false,
            ed25519_public_key_base64_url: hash32(0x73),
            ml_dsa65_public_key_base64_url: hash32(0x74),
            last_backup_revision: 0,
            last_recovery_revision: 0,
            updated_at: now(),
        },
    );
    let write = |epoch: Uuid,
                 device_key_id: Uuid,
                 signature_seed: u8,
                 approved_at: time::OffsetDateTime| FscpV2ApproveWrite {
        user_uuid: SENDER,
        key_epoch_id: epoch,
        device_uuid: NEW_DEVICE,
        device_key_id,
        approving_device_uuid: SENDER_DEVICE,
        new_device_signing_ed25519_public_key_base64_url: hash32(0x75),
        new_device_signing_ml_dsa65_public_key_base64_url: hash32(0x76),
        approval_signature_base64_url: hash32(signature_seed),
        approval_ml_dsa65_signature_base64_url: hash32(signature_seed + 1),
        now: approved_at,
    };
    // The locked-epoch record is newer, but the primary epoch wins (§3.7).
    state.approvals.insert(
        (SENDER, stale_epoch, NEW_DEVICE),
        write(
            stale_epoch,
            Uuid::from_u128(0x7501),
            0x77,
            now() + time::Duration::hours(1),
        ),
    );
    state.approvals.insert(
        (SENDER, SENDER_EPOCH, NEW_DEVICE),
        write(SENDER_EPOCH, Uuid::from_u128(0x7601), 0x79, now()),
    );
    let store = store(state);

    let approval = block_on(store.device_approval(SENDER, NEW_DEVICE))
        .expect("read")
        .expect("row");
    assert_eq!(approval.key_epoch_id, SENDER_EPOCH);
    assert_eq!(approval.device_key_id, Uuid::from_u128(0x7601));
}

// ── Pending devices never advertise automatic trust approval ───────────────

fn state_with_pending_devices(identity: &TestSigner, devices: &[Uuid]) -> FakeState {
    let mut state = FakeState::default();
    seed_primary(&mut state, identity);
    state.accounts.insert(SENDER, active_state());
    for device_uuid in devices {
        state.records.push(record(
            SENDER,
            SENDER_EPOCH,
            *device_uuid,
            device_key_id_v2(&SENDER, device_uuid, &SENDER_EPOCH),
            DeviceKeyStatusV2::Pending,
            1,
            json!({}),
        ));
    }
    state
}

#[test]
fn pending_devices_never_advertise_automatic_approval() {
    let identity = TestSigner::from_seed(28);
    let device = Uuid::from_u128(0x2801);
    let store = store(state_with_pending_devices(&identity, &[device]));
    let service = device_service(store);

    let listed = block_on(service.list_pending_devices(SENDER, SENDER_EPOCH, now()))
        .expect("pending devices");
    assert_eq!(listed.devices.len(), 1);
    assert_eq!(listed.devices[0].device_uuid, device);
    assert!(
        listed.auto_approve_device_uuids.is_empty(),
        "automatic trust approval is disabled"
    );
}

#[test]
fn history_backup_roundtrip_cas_and_validation() {
    let store = store(FakeState::default());
    let service = backup_service(store);
    expect_status(block_on(service.get_history_backup(SENDER)), 404);

    let record = history_record_for(SENDER, 1);
    block_on(service.put_history_backup(SENDER, record.clone(), now())).expect("put history");
    let got = block_on(service.get_history_backup(SENDER)).expect("get history");
    assert_eq!(got.history_backup, record);

    // Same revision is a CAS conflict; the next revision is accepted.
    expect_status(
        block_on(service.put_history_backup(SENDER, record.clone(), now())),
        409,
    );
    let mut next = record.clone();
    next.history_revision = 2;
    block_on(service.put_history_backup(SENDER, next.clone(), now())).expect("revision bump");

    // KDF outside the Argon2id baseline is rejected before any write.
    let mut weak_kdf = next.clone();
    weak_kdf.history_revision = 3;
    weak_kdf.kdf.memory_ki_b = 1024;
    expect_status(
        block_on(service.put_history_backup(SENDER, weak_kdf, now())),
        400,
    );
    let mut bad_version = next.clone();
    bad_version.history_revision = 3;
    bad_version.version = 1;
    expect_status(
        block_on(service.put_history_backup(SENDER, bad_version, now())),
        400,
    );
    let mut foreign_owner = next;
    foreign_owner.history_revision = 3;
    foreign_owner.user_uuid = RECEIVER;
    expect_status(
        block_on(service.put_history_backup(SENDER, foreign_owner, now())),
        403,
    );
}

#[test]
fn history_backup_is_gated_by_history_protection_and_device_trust() {
    let store = store(FakeState::default());
    let protected_untrusted = backup_service(store.clone()).with_device_protection(
        Some(Arc::new(StubDeviceApprovalPolicy { required: Ok(true) })),
        Some(Arc::new(StubTrustedDevices(false))),
    );
    let record = history_record_for(SENDER, 1);
    expect_status(
        block_on(protected_untrusted.put_history_backup_for_device(
            SENDER,
            record.clone(),
            now(),
            Some(NEW_DEVICE),
        )),
        403,
    );
    expect_status(
        block_on(protected_untrusted.get_history_backup_for_device(SENDER, Some(NEW_DEVICE))),
        403,
    );
    expect_status(
        block_on(protected_untrusted.get_history_backup_for_device(SENDER, None)),
        403,
    );

    let protected_trusted = backup_service(store.clone()).with_device_protection(
        Some(Arc::new(StubDeviceApprovalPolicy { required: Ok(true) })),
        Some(Arc::new(StubTrustedDevices(true))),
    );
    block_on(protected_trusted.put_history_backup_for_device(
        SENDER,
        record,
        now(),
        Some(SENDER_DEVICE),
    ))
    .expect("trusted device writes history");
    assert!(
        block_on(protected_trusted.get_history_backup_for_device(SENDER, Some(SENDER_DEVICE)))
            .is_ok()
    );

    let unprotected = backup_service(store).with_device_protection(
        Some(Arc::new(StubDeviceApprovalPolicy {
            required: Ok(false),
        })),
        Some(Arc::new(StubTrustedDevices(false))),
    );
    assert!(block_on(unprotected.get_history_backup(SENDER)).is_ok());
}

// ── Per-request device proof (§3.4) ────────────────────────────────────────

const PROOF_ACTIVE_DEVICE: Uuid = uuid::uuid!("0a0a0a0a-0a0a-4a0a-8a0a-0a0a0a0a0a0a");
const PROOF_PENDING_DEVICE: Uuid = uuid::uuid!("0b0b0b0b-0b0b-4b0b-8b0b-0b0b0b0b0b0b");

/// In-memory account with a primary v2 epoch and two registered devices
/// (one active, one pending) whose signing keys can produce real proofs.
pub(crate) struct ProofTestFixture {
    store: Arc<dyn FscpV2Store>,
    pub(crate) active_device_uuid: Uuid,
    pub(crate) pending_device_uuid: Uuid,
    active_signer: TestSigner,
    pending_signer: TestSigner,
}

impl ProofTestFixture {
    pub(crate) fn new(
        user_uuid: Uuid,
        key_epoch_id: Uuid,
        active_device_uuid: Uuid,
        pending_device_uuid: Uuid,
    ) -> Self {
        let identity = TestSigner::from_seed(201);
        let active_signer = TestSigner::from_seed(202);
        let pending_signer = TestSigner::from_seed(203);
        let mut state = FakeState::default();
        state.primaries.insert(user_uuid, key_epoch_id);
        seed_epoch(
            &mut state,
            user_uuid,
            FscpV2EpochRecord {
                key_epoch_id,
                status: EpochStatusV2::Active,
                is_primary: true,
                ed25519_public_key_base64_url: identity.ed_public_b64(),
                ml_dsa65_public_key_base64_url: identity.ml_public_b64(),
                last_backup_revision: 0,
                last_recovery_revision: 0,
                updated_at: now(),
            },
        );
        state.accounts.insert(
            user_uuid,
            FscpV2AccountState {
                state: "Active".into(),
                freeze: false,
            },
        );
        let signing_bundle = |signer: &TestSigner| {
            json!({
                "signingEd25519PublicKeyBase64Url": signer.ed_public_b64(),
                "signingMlDsa65PublicKeyBase64Url": signer.ml_public_b64(),
            })
        };
        state.records.push(record(
            user_uuid,
            key_epoch_id,
            active_device_uuid,
            device_key_id_v2(&user_uuid, &active_device_uuid, &key_epoch_id),
            DeviceKeyStatusV2::Active,
            1,
            signing_bundle(&active_signer),
        ));
        state.records.push(record(
            user_uuid,
            key_epoch_id,
            pending_device_uuid,
            device_key_id_v2(&user_uuid, &pending_device_uuid, &key_epoch_id),
            DeviceKeyStatusV2::Pending,
            1,
            signing_bundle(&pending_signer),
        ));
        Self {
            store: store(state),
            active_device_uuid,
            pending_device_uuid,
            active_signer,
            pending_signer,
        }
    }

    pub(crate) fn store(&self) -> Arc<dyn FscpV2Store> {
        self.store.clone()
    }

    /// Sign one `X-Flora-Device-Proof` header value for a registered fixture device.
    pub(crate) fn proof_header(
        &self,
        device_uuid: Uuid,
        method: &str,
        path_and_query: &str,
        timestamp_unix_seconds: i64,
        nonce_seed: u8,
    ) -> String {
        let signer = if device_uuid == self.active_device_uuid {
            &self.active_signer
        } else if device_uuid == self.pending_device_uuid {
            &self.pending_signer
        } else {
            panic!("proof fixture: unregistered device {device_uuid}");
        };
        let nonce = [nonce_seed; 16];
        let nonce_base64_url = encode_base64url_v2(&nonce);
        let preimage = device_request_proof_preimage_v2(&DeviceRequestProofFieldsV2 {
            method,
            path_and_query,
            timestamp_unix_seconds,
            nonce_base64_url: &nonce_base64_url,
        })
        .expect("proof preimage");
        let (ed25519, ml_dsa65) = hybrid_sign(signer, preimage.as_bytes());
        json!({
            "deviceUuid": device_uuid.to_string(),
            "timestampUnixSeconds": timestamp_unix_seconds,
            "nonceBase64Url": nonce_base64_url,
            "ed25519SignatureBase64Url": ed25519,
            "mlDsa65SignatureBase64Url": ml_dsa65,
        })
        .to_string()
    }
}

fn proof_service(fixture: &ProofTestFixture) -> FscpV2DeviceProofService {
    FscpV2DeviceProofService::new(fixture.store(), None, None)
}

#[test]
fn device_proof_verifies_active_and_pending_devices() {
    let fixture = ProofTestFixture::new(
        SENDER,
        SENDER_EPOCH,
        PROOF_ACTIVE_DEVICE,
        PROOF_PENDING_DEVICE,
    );
    let service = proof_service(&fixture);
    let timestamp = now().unix_timestamp();

    let path = format!(
        "/api/messaging/e2e/history-backup?deviceUuid={}",
        PROOF_ACTIVE_DEVICE
    );
    let header = fixture.proof_header(PROOF_ACTIVE_DEVICE, "GET", &path, timestamp, 1);
    assert_eq!(
        block_on(service.verify(SENDER, "GET", &path, &header, now())),
        Ok(VerifiedV2Device {
            user_uuid: SENDER,
            device_uuid: PROOF_ACTIVE_DEVICE,
        })
    );

    let consent_path = format!(
        "/api/messaging/e2e/epochs/{}/devices/{}/auto-approve-consent",
        SENDER_EPOCH, PROOF_PENDING_DEVICE
    );
    let header = fixture.proof_header(PROOF_PENDING_DEVICE, "POST", &consent_path, timestamp, 2);
    assert_eq!(
        block_on(service.verify(SENDER, "POST", &consent_path, &header, now())),
        Ok(VerifiedV2Device {
            user_uuid: SENDER,
            device_uuid: PROOF_PENDING_DEVICE,
        })
    );
}

#[test]
fn device_proof_refuses_replay_stale_wrong_path_and_unknown_device() {
    let fixture = ProofTestFixture::new(
        SENDER,
        SENDER_EPOCH,
        PROOF_ACTIVE_DEVICE,
        PROOF_PENDING_DEVICE,
    );
    let service = proof_service(&fixture);
    let timestamp = now().unix_timestamp();
    let path = "/api/messaging/e2e/key-backup";

    let header = fixture.proof_header(PROOF_ACTIVE_DEVICE, "GET", path, timestamp, 3);
    assert!(block_on(service.verify(SENDER, "GET", path, &header, now())).is_ok());
    assert_eq!(
        block_on(service.verify(SENDER, "GET", path, &header, now())),
        Err(DeviceProofReject::Replayed)
    );

    let stale = fixture.proof_header(PROOF_ACTIVE_DEVICE, "GET", path, timestamp - 301, 4);
    assert_eq!(
        block_on(service.verify(SENDER, "GET", path, &stale, now())),
        Err(DeviceProofReject::Stale)
    );

    let wrong_path = fixture.proof_header(
        PROOF_ACTIVE_DEVICE,
        "GET",
        "/api/messaging/e2e/history-backup",
        timestamp,
        5,
    );
    assert_eq!(
        block_on(service.verify(SENDER, "GET", path, &wrong_path, now())),
        Err(DeviceProofReject::SignatureInvalid)
    );

    let unknown_device = Uuid::from_u128(0xdead_beef);
    let nonce = encode_base64url_v2(&[6; 16]);
    let unknown = json!({
        "deviceUuid": unknown_device.to_string(),
        "timestampUnixSeconds": timestamp,
        "nonceBase64Url": nonce,
        "ed25519SignatureBase64Url": "ZWRpdA",
        "mlDsa65SignatureBase64Url": "bWxkc2E",
    })
    .to_string();
    assert_eq!(
        block_on(service.verify(SENDER, "GET", path, &unknown, now())),
        Err(DeviceProofReject::UnknownDevice)
    );
    assert_eq!(
        block_on(service.verify(SENDER, "GET", path, "not-json", now())),
        Err(DeviceProofReject::Malformed)
    );
}

#[test]
fn device_proof_requires_a_primary_epoch_and_reports_trust() {
    let fixture = ProofTestFixture::new(
        SENDER,
        SENDER_EPOCH,
        PROOF_ACTIVE_DEVICE,
        PROOF_PENDING_DEVICE,
    );
    let service = proof_service(&fixture);
    assert_eq!(block_on(service.has_primary_epoch(SENDER)), Ok(true));
    assert_eq!(
        block_on(service.is_trusted(SENDER, PROOF_ACTIVE_DEVICE)),
        Ok(false)
    );

    let trusted = FscpV2DeviceProofService::new(
        fixture.store(),
        None,
        Some(Arc::new(StubTrustedDevices(true))),
    );
    assert_eq!(
        block_on(trusted.is_trusted(SENDER, PROOF_ACTIVE_DEVICE)),
        Ok(true)
    );

    let empty = store(FakeState::default());
    let no_registry = FscpV2DeviceProofService::new(empty, None, None);
    assert_eq!(block_on(no_registry.has_primary_epoch(SENDER)), Ok(false));
}

/// Empty in-memory v2 store (no primary epoch) for gate tests.
pub(crate) fn empty_test_store() -> Arc<dyn FscpV2Store> {
    store(FakeState::default())
}
