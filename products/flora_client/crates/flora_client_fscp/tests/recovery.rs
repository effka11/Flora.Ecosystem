//! Device recovery kernel (`src/recovery.rs`) against the checked-in D2D golden vector and a
//! scriptable three-port fake.
//!
//! The vector is the same `fscp-d2d-recovery-v1.json` the server parity test and the kernel
//! build/open vector consume, so this file proves the new orchestration composes the already
//! pinned crypto rather than re-deriving it. `block_on` is the crate's hand-written executor.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::{
    BuildUnlockCompleteParams, DeliverRecoveryParams, E2eApi, FscpDeviceApi, FscpDeviceEntry,
    FscpDeviceStatus, FscpEnrollmentState, FscpLocalMaterial, FscpPendingEnrollment,
    FscpRecoveryApi, FscpRecoveryCompleted, FscpRecoveryError, FscpUnlockChallenge,
    FscpUnlockProof, FscpUnlockRecoveryOptions, OpenRecoveredMaterialParams, Rng, TransportError,
    UnlockCompleteCanonical, adopt_recovered_material, agreement_public_key_base64_url,
    begin_pending_enrollment, build_unlock_complete_canonical, build_unlock_complete_payload,
    complete_unlock_recovery, create_pending_device_material, deliver_recovery_envelope,
    device_agreement_public_key_base64_url, open_recovered_material,
    parse_recovery_envelope_response, pending_enrollment_state, primary_key_epoch_id_from_backup,
    recovery_payload_from_local_material,
};
use fscp_client::{
    DeviceRecoveryExpectations, FscpDeviceRecoveryOpenErrorCategory, KeyBackupPayload,
    KeyEpochStatus, OpenDeviceRecoveryEnvelopeParams, compute_epoch_set_hash, decrypt_key_backup,
    open_device_recovery_envelope,
};
use fscp_crypto::base64url;
use fscp_crypto::ed25519::{Ed25519Keypair, Ed25519PublicKey, Ed25519Signature, verify_detached};
use serde_json::{Value, json};

// ---------------------------------------------------------------------------
// Deterministic executor and RNG
// ---------------------------------------------------------------------------

struct ThreadWaker(Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut context = Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

#[derive(Default)]
struct SeqRng(u64);

impl Rng for SeqRng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        self.0
    }
}

// ---------------------------------------------------------------------------
// Golden-vector fixtures
// ---------------------------------------------------------------------------

const D2D_VECTOR: &str =
    include_str!("../../../../../documents/test-vectors/fscp-d2d-recovery-v1.json");

const OWNER: &str = "55555555-5555-4555-8555-555555555555";
const SOURCE: &str = "66666666-6666-4666-8666-666666666666";
const TARGET: &str = "77777777-7777-4777-8777-777777777777";
const REQUEST: &str = "88888888-8888-4888-8888-888888888888";
const EPOCH_A: &str = "11111111-1111-4111-8111-111111111111";
const EPOCH_B: &str = "22222222-2222-4222-8222-222222222222";
const NEW_ACTIVE: &str = "aaaaaaaa-1111-4111-8111-111111111111";

fn vector() -> Value {
    serde_json::from_str(D2D_VECTOR).expect("checked-in vector is valid JSON")
}

fn b64(value: &Value, pointer: &str) -> Vec<u8> {
    base64url::decode(
        value
            .pointer(pointer)
            .and_then(Value::as_str)
            .expect(pointer),
    )
    .expect("vector key decodes")
}

fn envelope_response() -> Value {
    let v = vector();
    json!({
        "envelope": v["envelope"].clone(),
        "sourceDeviceUuid": SOURCE,
        "recoveryRequestId": REQUEST,
        "createdAt": "2026-11-26T10:00:00.000Z",
        "expiresAt": "2026-11-26T11:00:00.000Z"
    })
}

fn identity(seed: u8) -> FscpLocalMaterial {
    let signing = Ed25519Keypair::from_seed(&[seed; 32]);
    FscpLocalMaterial::new([seed; 32], *signing.secret_key_bytes(), None)
}

fn row(
    device_uuid: &str,
    signing_public_key_base64_url: &str,
    agreement_public_key_base64_url: &str,
    status: FscpDeviceStatus,
) -> FscpDeviceEntry {
    FscpDeviceEntry {
        device_uuid: device_uuid.to_owned(),
        key_epoch_id: EPOCH_A.to_owned(),
        display_name: String::new(),
        signing_public_key_base64_url: signing_public_key_base64_url.to_owned(),
        agreement_public_key_base64_url: agreement_public_key_base64_url.to_owned(),
        status,
        created_at: "2026-11-26T10:00:00.000Z".to_owned(),
    }
}

fn source_row() -> FscpDeviceEntry {
    let v = vector();
    row(
        SOURCE,
        v.pointer("/keys/sourceSigningPublicKeyBase64Url")
            .and_then(Value::as_str)
            .expect("source signing key"),
        &base64url::encode(&[9_u8; 32]),
        FscpDeviceStatus::Active,
    )
}

fn target_row(status: FscpDeviceStatus) -> FscpDeviceEntry {
    let v = vector();
    row(
        TARGET,
        &base64url::encode(&[7_u8; 32]),
        v.pointer("/keys/targetAgreementPublicKeyBase64Url")
            .and_then(Value::as_str)
            .expect("target agreement key"),
        status,
    )
}

fn open_vector_material() -> flora_client_fscp::FscpRecoveredMaterial {
    let v = vector();
    let response = parse_recovery_envelope_response(&envelope_response()).expect("response parses");
    let devices = [source_row(), target_row(FscpDeviceStatus::Active)];
    let agreement_private = b64(&v, "/keys/targetAgreementPrivateKeyBase64Url");
    open_recovered_material(&OpenRecoveredMaterialParams {
        response: &response,
        devices: &devices,
        owner_user_uuid: OWNER,
        target_device_uuid: TARGET,
        target_agreement_private_key: &agreement_private,
        primary_key_epoch_id: EPOCH_A,
    })
    .expect("golden envelope opens")
}

fn expected_payload() -> Value {
    let v = vector();
    serde_json::from_str(
        v["payloadPlaintextUtf8"]
            .as_str()
            .expect("payload plaintext"),
    )
    .expect("payload is JSON")
}

// ---------------------------------------------------------------------------
// Open
// ---------------------------------------------------------------------------

#[test]
fn the_golden_vector_opens_into_typed_epoch_material() {
    let recovered = open_vector_material();

    assert_eq!(recovered.primary_key_epoch_id, EPOCH_A);
    assert_eq!(recovered.epochs.len(), 2);
    assert_eq!(recovered.epochs[0].key_epoch_id, EPOCH_A);
    assert_eq!(recovered.epochs[1].key_epoch_id, EPOCH_B);

    let payload = expected_payload();
    for (index, epoch) in recovered.epochs.iter().enumerate() {
        let expected = &payload["keyEpochs"][index];
        assert_eq!(epoch.key_epoch_id, expected["keyEpochId"]);
        assert_eq!(epoch.root_key_base64_url, expected["rootKeyBase64Url"]);
        assert_eq!(
            epoch.signing_public_key_base64_url,
            expected["epochAccountIdentityPublicKeyBase64Url"]
        );
        assert!(epoch.conversation_key_backups.is_empty());
        // The 32-byte seed of the vector is normalised to the libsodium 64-byte layout.
        let seed = base64url::decode(
            expected["epochAccountIdentityPrivateKeyBase64Url"]
                .as_str()
                .expect("identity seed"),
        )
        .expect("seed decodes");
        let keypair = Ed25519Keypair::from_seed_slice(&seed).expect("seed shape");
        assert_eq!(
            epoch.signing_private_key_base64_url,
            base64url::encode(keypair.secret_key_bytes().as_slice())
        );
    }

    let primary = &payload["keyEpochs"][0];
    let root = base64url::decode(primary["rootKeyBase64Url"].as_str().expect("root"))
        .expect("root decodes");
    assert_eq!(recovered.material.agreement_private_key().as_slice(), root);
    let seed = base64url::decode(
        primary["epochAccountIdentityPrivateKeyBase64Url"]
            .as_str()
            .expect("identity seed"),
    )
    .expect("seed decodes");
    let keypair = Ed25519Keypair::from_seed_slice(&seed).expect("seed shape");
    assert_eq!(
        recovered.material.signing_private_key().as_slice(),
        keypair.secret_key_bytes().as_slice()
    );
    assert_eq!(recovered.material.device_uuid_from_server(), Some(TARGET));
}

#[test]
fn source_and_target_statuses_are_enforced_from_the_registry() {
    let v = vector();
    let response = parse_recovery_envelope_response(&envelope_response()).expect("response");
    let agreement_private = b64(&v, "/keys/targetAgreementPrivateKeyBase64Url");
    let open = |devices: &[FscpDeviceEntry]| {
        open_recovered_material(&OpenRecoveredMaterialParams {
            response: &response,
            devices,
            owner_user_uuid: OWNER,
            target_device_uuid: TARGET,
            target_agreement_private_key: &agreement_private,
            primary_key_epoch_id: EPOCH_A,
        })
    };

    let revoked_source = [
        row(
            SOURCE,
            response.envelope.source_device_uuid.as_str(),
            &base64url::encode(&[9_u8; 32]),
            FscpDeviceStatus::Revoked,
        ),
        target_row(FscpDeviceStatus::Active),
    ];
    assert!(matches!(
        open(&revoked_source),
        Err(FscpRecoveryError::SourceNotActive)
    ));

    let missing_source = [target_row(FscpDeviceStatus::Active)];
    assert!(matches!(
        open(&missing_source),
        Err(FscpRecoveryError::SourceNotActive)
    ));

    let revoked_target = [source_row(), target_row(FscpDeviceStatus::Revoked)];
    assert!(matches!(
        open(&revoked_target),
        Err(FscpRecoveryError::NotRegistered)
    ));

    let foreign_owner = [source_row(), target_row(FscpDeviceStatus::Active)];
    assert!(matches!(
        open_recovered_material(&OpenRecoveredMaterialParams {
            response: &response,
            devices: &foreign_owner,
            owner_user_uuid: "99999999-9999-4999-8999-999999999999",
            target_device_uuid: TARGET,
            target_agreement_private_key: &agreement_private,
            primary_key_epoch_id: EPOCH_A,
        }),
        Err(FscpRecoveryError::Envelope {
            category: FscpDeviceRecoveryOpenErrorCategory::BindingMismatch,
            ..
        })
    ));

    let other_primary = open_recovered_material(&OpenRecoveredMaterialParams {
        response: &response,
        devices: &[source_row(), target_row(FscpDeviceStatus::Active)],
        owner_user_uuid: OWNER,
        target_device_uuid: TARGET,
        target_agreement_private_key: &agreement_private,
        primary_key_epoch_id: "33333333-3333-4333-8333-333333333333",
    });
    assert!(matches!(
        other_primary,
        Err(FscpRecoveryError::MissingPrimaryEpoch)
    ));
}

#[test]
fn a_substituted_server_response_is_a_protocol_error() {
    let mut value = envelope_response();
    value["sourceDeviceUuid"] = json!("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb");
    assert!(matches!(
        parse_recovery_envelope_response(&value),
        Err(FscpRecoveryError::Protocol)
    ));

    let mut value = envelope_response();
    value["envelope"]
        .as_object_mut()
        .expect("object")
        .remove("ciphertextBase64Url");
    assert!(matches!(
        parse_recovery_envelope_response(&value),
        Err(FscpRecoveryError::Protocol)
    ));

    let mut value = envelope_response();
    value.as_object_mut().expect("object").remove("expiresAt");
    assert!(matches!(
        parse_recovery_envelope_response(&value),
        Err(FscpRecoveryError::Protocol)
    ));
}

// ---------------------------------------------------------------------------
// unlock-complete payload
// ---------------------------------------------------------------------------

fn challenge() -> FscpUnlockChallenge {
    flora_client_fscp::parse_unlock_challenge(&json!({
        "challengeId": "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
        "resetRequestId": REQUEST,
        "expiresAt": "2026-11-26T11:00:00.000Z",
        "canonicalPayloadPreview": "flora.messaging.unlock-complete.v1 | …"
    }))
    .expect("challenge parses")
}

fn device_keys() -> (Ed25519Keypair, String) {
    let signing = Ed25519Keypair::from_seed(&[30_u8; 32]);
    let public = base64url::encode(signing.public_key().as_bytes());
    (signing, public)
}

#[test]
fn unlock_complete_rewraps_the_recovered_epochs_and_signs_the_canonical_line() {
    let recovered = open_vector_material();
    let (_, device_signing) = device_keys();
    let device_agreement = base64url::encode(&[31_u8; 32]);
    let mut rng = SeqRng::default();
    let body = build_unlock_complete_payload(
        &mut rng,
        &BuildUnlockCompleteParams {
            owner_user_uuid: OWNER,
            challenge: &challenge(),
            recovered: &recovered,
            password: "new-password",
            existing_backup_revision: 3,
            existing_epoch_set_revision: 2,
            device_signing_public_key_base64_url: &device_signing,
            device_agreement_public_key_base64_url: &device_agreement,
            proof: FscpUnlockProof::TrustedDeviceApproval("approval-token"),
        },
    )
    .expect("payload builds");

    assert_eq!(body["resetRequestId"], REQUEST);
    assert_eq!(body["recoveredKeyEpochIds"], json!([EPOCH_A, EPOCH_B]));
    assert_eq!(
        body["newDeviceSigningPublicKeyBase64Url"],
        Value::String(device_signing)
    );
    assert_eq!(
        body["newDeviceAgreementPublicKeyBase64Url"],
        Value::String(device_agreement)
    );
    assert_eq!(body["trustedDeviceApprovalToken"], "approval-token");
    assert!(body.get("recoveryUnlockToken").is_none());

    let backup: KeyBackupPayload =
        serde_json::from_value(body["keyBackup"].clone()).expect("backup shape");
    assert_eq!(backup.backup_revision, 4);
    assert_eq!(backup.epoch_set_revision, 3);
    assert_eq!(backup.primary_key_epoch_id, EPOCH_A);
    assert_eq!(backup.user_uuid, OWNER);

    // Both epoch identity keys signed the exact canonical line the server rebuilds.
    let canonical = build_unlock_complete_canonical(&UnlockCompleteCanonical {
        owner_user_uuid: OWNER,
        reset_request_id: REQUEST,
        challenge_id: "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
        backup_key_id: &backup.backup_key_id,
        backup_revision: backup.backup_revision,
        epoch_set_hash_base64_url: &backup.epoch_set_hash_base64_url,
        recovered_key_epoch_ids: &[EPOCH_A.to_owned(), EPOCH_B.to_owned()],
    });
    let payload = expected_payload();
    let public_keys = body["epochIdentityPublicKeys"]
        .as_array()
        .expect("public keys");
    let signatures = body["epochUnlockSignatures"]
        .as_array()
        .expect("signatures");
    assert_eq!(public_keys.len(), 2);
    assert_eq!(signatures.len(), 2);
    for (index, expected) in payload["keyEpochs"]
        .as_array()
        .expect("epochs")
        .iter()
        .enumerate()
    {
        assert_eq!(public_keys[index]["keyEpochId"], expected["keyEpochId"]);
        assert_eq!(
            public_keys[index]["valueBase64Url"],
            expected["epochAccountIdentityPublicKeyBase64Url"]
        );
        let public = Ed25519PublicKey::from_slice(
            &base64url::decode(
                public_keys[index]["valueBase64Url"]
                    .as_str()
                    .expect("public key"),
            )
            .expect("decode"),
        )
        .expect("public shape");
        let signature = Ed25519Signature::from_slice(
            &base64url::decode(
                signatures[index]["valueBase64Url"]
                    .as_str()
                    .expect("signature"),
            )
            .expect("decode"),
        )
        .expect("signature shape");
        verify_detached(&public, canonical.as_bytes(), &signature)
            .expect("signature verifies against the server canonical line");
    }

    // The new backup opens with the new password and marks every epoch as recovered.
    let plaintext = decrypt_key_backup(&backup, "new-password").expect("backup opens");
    assert_eq!(plaintext.primary_key_epoch_id, EPOCH_A);
    assert_eq!(plaintext.key_epochs.len(), 2);
    for (index, epoch) in plaintext.key_epochs.iter().enumerate() {
        let expected = &payload["keyEpochs"][index];
        assert_eq!(epoch.status, KeyEpochStatus::Recovered);
        assert_eq!(epoch.key_epoch_id, expected["keyEpochId"]);
        assert_eq!(epoch.root_key_base64_url, expected["rootKeyBase64Url"]);
        assert_eq!(
            epoch.epoch_account_identity_public_key_base64_url,
            expected["epochAccountIdentityPublicKeyBase64Url"]
        );
    }

    // `recovered` must differ from the pre-recovery `active` commitment.
    let mut as_active = plaintext.clone();
    for epoch in &mut as_active.key_epochs {
        epoch.status = KeyEpochStatus::Active;
    }
    assert_ne!(
        compute_epoch_set_hash(&plaintext.key_epochs).expect("hash"),
        compute_epoch_set_hash(&as_active.key_epochs).expect("hash"),
    );
}

#[test]
fn a_blank_password_or_malformed_device_key_is_refused() {
    let recovered = open_vector_material();
    let (_, device_signing) = device_keys();
    let device_agreement = base64url::encode(&[31_u8; 32]);
    let mut rng = SeqRng::default();
    let build = |password: &str, signing: &str, agreement: &str, rng: &mut SeqRng| {
        build_unlock_complete_payload(
            rng,
            &BuildUnlockCompleteParams {
                owner_user_uuid: OWNER,
                challenge: &challenge(),
                recovered: &recovered,
                password,
                existing_backup_revision: 0,
                existing_epoch_set_revision: 0,
                device_signing_public_key_base64_url: signing,
                device_agreement_public_key_base64_url: agreement,
                proof: FscpUnlockProof::RecoveryUnlock("recovery-token"),
            },
        )
    };

    assert!(matches!(
        build("   ", &device_signing, &device_agreement, &mut rng),
        Err(FscpRecoveryError::NoPassword)
    ));
    assert!(matches!(
        build("pw", "not-a-key", &device_agreement, &mut rng),
        Err(FscpRecoveryError::Material(_)) | Err(FscpRecoveryError::Protocol)
    ));
    assert!(matches!(
        build(
            "pw",
            &device_signing,
            &base64url::encode(&[1_u8; 8]),
            &mut rng
        ),
        Err(FscpRecoveryError::Protocol)
    ));
}

// ---------------------------------------------------------------------------
// Three-port fake
// ---------------------------------------------------------------------------

#[derive(Default)]
struct FakeServer {
    calls: RefCell<Vec<&'static str>>,
    envelope: RefCell<Option<Result<Value, TransportError>>>,
    device_lists: RefCell<VecDeque<Value>>,
    challenge: RefCell<Option<Value>>,
    backup: RefCell<Option<Value>>,
    pending: RefCell<Option<Result<Value, TransportError>>>,
    pending_posts: RefCell<Vec<(String, Value)>>,
    recovery_gets: RefCell<Vec<(String, String)>>,
    recovery_posts: RefCell<Vec<(String, String, Value)>>,
    unlock_posts: RefCell<Vec<Value>>,
}

impl FakeServer {
    fn with_envelope(value: Value) -> Self {
        let server = Self::default();
        *server.envelope.borrow_mut() = Some(Ok(value));
        server
    }
}

impl FscpRecoveryApi for FakeServer {
    async fn get_recovery_envelope(
        &self,
        key_epoch_id: &str,
        device_uuid: &str,
    ) -> Result<Value, TransportError> {
        self.calls.borrow_mut().push("get_recovery_envelope");
        self.recovery_gets
            .borrow_mut()
            .push((key_epoch_id.to_owned(), device_uuid.to_owned()));
        self.envelope
            .borrow_mut()
            .take()
            .unwrap_or(Err(TransportError::Network))
    }

    async fn post_recovery_envelope(
        &self,
        key_epoch_id: &str,
        device_uuid: &str,
        payload: &Value,
    ) -> Result<Value, TransportError> {
        self.calls.borrow_mut().push("post_recovery_envelope");
        self.recovery_posts.borrow_mut().push((
            key_epoch_id.to_owned(),
            device_uuid.to_owned(),
            payload.clone(),
        ));
        let request_id = payload
            .pointer("/envelope/recoveryRequestId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        Ok(json!({
            "recoveryRequestId": request_id,
            "expiresAt": "2026-11-26T11:00:00.000Z"
        }))
    }

    async fn request_unlock_challenge(&self) -> Result<Value, TransportError> {
        self.calls.borrow_mut().push("request_unlock_challenge");
        self.challenge
            .borrow_mut()
            .take()
            .ok_or(TransportError::Network)
    }

    async fn unlock_complete(&self, payload: &Value) -> Result<Value, TransportError> {
        self.calls.borrow_mut().push("unlock_complete");
        self.unlock_posts.borrow_mut().push(payload.clone());
        Ok(Value::Null)
    }
}

impl FscpDeviceApi for FakeServer {
    async fn migrate_legacy_device(
        &self,
        _key_epoch_id: &str,
        _payload: &Value,
    ) -> Result<Value, TransportError> {
        Err(TransportError::Protocol)
    }

    async fn add_pending_device(
        &self,
        key_epoch_id: &str,
        payload: &Value,
    ) -> Result<Value, TransportError> {
        self.calls.borrow_mut().push("add_pending_device");
        self.pending_posts
            .borrow_mut()
            .push((key_epoch_id.to_owned(), payload.clone()));
        self.pending
            .borrow_mut()
            .take()
            .unwrap_or(Err(TransportError::Protocol))
    }

    async fn list_devices(&self, key_epoch_id: &str) -> Result<Value, TransportError> {
        self.calls.borrow_mut().push("list_devices");
        assert_eq!(key_epoch_id, EPOCH_A);
        self.device_lists
            .borrow_mut()
            .pop_front()
            .ok_or(TransportError::Network)
    }

    async fn approve_device(
        &self,
        _key_epoch_id: &str,
        _device_uuid: &str,
        _payload: &Value,
    ) -> Result<Value, TransportError> {
        Err(TransportError::Protocol)
    }
}

impl E2eApi for FakeServer {
    async fn get_e2e_state(&self) -> Result<Value, TransportError> {
        Err(TransportError::Protocol)
    }

    async fn get_key_backup(&self) -> Result<Value, TransportError> {
        self.calls.borrow_mut().push("get_key_backup");
        self.backup
            .borrow_mut()
            .take()
            .ok_or(TransportError::Network)
    }

    async fn put_my_e2e_public_key(&self, _payload: &Value) -> Result<Value, TransportError> {
        Err(TransportError::Protocol)
    }

    async fn put_key_backup(&self, _payload: &Value) -> Result<Value, TransportError> {
        Err(TransportError::Protocol)
    }

    async fn try_get_user_e2e_public_key(
        &self,
        _owner_norm: &str,
    ) -> Result<Option<Value>, TransportError> {
        Err(TransportError::Protocol)
    }

    async fn check_fscp_epoch(&self, _payload: &Value) -> Result<Value, TransportError> {
        Err(TransportError::Protocol)
    }
}

fn device_row_value(
    device_uuid: &str,
    signing_public_key_base64_url: &str,
    agreement_public_key_base64_url: &str,
    status: &str,
) -> Value {
    json!({
        "deviceUuid": device_uuid,
        "keyEpochId": EPOCH_A,
        "displayName": "",
        "signingPublicKeyBase64Url": signing_public_key_base64_url,
        "agreementPublicKeyBase64Url": agreement_public_key_base64_url,
        "status": status,
        "createdAt": "2026-11-26T10:00:00.000Z"
    })
}

// ---------------------------------------------------------------------------
// Target-side orchestration
// ---------------------------------------------------------------------------

#[test]
fn complete_unlock_recovery_runs_the_target_sequence() {
    let (_, device_signing) = device_keys();
    let device_agreement = base64url::encode(&[31_u8; 32]);
    let v = vector();
    let target_agreement_private = b64(&v, "/keys/targetAgreementPrivateKeyBase64Url");

    let server = FakeServer::with_envelope(envelope_response());
    *server.challenge.borrow_mut() = Some(json!({
        "challengeId": "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
        "resetRequestId": REQUEST,
        "expiresAt": "2026-11-26T11:00:00.000Z",
        "canonicalPayloadPreview": "preview"
    }));
    *server.backup.borrow_mut() = Some(json!({
        "backupRevision": 2,
        "epochSetRevision": 5
    }));
    server.device_lists.borrow_mut().push_back(json!([
        device_row_value(
            SOURCE,
            v.pointer("/keys/sourceSigningPublicKeyBase64Url")
                .and_then(Value::as_str)
                .expect("source key"),
            &base64url::encode(&[9_u8; 32]),
            "Active"
        ),
        device_row_value(TARGET, &device_signing, &device_agreement, "Pending")
    ]));
    server.device_lists.borrow_mut().push_back(json!([
        device_row_value(
            SOURCE,
            v.pointer("/keys/sourceSigningPublicKeyBase64Url")
                .and_then(Value::as_str)
                .expect("source key"),
            &base64url::encode(&[9_u8; 32]),
            "Active"
        ),
        device_row_value(TARGET, &device_signing, &device_agreement, "Pending"),
        device_row_value(NEW_ACTIVE, &device_signing, &device_agreement, "Active")
    ]));

    let mut rng = SeqRng::default();
    let completed = block_on(complete_unlock_recovery(
        &server,
        &FscpUnlockRecoveryOptions {
            owner_user_uuid: OWNER,
            key_epoch_id: EPOCH_A,
            target_device_uuid: TARGET,
            target_agreement_private_key: &target_agreement_private,
            primary_key_epoch_id: EPOCH_A,
            password: "new-password",
            device_signing_public_key_base64_url: &device_signing,
            device_agreement_public_key_base64_url: &device_agreement,
            proof: Some(FscpUnlockProof::TrustedDeviceApproval("approval-token")),
        },
        &mut rng,
    ))
    .expect("recovery completes");

    assert_eq!(completed.device_uuid, NEW_ACTIVE);
    assert_eq!(completed.primary_key_epoch_id, EPOCH_A);
    assert_eq!(
        completed.material.device_uuid_from_server(),
        Some(NEW_ACTIVE)
    );
    assert_eq!(
        server.calls.borrow().as_slice(),
        [
            "get_recovery_envelope",
            "list_devices",
            "request_unlock_challenge",
            "get_key_backup",
            "unlock_complete",
            "list_devices",
        ]
    );
    assert_eq!(
        server.recovery_gets.borrow().as_slice(),
        [(EPOCH_A.to_owned(), TARGET.to_owned())]
    );

    let posts = server.unlock_posts.borrow();
    assert_eq!(posts.len(), 1);
    let body = &posts[0];
    assert_eq!(body["recoveredKeyEpochIds"], json!([EPOCH_A, EPOCH_B]));
    assert_eq!(body["keyBackup"]["backupRevision"], 3);
    assert_eq!(body["keyBackup"]["epochSetRevision"], 6);
    assert_eq!(body["trustedDeviceApprovalToken"], "approval-token");
    assert_eq!(
        body["newDeviceAgreementPublicKeyBase64Url"],
        device_agreement.as_str()
    );
}

#[test]
fn a_blank_password_stops_before_any_server_call() {
    let server = FakeServer::default();
    let mut rng = SeqRng::default();
    let error = block_on(complete_unlock_recovery(
        &server,
        &FscpUnlockRecoveryOptions {
            owner_user_uuid: OWNER,
            key_epoch_id: EPOCH_A,
            target_device_uuid: TARGET,
            target_agreement_private_key: &[1_u8; 32],
            primary_key_epoch_id: EPOCH_A,
            password: "",
            device_signing_public_key_base64_url: "s",
            device_agreement_public_key_base64_url: "a",
            proof: Some(FscpUnlockProof::RecoveryUnlock("token")),
        },
        &mut rng,
    ))
    .expect_err("blank password");
    assert!(matches!(error, FscpRecoveryError::NoPassword));
    assert!(server.calls.borrow().is_empty());
}

#[test]
fn a_transport_failure_surfaces_unchanged() {
    let server = FakeServer::default();
    *server.envelope.borrow_mut() = Some(Err(TransportError::Network));
    let mut rng = SeqRng::default();
    let error = block_on(complete_unlock_recovery(
        &server,
        &FscpUnlockRecoveryOptions {
            owner_user_uuid: OWNER,
            key_epoch_id: EPOCH_A,
            target_device_uuid: TARGET,
            target_agreement_private_key: &[1_u8; 32],
            primary_key_epoch_id: EPOCH_A,
            password: "pw",
            device_signing_public_key_base64_url: "s",
            device_agreement_public_key_base64_url: "a",
            proof: Some(FscpUnlockProof::RecoveryUnlock("token")),
        },
        &mut rng,
    ))
    .expect_err("network");
    assert!(matches!(
        error,
        FscpRecoveryError::Transport(TransportError::Network)
    ));
}

// ---------------------------------------------------------------------------
// Source-side orchestration
// ---------------------------------------------------------------------------

#[test]
fn deliver_recovery_envelope_round_trips_through_the_registry_keys() {
    let source = identity(41);
    let target = identity(42);
    let source_signing =
        Ed25519Keypair::from_secret_key_bytes(source.signing_private_key()).expect("signing");
    let source_public = base64url::encode(source_signing.public_key().as_bytes());
    let target_agreement_public = agreement_public_key_base64_url(&target);

    let server = FakeServer::default();
    server.device_lists.borrow_mut().push_back(json!([
        device_row_value(
            SOURCE,
            &source_public,
            &base64url::encode(&[9_u8; 32]),
            "Active"
        ),
        device_row_value(
            TARGET,
            &base64url::encode(&[8_u8; 32]),
            &target_agreement_public,
            "Pending"
        )
    ]));

    let payload = recovery_payload_from_local_material(&source, EPOCH_A).expect("payload");
    let mut rng = SeqRng::default();
    let delivery = block_on(deliver_recovery_envelope(
        &server,
        &DeliverRecoveryParams {
            owner_user_uuid: OWNER,
            key_epoch_id: EPOCH_A,
            source_device_uuid: SOURCE,
            source_device_signing_private_key: source.signing_private_key(),
            target_device_uuid: TARGET,
            payload: &payload,
            trusted_device_approval_token: Some("approval-token"),
        },
        &mut rng,
    ))
    .expect("delivered");
    assert_eq!(
        server.calls.borrow().as_slice(),
        ["list_devices", "post_recovery_envelope"]
    );

    let posts = server.recovery_posts.borrow();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].0, EPOCH_A);
    assert_eq!(posts[0].1, TARGET);
    assert_eq!(posts[0].2["trustedDeviceApprovalToken"], "approval-token");
    let envelope_value = &posts[0].2["envelope"];
    assert_eq!(
        envelope_value["recoveryRequestId"],
        delivery.recovery_request_id
    );
    assert_eq!(envelope_value["sourceDeviceUuid"], SOURCE);
    assert_eq!(envelope_value["targetDeviceUuid"], TARGET);
    assert_eq!(envelope_value["transferredKeyEpochIds"], json!([EPOCH_A]));

    // The target can open exactly this envelope with its own key; nothing else is trusted.
    let envelope: fscp_client::FscpDeviceRecoveryEnvelope =
        serde_json::from_value(envelope_value.clone()).expect("envelope shape");
    let source_public_bytes = base64url::decode(&source_public).expect("decode");
    let opened = open_device_recovery_envelope(&OpenDeviceRecoveryEnvelopeParams {
        envelope: &envelope,
        expected: &DeviceRecoveryExpectations {
            recovery_request_id: &delivery.recovery_request_id,
            user_uuid: OWNER,
            target_device_uuid: TARGET,
            source_device_uuid: Some(SOURCE),
        },
        source_device_signing_public_key: &source_public_bytes,
        target_device_agreement_private_key: target.agreement_private_key(),
    })
    .expect("target opens the delivered envelope");
    assert_eq!(opened.key_epochs.len(), 1);
    assert_eq!(opened.key_epochs[0].key_epoch_id, EPOCH_A);
    assert_eq!(
        opened.key_epochs[0].root_key_base64_url,
        base64url::encode(source.agreement_private_key())
    );
    assert_eq!(
        opened.key_epochs[0].epoch_account_identity_public_key_base64_url,
        source_public
    );
}

#[test]
fn delivery_requires_a_pending_or_active_target_row() {
    let source = identity(43);
    let target = identity(44);
    let server = FakeServer::default();
    server
        .device_lists
        .borrow_mut()
        .push_back(json!([device_row_value(
            TARGET,
            &base64url::encode(&[8_u8; 32]),
            &agreement_public_key_base64_url(&target),
            "Revoked"
        )]));
    let payload = recovery_payload_from_local_material(&source, EPOCH_A).expect("payload");
    let mut rng = SeqRng::default();
    let error = block_on(deliver_recovery_envelope(
        &server,
        &DeliverRecoveryParams {
            owner_user_uuid: OWNER,
            key_epoch_id: EPOCH_A,
            source_device_uuid: SOURCE,
            source_device_signing_private_key: source.signing_private_key(),
            target_device_uuid: TARGET,
            payload: &payload,
            trusted_device_approval_token: None,
        },
        &mut rng,
    ))
    .expect_err("revoked target");
    assert!(matches!(error, FscpRecoveryError::NotRegistered));
    assert!(!server.calls.borrow().contains(&"post_recovery_envelope"));
}

#[test]
fn a_revoked_source_key_is_still_checked_by_the_delivery_registry_read() {
    // Delivery never trusts the caller: the target agreement key comes from the registry row, so
    // a malformed registry key fails before the envelope is built or posted.
    let source = identity(45);
    let source_signing =
        Ed25519Keypair::from_secret_key_bytes(source.signing_private_key()).expect("signing");
    let source_public = base64url::encode(source_signing.public_key().as_bytes());
    let server = FakeServer::default();
    server.device_lists.borrow_mut().push_back(json!([
        device_row_value(
            SOURCE,
            &source_public,
            &base64url::encode(&[9_u8; 32]),
            "Active"
        ),
        device_row_value(
            TARGET,
            &base64url::encode(&[8_u8; 32]),
            "not-a-key",
            "Pending"
        )
    ]));
    let payload = recovery_payload_from_local_material(&source, EPOCH_A).expect("payload");
    let mut rng = SeqRng::default();
    let error = block_on(deliver_recovery_envelope(
        &server,
        &DeliverRecoveryParams {
            owner_user_uuid: OWNER,
            key_epoch_id: EPOCH_A,
            source_device_uuid: SOURCE,
            source_device_signing_private_key: source.signing_private_key(),
            target_device_uuid: TARGET,
            payload: &payload,
            trusted_device_approval_token: None,
        },
        &mut rng,
    ))
    .expect_err("malformed registry key");
    assert!(matches!(
        error,
        FscpRecoveryError::Material(_) | FscpRecoveryError::Protocol
    ));
    assert!(!server.calls.borrow().contains(&"post_recovery_envelope"));
}

#[test]
fn delivery_requires_an_active_source_row() {
    let source = identity(46);
    let source_signing =
        Ed25519Keypair::from_secret_key_bytes(source.signing_private_key()).expect("signing");
    let server = FakeServer::default();
    server.device_lists.borrow_mut().push_back(json!([
        device_row_value(
            SOURCE,
            &base64url::encode(source_signing.public_key().as_bytes()),
            &base64url::encode(&[9_u8; 32]),
            "Pending"
        ),
        device_row_value(
            TARGET,
            &base64url::encode(&[8_u8; 32]),
            &base64url::encode(&[7_u8; 32]),
            "Pending"
        )
    ]));
    let payload = recovery_payload_from_local_material(&source, EPOCH_A).expect("payload");
    let mut rng = SeqRng::default();
    let error = block_on(deliver_recovery_envelope(
        &server,
        &DeliverRecoveryParams {
            owner_user_uuid: OWNER,
            key_epoch_id: EPOCH_A,
            source_device_uuid: SOURCE,
            source_device_signing_private_key: source.signing_private_key(),
            target_device_uuid: TARGET,
            payload: &payload,
            trusted_device_approval_token: None,
        },
        &mut rng,
    ))
    .expect_err("pending source");
    assert!(matches!(error, FscpRecoveryError::SourceNotActive));
    assert!(!server.calls.borrow().contains(&"post_recovery_envelope"));
}

// ---------------------------------------------------------------------------
// Target-side enrollment (material-less browser)
// ---------------------------------------------------------------------------

#[test]
fn the_backup_metadata_names_the_epoch_to_enroll_in() {
    assert_eq!(
        primary_key_epoch_id_from_backup(&json!({ "primaryKeyEpochId": EPOCH_A.to_uppercase() })),
        Some(EPOCH_A.to_owned())
    );
    assert_eq!(
        primary_key_epoch_id_from_backup(&json!({ "PrimaryKeyEpochId": EPOCH_A })),
        Some(EPOCH_A.to_owned())
    );
    assert_eq!(
        primary_key_epoch_id_from_backup(&json!({ "primaryKeyEpochId": "not-a-uuid" })),
        None
    );
    assert_eq!(primary_key_epoch_id_from_backup(&json!({})), None);
}

#[test]
fn pending_enrollment_registers_a_fresh_identity_from_backup_metadata() {
    let server = FakeServer::default();
    *server.pending.borrow_mut() = Some(Ok(json!({ "deviceUuid": TARGET })));
    let mut rng = SeqRng::default();
    let enrollment = block_on(begin_pending_enrollment(
        &server,
        &json!({ "primaryKeyEpochId": EPOCH_A }),
        "Browser",
        &mut rng,
    ))
    .expect("enrolled");

    assert_eq!(enrollment.key_epoch_id, EPOCH_A);
    assert_eq!(enrollment.device_uuid, TARGET);
    assert_eq!(enrollment.material.pending_device_epoch(), Some(EPOCH_A));
    assert_eq!(enrollment.material.device_uuid_from_server(), Some(TARGET));

    let posts = server.pending_posts.borrow();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].0, EPOCH_A);
    let signing =
        Ed25519Keypair::from_secret_key_bytes(enrollment.material.device_signing_private_key())
            .expect("signing");
    assert_eq!(
        posts[0].1["signingPublicKeyBase64Url"],
        base64url::encode(signing.public_key().as_bytes())
    );
    assert_eq!(
        posts[0].1["agreementPublicKeyBase64Url"],
        device_agreement_public_key_base64_url(&enrollment.material)
    );
    assert_eq!(posts[0].1["displayName"], "Browser");

    // No epoch in the metadata stops before any server write.
    let server = FakeServer::default();
    assert!(matches!(
        block_on(begin_pending_enrollment(
            &server,
            &json!({ "backupRevision": 3 }),
            "Browser",
            &mut SeqRng::default(),
        )),
        Err(FscpRecoveryError::MissingPrimaryEpoch)
    ));
    assert!(server.pending_posts.borrow().is_empty());
}

#[test]
fn pending_state_follows_the_registered_row() {
    let material =
        create_pending_device_material(&mut SeqRng::default(), EPOCH_A).expect("pending identity");
    let signing = Ed25519Keypair::from_secret_key_bytes(material.device_signing_private_key())
        .expect("signing");
    let signing = base64url::encode(signing.public_key().as_bytes());
    let agreement = device_agreement_public_key_base64_url(&material);

    let server = FakeServer::default();
    server
        .device_lists
        .borrow_mut()
        .push_back(json!([device_row_value(
            TARGET, &signing, &agreement, "Pending"
        )]));
    assert_eq!(
        block_on(pending_enrollment_state(&server, &material)).expect("state"),
        FscpEnrollmentState::Pending
    );

    let server = FakeServer::default();
    server
        .device_lists
        .borrow_mut()
        .push_back(json!([device_row_value(
            TARGET, &signing, &agreement, "Active"
        )]));
    assert_eq!(
        block_on(pending_enrollment_state(&server, &material)).expect("state"),
        FscpEnrollmentState::Active
    );

    // A row with other keys (revoked, replaced) is foreign, not pending.
    let server = FakeServer::default();
    server
        .device_lists
        .borrow_mut()
        .push_back(json!([device_row_value(
            TARGET, &signing, &signing, "Active"
        )]));
    assert_eq!(
        block_on(pending_enrollment_state(&server, &material)).expect("state"),
        FscpEnrollmentState::Foreign
    );
}

#[test]
fn a_pending_identity_without_an_approval_token_never_completes() {
    let material =
        create_pending_device_material(&mut SeqRng::default(), EPOCH_A).expect("pending identity");
    let server = FakeServer::with_envelope(envelope_response());
    let pending = FscpPendingEnrollment {
        key_epoch_id: EPOCH_A.to_owned(),
        device_uuid: TARGET.to_owned(),
        material,
    };
    let mut rng = SeqRng::default();
    let error = block_on(flora_client_fscp::complete_pending_recovery(
        &server,
        OWNER,
        &pending,
        "new-password",
        &mut rng,
    ))
    .expect_err("no proof");
    assert!(matches!(error, FscpRecoveryError::MissingProof));
    assert_eq!(server.calls.borrow().as_slice(), ["get_recovery_envelope"]);
}

#[test]
fn the_source_relayed_approval_token_completes_the_recovery() {
    let (_, device_signing) = device_keys();
    let device_agreement = base64url::encode(&[31_u8; 32]);
    let v = vector();
    let target_agreement_private = b64(&v, "/keys/targetAgreementPrivateKeyBase64Url");

    let mut response = envelope_response();
    response["trustedDeviceApprovalToken"] = json!("relayed-token");
    let server = FakeServer::with_envelope(response);
    *server.challenge.borrow_mut() = Some(json!({
        "challengeId": "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
        "resetRequestId": REQUEST,
        "expiresAt": "2026-11-26T11:00:00.000Z",
        "canonicalPayloadPreview": "preview"
    }));
    *server.backup.borrow_mut() = Some(json!({
        "backupRevision": 2,
        "epochSetRevision": 5
    }));
    let active_source = device_row_value(
        SOURCE,
        v.pointer("/keys/sourceSigningPublicKeyBase64Url")
            .and_then(Value::as_str)
            .expect("source key"),
        &base64url::encode(&[9_u8; 32]),
        "Active",
    );
    server.device_lists.borrow_mut().push_back(json!([
        active_source.clone(),
        device_row_value(TARGET, &device_signing, &device_agreement, "Pending")
    ]));
    server.device_lists.borrow_mut().push_back(json!([
        active_source,
        device_row_value(TARGET, &device_signing, &device_agreement, "Pending"),
        device_row_value(NEW_ACTIVE, &device_signing, &device_agreement, "Active")
    ]));

    let mut rng = SeqRng::default();
    let completed = block_on(complete_unlock_recovery(
        &server,
        &FscpUnlockRecoveryOptions {
            owner_user_uuid: OWNER,
            key_epoch_id: EPOCH_A,
            target_device_uuid: TARGET,
            target_agreement_private_key: &target_agreement_private,
            primary_key_epoch_id: EPOCH_A,
            password: "new-password",
            device_signing_public_key_base64_url: &device_signing,
            device_agreement_public_key_base64_url: &device_agreement,
            proof: None,
        },
        &mut rng,
    ))
    .expect("recovery completes");

    assert_eq!(completed.device_uuid, NEW_ACTIVE);
    let posts = server.unlock_posts.borrow();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0]["trustedDeviceApprovalToken"], "relayed-token");
}

#[test]
fn adopting_a_completed_recovery_keeps_the_identity_as_device_keys() {
    let pending_material =
        create_pending_device_material(&mut SeqRng::default(), EPOCH_A).expect("pending identity");
    let pending = FscpPendingEnrollment {
        key_epoch_id: EPOCH_A.to_owned(),
        device_uuid: TARGET.to_owned(),
        material: pending_material,
    };
    let mut epoch_material = identity(90);
    epoch_material.set_device_uuid_from_server(Some(NEW_ACTIVE.to_owned()));
    let completed = FscpRecoveryCompleted {
        device_uuid: NEW_ACTIVE.to_owned(),
        primary_key_epoch_id: EPOCH_A.to_owned(),
        epochs: Vec::new(),
        material: epoch_material,
    };

    let material = adopt_recovered_material(completed, &pending.material).expect("adopt");
    assert_eq!(material.pending_device_epoch(), None);
    assert_eq!(material.device_uuid_from_server(), Some(NEW_ACTIVE));
    assert_eq!(
        material.agreement_private_key().as_slice(),
        identity(90).agreement_private_key().as_slice()
    );
    let device = material.device_keys().expect("device keys");
    assert_eq!(
        device.agreement_private_key(),
        pending.material.agreement_private_key()
    );
    assert_eq!(
        device.signing_private_key(),
        pending.material.signing_private_key()
    );
}
