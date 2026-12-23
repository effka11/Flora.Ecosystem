#![cfg(feature = "fcs2")]

//! Approve/D2D orchestration (`src/v2_d2d.rs`) against in-memory doubles: the
//! two-phase source flow, the registry anchoring of a pending target, the sealed
//! envelope store and the one-transaction apply.
//!
//! The doubles are test-only; production adapters own the sealed vault and the
//! transport.

use std::collections::HashMap;
use std::future::{Future, ready};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client::TransportError;
use flora_client_fscp::v2::FscpV2StoredDeviceStatus;
use flora_client_fscp::v2_d2d::{
    FscpV2D2dApi, FscpV2D2dApplyOutcomeV2, FscpV2D2dDevicesApi, FscpV2D2dEnvelopeStore,
    FscpV2D2dError, FscpV2D2dReceiptV2, FscpV2D2dRecoveryVault, FscpV2D2dSendV2,
    FscpV2D2dStoredEnvelopeV2, FscpV2D2dTargetLookupV2, FscpV2DeviceBundleV2,
    apply_d2d_recovery_v2, fetch_d2d_recovery_envelope_v2, prepare_d2d_target_v2,
    send_d2d_recovery_v2,
};
use fscp_client::v2::{
    ActiveDeviceBundleV2, D2dEpochInputV2, D2dEpochMaterialV2, D2dRecoveryError,
    D2dRecoveryPhraseReasonV2, D2dRecoverySignerV2, D2dSealParamsV2, D2dSignatureHalvesV2,
    D2dTargetApprovalV2, D2dTargetExpectationV2, D2dTargetPrivateKeysV2, D2dTargetV2,
    D2dUserConfirmationV2, DeviceApproveApproverStatusV2, DeviceApproveApproverV2,
    DeviceApproveHalvesV2, DeviceApproveInputV2, DeviceApproveSignerV2, DeviceApproveTargetV2,
    build_device_approve_v2,
};
use fscp_core::v2::bundle::{ACCOUNT_DEVICE_BINDING_DOMAIN, DEVICE_KEY_BUNDLE_DOMAIN};
use fscp_core::v2::{canonical_json_v2_bytes, device_key_id_v2, encode_base64url_v2};
use fscp_crypto::ed25519::Ed25519Keypair;
use fscp_crypto::v2::{MlKem768DecapsulationKey, RootKey, SecureRandom, X25519SecretKey};
use ml_dsa::Keypair as _;
use serde_json::{Value, json};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Deterministic executor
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

// ---------------------------------------------------------------------------
// Hybrid signing fixtures
// ---------------------------------------------------------------------------

struct HybridKey {
    ed_seed: [u8; 32],
    ml_seed: [u8; 32],
}

impl HybridKey {
    fn new(seed: u8) -> Self {
        Self {
            ed_seed: [seed; 32],
            ml_seed: [seed ^ 0x5a; 32],
        }
    }

    fn ed_public_b64(&self) -> String {
        encode_base64url_v2(
            Ed25519Keypair::from_seed(&self.ed_seed)
                .public_key()
                .as_bytes(),
        )
    }

    fn ml_public_b64(&self) -> String {
        encode_base64url_v2(ml_key(self).verifying_key().encode().as_slice())
    }

    fn sign(&self, message: &[u8]) -> (String, String) {
        let ed = Ed25519Keypair::from_seed(&self.ed_seed).sign_detached(message);
        let ml = ml_dsa::Signer::try_sign(&ml_key(self), message).expect("ml-dsa sign");
        (
            encode_base64url_v2(ed.as_bytes()),
            encode_base64url_v2(ml.encode().as_slice()),
        )
    }
}

fn ml_key(key: &HybridKey) -> ml_dsa::SigningKey<ml_dsa::MlDsa65> {
    ml_dsa::SigningKey::from_seed(&ml_dsa::Seed::from(key.ml_seed))
}

struct TargetSecrets {
    dh_secret: X25519SecretKey,
    kem: MlKem768DecapsulationKey,
}

impl TargetSecrets {
    fn new(seed: u8) -> Self {
        Self {
            dh_secret: X25519SecretKey::from_bytes([seed; 32]),
            kem: MlKem768DecapsulationKey::from_seed(&[seed; 64]),
        }
    }

    fn keys(&self) -> D2dTargetPrivateKeysV2<'_> {
        D2dTargetPrivateKeysV2 {
            identity_dh_secret: &self.dh_secret,
            signed_pre_key_ml_kem: &self.kem,
        }
    }
}

fn uuid(seed: u8) -> Uuid {
    Uuid::from_u128(0x0102_0304_0506_4708_890a_0b0c_0d0e_0000 + u128::from(seed))
}

const OWNER: &str = "user@example.test";
/// Server expiry of the stored test envelope, RFC 3339 as the host receives it.
const EXPIRES_AT: &str = "2026-11-29T00:15:00.000Z";

fn user() -> Uuid {
    uuid(1)
}

fn epoch() -> Uuid {
    uuid(2)
}

fn source_device() -> Uuid {
    uuid(20)
}

fn target_device() -> Uuid {
    uuid(21)
}

fn recovery_request() -> Uuid {
    uuid(30)
}

struct BundleSpec<'a> {
    device_uuid: Uuid,
    device_key: &'a HybridKey,
    identity: Option<&'a HybridKey>,
    identity_dh_public_key_base64_url: String,
    signed_pre_key_ml_kem_public_key_base64_url: String,
    signed_pre_key_id: Uuid,
}

fn device_bundle(spec: &BundleSpec<'_>) -> Value {
    let device_key_id = device_key_id_v2(&user(), &spec.device_uuid, &epoch());
    let mut bundle = json!({
        "version": 2,
        "bundleRevision": 1,
        "deviceKeyId": device_key_id.to_string(),
        "userUuid": user().to_string(),
        "deviceUuid": spec.device_uuid.to_string(),
        "keyEpochId": epoch().to_string(),
        "identityDhPublicKeyBase64Url": spec.identity_dh_public_key_base64_url,
        "signingEd25519PublicKeyBase64Url": spec.device_key.ed_public_b64(),
        "signingMlDsa65PublicKeyBase64Url": spec.device_key.ml_public_b64(),
        "signedPreKeyId": spec.signed_pre_key_id.to_string(),
        "signedPreKeyDhPublicKeyBase64Url": encode_base64url_v2(&[0x22; 32]),
        "signedPreKeyMlKemPublicKeyBase64Url": spec.signed_pre_key_ml_kem_public_key_base64_url,
        "oneTimePreKeys": [],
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
    let (ed25519, ml_dsa) = spec.device_key.sign(&device_preimage);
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
        let (ed25519, ml_dsa) = identity.sign(&account_preimage);
        bundle["accountIdentity"]["signature"] = json!({
            "ed25519Base64Url": ed25519,
            "mlDsa65Base64Url": ml_dsa,
        });
    }
    bundle
}

struct Fixture {
    source_key: HybridKey,
    target_key: HybridKey,
    target_secrets: TargetSecrets,
    source_bundle: Value,
    pending_target_bundle: Value,
    source_active: ActiveDeviceBundleV2,
}

impl Fixture {
    fn new() -> Self {
        let source_key = HybridKey::new(0x20);
        let target_key = HybridKey::new(0x21);
        let target_secrets = TargetSecrets::new(0x31);
        let source_bundle = device_bundle(&BundleSpec {
            device_uuid: source_device(),
            device_key: &source_key,
            identity: Some(&HybridKey::new(0x23)),
            identity_dh_public_key_base64_url: encode_base64url_v2(&[0x24; 32]),
            signed_pre_key_ml_kem_public_key_base64_url: encode_base64url_v2(&[0x25; 1184]),
            signed_pre_key_id: uuid(41),
        });
        let pending_target_bundle = device_bundle(&BundleSpec {
            device_uuid: target_device(),
            device_key: &target_key,
            identity: None,
            identity_dh_public_key_base64_url: encode_base64url_v2(
                target_secrets.dh_secret.public_key().as_bytes(),
            ),
            signed_pre_key_ml_kem_public_key_base64_url: encode_base64url_v2(
                &target_secrets.kem.encapsulation_key().to_bytes(),
            ),
            signed_pre_key_id: uuid(40),
        });
        Self {
            source_active: ActiveDeviceBundleV2::verify(&source_bundle).expect("source bundle"),
            source_key,
            target_key,
            target_secrets,
            source_bundle,
            pending_target_bundle,
        }
    }

    /// The `GET /api/messaging/devices/{deviceId}/approve` wire object: the seven
    /// server fields, built literally (no client helper shapes it).
    fn approve_record(&self) -> Value {
        self.approve_record_for(&self.pending_target_bundle)
    }

    /// A genuinely signed approve for `pending` (used with a swapped bundle to
    /// show that the key coverage — not the signature — is what catches it).
    fn approve_record_for(&self, pending: &Value) -> Value {
        let pending_bundle =
            fscp_client::v2::PendingDeviceBundleV2::verify(pending).expect("pending bundle");
        let target = DeviceApproveTargetV2::from_pending_facts(pending_bundle.facts());
        let approver = DeviceApproveApproverV2 {
            device_uuid: source_device(),
            key_epoch_id: epoch(),
            status: DeviceApproveApproverStatusV2::Active,
        };
        struct Signer<'a>(&'a HybridKey);
        impl DeviceApproveSignerV2 for Signer<'_> {
            fn sign_device_approve(&self, preimage: &str) -> Result<DeviceApproveHalvesV2, String> {
                let (ed25519_base64_url, ml_dsa65_base64_url) = self.0.sign(preimage.as_bytes());
                Ok(DeviceApproveHalvesV2 {
                    ed25519_base64_url,
                    ml_dsa65_base64_url,
                })
            }
        }
        let record = build_device_approve_v2(
            &DeviceApproveInputV2 {
                user_uuid: user(),
                key_epoch_id: epoch(),
                new_device: &target,
                approving_device: &approver,
            },
            &Signer(&self.source_key),
        )
        .expect("approve");
        json!({
            "approvingDeviceUuid": record.payload.approving_device_uuid.to_string(),
            "newDeviceKeyId": record.payload.new_device_key_id.to_string(),
            "newDeviceSigningEd25519PublicKeyBase64Url":
                record.payload.new_device_signing_ed25519_public_key_base64_url,
            "newDeviceSigningMlDsa65PublicKeyBase64Url":
                record.payload.new_device_signing_ml_dsa_65_public_key_base64_url,
            "approvalSignatureBase64Url": record.signature.ed25519_base64_url,
            "approvalMlDsa65SignatureBase64Url": record.signature.ml_dsa65_base64_url,
            "approvedAt": "2026-11-29T00:00:00.000Z",
        })
    }

    fn active_bundle(&self, device_uuid: Uuid) -> Value {
        if device_uuid == source_device() {
            return self.source_bundle.clone();
        }
        // The target's active bundle wraps to the same keys the tests hold.
        let target_secrets = &self.target_secrets;
        device_bundle(&BundleSpec {
            device_uuid,
            device_key: &self.target_key,
            identity: Some(&self.target_key),
            identity_dh_public_key_base64_url: encode_base64url_v2(
                target_secrets.dh_secret.public_key().as_bytes(),
            ),
            signed_pre_key_ml_kem_public_key_base64_url: encode_base64url_v2(
                &target_secrets.kem.encapsulation_key().to_bytes(),
            ),
            signed_pre_key_id: uuid(42),
        })
    }

    fn epoch_inputs<'a>(
        &self,
        roots: &'a [RootKey],
        identity: &'a [Vec<u8>; 4],
        sessions: &'a [Value],
    ) -> Vec<D2dEpochInputV2<'a>> {
        vec![D2dEpochInputV2 {
            key_epoch_id: epoch(),
            root_key: &roots[0],
            identity: fscp_client::v2::BackupAccountIdentityKeysV2 {
                ed25519_private_key: &identity[0],
                ml_dsa65_private_key: &identity[1],
                ed25519_public_key: &identity[2],
                ml_dsa65_public_key: &identity[3],
            },
            conversation_sessions: sessions,
        }]
    }
}

struct EnvelopeSigner<'a>(&'a HybridKey);

impl D2dRecoverySignerV2 for EnvelopeSigner<'_> {
    fn signing_public_key(&self) -> D2dSignatureHalvesV2 {
        D2dSignatureHalvesV2 {
            ed25519_base64_url: self.0.ed_public_b64(),
            ml_dsa65_base64_url: self.0.ml_public_b64(),
        }
    }

    fn sign_recovery_envelope(&self, preimage: &[u8]) -> Result<D2dSignatureHalvesV2, String> {
        let (ed25519_base64_url, ml_dsa65_base64_url) = self.0.sign(preimage);
        Ok(D2dSignatureHalvesV2 {
            ed25519_base64_url,
            ml_dsa65_base64_url,
        })
    }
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

// ---------------------------------------------------------------------------
// Test doubles
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct HostError(&'static str);

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "host: {}", self.0)
    }
}

impl std::error::Error for HostError {}

#[derive(Default)]
struct FakeDevices {
    bundles: HashMap<(Uuid, Uuid), FscpV2DeviceBundleV2>,
    approve: HashMap<(Uuid, Uuid), Value>,
}

impl FakeDevices {
    fn put_bundle(&mut self, device_uuid: Uuid, bundle: Value, status: FscpV2StoredDeviceStatus) {
        self.bundles.insert(
            (epoch(), device_uuid),
            FscpV2DeviceBundleV2 { bundle, status },
        );
    }
}

impl FscpV2D2dDevicesApi for FakeDevices {
    fn get_device_bundle(
        &self,
        key_epoch_id: &Uuid,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<FscpV2DeviceBundleV2>, TransportError>> {
        ready(Ok(self
            .bundles
            .get(&(*key_epoch_id, *device_uuid))
            .cloned()))
    }

    fn get_approve_record(
        &self,
        key_epoch_id: &Uuid,
        device_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<Value>, TransportError>> {
        ready(Ok(self
            .approve
            .get(&(*key_epoch_id, *device_uuid))
            .cloned()))
    }
}

#[derive(Default)]
struct FakeD2dApi {
    incoming: Option<FscpV2D2dStoredEnvelopeV2>,
    posted: std::cell::RefCell<Vec<(Uuid, Value, Option<String>)>>,
}

impl FscpV2D2dApi for FakeD2dApi {
    fn post_recovery_envelope(
        &self,
        _key_epoch_id: &Uuid,
        target_device_uuid: &Uuid,
        envelope: &Value,
        trusted_device_approval_token: Option<&str>,
    ) -> impl Future<Output = Result<FscpV2D2dReceiptV2, TransportError>> {
        self.posted.borrow_mut().push((
            *target_device_uuid,
            envelope.clone(),
            trusted_device_approval_token.map(str::to_owned),
        ));
        ready(Ok(FscpV2D2dReceiptV2 {
            recovery_request_id: recovery_request(),
            expires_at: "2026-11-29T00:15:00.000Z".into(),
        }))
    }

    fn get_recovery_envelope(
        &self,
        _key_epoch_id: &Uuid,
        _device_uuid: &Uuid,
    ) -> impl Future<Output = Result<Option<FscpV2D2dStoredEnvelopeV2>, TransportError>> {
        ready(Ok(self.incoming.clone()))
    }
}

#[derive(Default)]
struct MemoryEnvelopeStore {
    pending: Option<FscpV2D2dStoredEnvelopeV2>,
    puts: usize,
    clears: usize,
}

impl FscpV2D2dEnvelopeStore for MemoryEnvelopeStore {
    type Error = HostError;

    fn get_pending_envelope(
        &self,
        _owner_norm: &str,
    ) -> impl Future<Output = Result<Option<FscpV2D2dStoredEnvelopeV2>, Self::Error>> {
        ready(Ok(self.pending.clone()))
    }

    fn put_pending_envelope(
        &mut self,
        _owner_norm: &str,
        envelope: &FscpV2D2dStoredEnvelopeV2,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.pending = Some(envelope.clone());
        self.puts += 1;
        ready(Ok(()))
    }

    fn clear_pending_envelope(
        &mut self,
        _owner_norm: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> {
        self.pending = None;
        self.clears += 1;
        ready(Ok(()))
    }
}

#[derive(Default)]
struct RecordingVault {
    applied: Vec<Vec<Uuid>>,
    fail: bool,
}

impl FscpV2D2dRecoveryVault for RecordingVault {
    type Error = HostError;

    fn apply_recovered_epochs(
        &mut self,
        _owner_norm: &str,
        epochs: &[D2dEpochMaterialV2],
    ) -> impl Future<Output = Result<(), Self::Error>> {
        if self.fail {
            return ready(Err(HostError("vault refused")));
        }
        // One call for the whole set: a partial set can never be written.
        self.applied
            .push(epochs.iter().map(|epoch| epoch.key_epoch_id).collect());
        ready(Ok(()))
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn target_lookup() -> FscpV2D2dTargetLookupV2<'static> {
    FscpV2D2dTargetLookupV2 {
        owner_user_uuid: OWNER,
        user_uuid: user(),
        key_epoch_id: epoch(),
        target_device_uuid: target_device(),
        target_device_key_id: device_key_id_v2(&user(), &target_device(), &epoch()),
    }
}

fn expectation() -> D2dTargetExpectationV2 {
    D2dTargetExpectationV2 {
        user_uuid: user(),
        device_uuid: target_device(),
        device_key_id: device_key_id_v2(&user(), &target_device(), &epoch()),
        recovery_request_id: recovery_request(),
        source_device_uuid: source_device(),
        expires_at_unix_seconds: expires_unix(),
        now_unix_seconds: expires_unix() - 1,
    }
}

/// Unix second of the fixture expiry: the same RFC 3339 the host parses, so the
/// fixture cannot drift from the boundary the tests assert.
fn expires_unix() -> i64 {
    time::OffsetDateTime::parse(EXPIRES_AT, &time::format_description::well_known::Rfc3339)
        .expect("fixture expiry")
        .unix_timestamp()
}

fn seal() -> D2dSealParamsV2 {
    D2dSealParamsV2 {
        salt: [0x51; 32],
        nonce: [0x52; 24],
    }
}

/// Build a real envelope for the token/apply paths.
fn built_envelope(fixture: &Fixture, target: &D2dTargetV2) -> Value {
    let roots = [RootKey::from_bytes([0x81; 32])];
    let identity = [
        vec![0x81_u8; 64],
        vec![0x82_u8; 4032],
        vec![0x83_u8; 32],
        vec![0x84_u8; 1952],
    ];
    let sessions = vec![json!({
        "ownDeviceUuid": target_device().to_string(),
        "conversationUuid": uuid(9).to_string(),
        "peerUserUuid": user().to_string(),
        "peerDeviceUuid": source_device().to_string(),
        "sessionIdBase64Url": encode_base64url_v2(&[0x90; 32]),
        "initiatorDeviceUuid": source_device().to_string(),
        "initiatorKeyEpochId": epoch().to_string(),
        "responderKeyEpochId": epoch().to_string(),
        "ratchetStateBase64Url": encode_base64url_v2(
            &canonical_json_v2_bytes(&json!({
                "version": 2,
                "sessionIdBase64Url": encode_base64url_v2(&[0x90; 32]),
                "initiatorDeviceUuid": source_device().to_string(),
                "initiatorKeyEpochId": epoch().to_string(),
                "responderKeyEpochId": epoch().to_string(),
                "rootKey": encode_base64url_v2(&[0x61; 32]),
                "dhSelfPrivate": encode_base64url_v2(&[0x62; 32]),
                "dhSelfPublic": encode_base64url_v2(&[0x63; 32]),
                "dhPeerPublic": encode_base64url_v2(&[0x64; 32]),
                "sendChainKey": encode_base64url_v2(&[0x65; 32]),
                "recvChainKey": encode_base64url_v2(&[0x66; 32]),
                "sendN": 0,
                "recvN": 0,
                "pn": 0,
                "skipped": [],
            }))
            .expect("state canonical")
        ),
    })];
    let epochs = fixture.epoch_inputs(&roots, &identity, &sessions);
    let confirmation = D2dUserConfirmationV2::confirmed(target.fingerprint(user()).hex);
    let input = fscp_client::v2::D2dBuildInputV2 {
        recovery_request_id: recovery_request(),
        user_uuid: user(),
        source_device_uuid: source_device(),
        target,
        confirmation: Some(&confirmation),
        epochs: &epochs,
        seal: &seal(),
    };
    fscp_client::v2::build_d2d_recovery_v2(
        &input,
        &EnvelopeSigner(&fixture.source_key),
        &mut SeedRandom,
    )
    .expect("build")
    .into_envelope()
}

fn pending_world() -> (Fixture, FakeDevices) {
    let fixture = Fixture::new();
    let mut devices = FakeDevices::default();
    devices.put_bundle(
        target_device(),
        fixture.pending_target_bundle.clone(),
        FscpV2StoredDeviceStatus::Pending,
    );
    devices.put_bundle(
        source_device(),
        fixture.source_bundle.clone(),
        FscpV2StoredDeviceStatus::Active,
    );
    devices
        .approve
        .insert((epoch(), target_device()), fixture.approve_record());
    (fixture, devices)
}

// ---------------------------------------------------------------------------
// Source side
// ---------------------------------------------------------------------------

#[test]
fn pending_target_resolves_from_the_approve_record() {
    let (_fixture, devices) = pending_world();
    let target = block_on(prepare_d2d_target_v2::<_, HostError>(
        &devices,
        &target_lookup(),
    ))
    .expect("target resolves");
    assert!(matches!(
        target.approval(),
        D2dTargetApprovalV2::Pending { .. }
    ));
    let fingerprint = target.fingerprint(user());
    assert_eq!(fingerprint.hex.len(), 64);
    assert_eq!(fingerprint.device_uuid, target_device());
    assert_eq!(
        fingerprint.device_key_id,
        device_key_id_v2(&user(), &target_device(), &epoch())
    );
    assert!(fingerprint.text().contains(&fingerprint.hex));
}

#[test]
fn pending_target_without_an_approve_record_requires_an_approve() {
    // `None` means "not approved yet": the source must approve the target first,
    // so D2D reports `ApprovalRequired` (never an unverified wrap).
    let fixture = Fixture::new();
    let mut devices = FakeDevices::default();
    devices.put_bundle(
        target_device(),
        fixture.pending_target_bundle.clone(),
        FscpV2StoredDeviceStatus::Pending,
    );
    let error = block_on(prepare_d2d_target_v2::<_, HostError>(
        &devices,
        &target_lookup(),
    ))
    .expect_err("no approve record");
    assert_eq!(
        error.to_string(),
        "d2d: a pending target requires an approve record"
    );
    assert!(matches!(
        error,
        FscpV2D2dError::D2d(fscp_client::v2::D2dRecoveryError::ApprovalRequired)
    ));
}

#[test]
fn swapped_approval_signature_is_rejected_by_the_source() {
    let (fixture, mut devices) = pending_world();
    let mut record = fixture.approve_record();
    record["approvalSignatureBase64Url"] = json!(encode_base64url_v2(&[0x42_u8; 64]));
    devices.approve.insert((epoch(), target_device()), record);
    let error = block_on(prepare_d2d_target_v2::<_, HostError>(
        &devices,
        &target_lookup(),
    ))
    .expect_err("swapped signature");
    assert!(
        matches!(
            error,
            FscpV2D2dError::D2d(fscp_client::v2::D2dRecoveryError::Approve(
                fscp_client::v2::DeviceApproveError::SignatureRejected(_)
            ))
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn approve_for_other_signing_keys_is_rejected_by_the_source() {
    // A *genuinely signed* approve for a different key set of the same device:
    // the signature verifies, yet the approve does not cover the pending bundle
    // the source is about to wrap to.
    let (fixture, mut devices) = pending_world();
    let swapped_pending = device_bundle(&BundleSpec {
        device_uuid: target_device(),
        device_key: &HybridKey::new(0x99),
        identity: None,
        identity_dh_public_key_base64_url: encode_base64url_v2(
            fixture.target_secrets.dh_secret.public_key().as_bytes(),
        ),
        signed_pre_key_ml_kem_public_key_base64_url: encode_base64url_v2(
            &fixture.target_secrets.kem.encapsulation_key().to_bytes(),
        ),
        signed_pre_key_id: uuid(40),
    });
    let approve = fixture.approve_record_for(&swapped_pending);
    devices.put_bundle(
        target_device(),
        fixture.pending_target_bundle.clone(),
        FscpV2StoredDeviceStatus::Pending,
    );
    devices.approve.insert((epoch(), target_device()), approve);
    let error = block_on(prepare_d2d_target_v2::<_, HostError>(
        &devices,
        &target_lookup(),
    ))
    .expect_err("approve covers other keys");
    assert!(
        matches!(
            error,
            FscpV2D2dError::D2d(fscp_client::v2::D2dRecoveryError::Approve(
                fscp_client::v2::DeviceApproveError::TargetMismatch(
                    "newDeviceSigningEd25519PublicKey"
                )
            ))
        ),
        "unexpected error: {error:?}"
    );
}

#[test]
fn debug_redacts_the_approval_token() {
    const SECRET: &str = "tok-SECRET-123";
    let stored = FscpV2D2dStoredEnvelopeV2 {
        envelope: json!({ "version": 2 }),
        source_device_uuid: source_device(),
        recovery_request_id: recovery_request(),
        expires_at: "2026-11-29T00:15:00.000Z".into(),
        trusted_device_approval_token: Some(SECRET.to_owned()),
    };
    let rendered = format!("{stored:?}");
    assert!(
        !rendered.contains(SECRET),
        "the approve token must not reach a log line: {rendered}"
    );
    assert!(rendered.contains("trusted_device_approval_token: Some(\"<redacted>\")"));
    // Without a token the field renders as `None` and carries nothing.
    let no_token = FscpV2D2dStoredEnvelopeV2 {
        trusted_device_approval_token: None,
        ..stored
    };
    assert!(format!("{no_token:?}").contains("trusted_device_approval_token: None"));
}

#[test]
fn pending_target_without_an_approver_bundle_falls_back_to_the_phrase() {
    let fixture = Fixture::new();
    let mut devices = FakeDevices::default();
    devices.put_bundle(
        target_device(),
        fixture.pending_target_bundle.clone(),
        FscpV2StoredDeviceStatus::Pending,
    );
    devices
        .approve
        .insert((epoch(), target_device()), fixture.approve_record());
    // The approver is not in the registry: nothing anchors the target's keys.
    let error = block_on(prepare_d2d_target_v2::<_, HostError>(
        &devices,
        &target_lookup(),
    ))
    .expect_err("no approver");
    assert_eq!(
        error.to_string(),
        "d2d: recovery phrase only (recovery_phrase_target_not_approved)"
    );
}

#[test]
fn revoked_target_is_rejected() {
    let fixture = Fixture::new();
    let mut devices = FakeDevices::default();
    devices.put_bundle(
        target_device(),
        fixture.pending_target_bundle.clone(),
        FscpV2StoredDeviceStatus::Revoked,
    );
    let error = block_on(prepare_d2d_target_v2::<_, HostError>(
        &devices,
        &target_lookup(),
    ))
    .expect_err("revoked");
    assert!(matches!(
        error,
        FscpV2D2dError::D2d(fscp_client::v2::D2dRecoveryError::EnvelopeRejected(
            "target device is revoked"
        ))
    ));
}

#[test]
fn active_target_resolves_without_an_approve_record() {
    let fixture = Fixture::new();
    let mut devices = FakeDevices::default();
    devices.put_bundle(
        target_device(),
        fixture.active_bundle(target_device()),
        FscpV2StoredDeviceStatus::Active,
    );
    let target = block_on(prepare_d2d_target_v2::<_, HostError>(
        &devices,
        &target_lookup(),
    ))
    .expect("active target");
    assert_eq!(target.approval(), D2dTargetApprovalV2::Active);
}

#[test]
fn send_refuses_an_automatic_approve_and_posts_nothing() {
    let (fixture, devices) = pending_world();
    let target = block_on(prepare_d2d_target_v2::<_, HostError>(
        &devices,
        &target_lookup(),
    ))
    .expect("target");
    let roots = [RootKey::from_bytes([0x81; 32])];
    let identity = [
        vec![0x81_u8; 64],
        vec![0x82_u8; 4032],
        vec![0x83_u8; 32],
        vec![0x84_u8; 1952],
    ];
    let epochs = fixture.epoch_inputs(&roots, &identity, &[]);
    let api = FakeD2dApi::default();
    let input = FscpV2D2dSendV2 {
        owner_user_uuid: OWNER,
        user_uuid: user(),
        key_epoch_id: epoch(),
        source_device_uuid: source_device(),
        recovery_request_id: recovery_request(),
        target: &target,
        confirmation: None,
        epochs: &epochs,
        seal: &seal(),
        trusted_device_approval_token: Some("token"),
    };
    let error = block_on(send_d2d_recovery_v2::<_, _, _, HostError>(
        &api,
        &input,
        &EnvelopeSigner(&fixture.source_key),
        &mut SeedRandom,
    ))
    .expect_err("automatic approve");
    assert!(matches!(
        error,
        FscpV2D2dError::D2d(fscp_client::v2::D2dRecoveryError::ConfirmationRequired)
    ));
    assert!(api.posted.borrow().is_empty());
}

#[test]
fn send_posts_a_confirmed_envelope() {
    let (fixture, devices) = pending_world();
    let target = block_on(prepare_d2d_target_v2::<_, HostError>(
        &devices,
        &target_lookup(),
    ))
    .expect("target");
    let confirmation = D2dUserConfirmationV2::confirmed(target.fingerprint(user()).hex);
    let roots = [RootKey::from_bytes([0x81; 32])];
    let identity = [
        vec![0x81_u8; 64],
        vec![0x82_u8; 4032],
        vec![0x83_u8; 32],
        vec![0x84_u8; 1952],
    ];
    let epochs = fixture.epoch_inputs(&roots, &identity, &[]);
    let api = FakeD2dApi::default();
    let input = FscpV2D2dSendV2 {
        owner_user_uuid: OWNER,
        user_uuid: user(),
        key_epoch_id: epoch(),
        source_device_uuid: source_device(),
        recovery_request_id: recovery_request(),
        target: &target,
        confirmation: Some(&confirmation),
        epochs: &epochs,
        seal: &seal(),
        trusted_device_approval_token: Some("token"),
    };
    let receipt = block_on(send_d2d_recovery_v2::<_, _, _, HostError>(
        &api,
        &input,
        &EnvelopeSigner(&fixture.source_key),
        &mut SeedRandom,
    ))
    .expect("send");
    assert_eq!(receipt.recovery_request_id, recovery_request());
    assert!(!receipt.expires_at.is_empty());
}

// ---------------------------------------------------------------------------
// Target side
// ---------------------------------------------------------------------------

#[test]
fn fetch_keeps_the_envelope_and_an_empty_registry_clears_it() {
    let fixture = Fixture::new();
    let target = block_on(prepare_d2d_target_v2::<_, HostError>(
        &{
            let mut devices = FakeDevices::default();
            devices.put_bundle(
                target_device(),
                fixture.active_bundle(target_device()),
                FscpV2StoredDeviceStatus::Active,
            );
            devices
        },
        &target_lookup(),
    ))
    .expect("target");
    let envelope = built_envelope(&fixture, &target);
    let api = FakeD2dApi {
        incoming: Some(FscpV2D2dStoredEnvelopeV2 {
            envelope,
            source_device_uuid: source_device(),
            recovery_request_id: recovery_request(),
            expires_at: EXPIRES_AT.into(),
            trusted_device_approval_token: Some("token".into()),
        }),
        posted: std::cell::RefCell::new(Vec::new()),
    };
    let mut store = MemoryEnvelopeStore::default();
    let stored = block_on(fetch_d2d_recovery_envelope_v2(
        &api,
        &mut store,
        OWNER,
        &epoch(),
        &target_device(),
    ))
    .expect("fetch")
    .expect("envelope");
    assert_eq!(
        stored.trusted_device_approval_token.as_deref(),
        Some("token")
    );
    assert_eq!(store.puts, 1);
    assert!(store.pending.is_some());

    let empty = FakeD2dApi::default();
    let none = block_on(fetch_d2d_recovery_envelope_v2(
        &empty,
        &mut store,
        OWNER,
        &epoch(),
        &target_device(),
    ))
    .expect("fetch empty");
    assert!(none.is_none());
    assert!(store.pending.is_none());
    assert_eq!(store.clears, 1);
}

#[test]
fn apply_writes_the_whole_epoch_set_once_and_clears_the_envelope() {
    let fixture = Fixture::new();
    let target = block_on(prepare_d2d_target_v2::<_, HostError>(
        &{
            let mut devices = FakeDevices::default();
            devices.put_bundle(
                target_device(),
                fixture.active_bundle(target_device()),
                FscpV2StoredDeviceStatus::Active,
            );
            devices
        },
        &target_lookup(),
    ))
    .expect("target");
    let mut store = MemoryEnvelopeStore {
        pending: Some(FscpV2D2dStoredEnvelopeV2 {
            envelope: built_envelope(&fixture, &target),
            source_device_uuid: source_device(),
            recovery_request_id: recovery_request(),
            expires_at: EXPIRES_AT.into(),
            trusted_device_approval_token: None,
        }),
        puts: 0,
        clears: 0,
    };
    let mut vault = RecordingVault::default();
    let outcome = block_on(apply_d2d_recovery_v2(
        &mut store,
        &mut vault,
        OWNER,
        &fixture.source_active,
        &expectation(),
        expires_unix() - 1,
        &fixture.target_secrets.keys(),
    ))
    .expect("apply");
    assert_eq!(
        outcome,
        FscpV2D2dApplyOutcomeV2::Applied {
            recovery_request_id: recovery_request(),
            epochs_applied: 1,
            envelope_cleared: true,
        }
    );
    assert_eq!(vault.applied, vec![vec![epoch()]]);
    assert!(store.pending.is_none());
}

#[test]
fn apply_applies_nothing_when_the_vault_fails() {
    let fixture = Fixture::new();
    let target = block_on(prepare_d2d_target_v2::<_, HostError>(
        &{
            let mut devices = FakeDevices::default();
            devices.put_bundle(
                target_device(),
                fixture.active_bundle(target_device()),
                FscpV2StoredDeviceStatus::Active,
            );
            devices
        },
        &target_lookup(),
    ))
    .expect("target");
    let mut store = MemoryEnvelopeStore {
        pending: Some(FscpV2D2dStoredEnvelopeV2 {
            envelope: built_envelope(&fixture, &target),
            source_device_uuid: source_device(),
            recovery_request_id: recovery_request(),
            expires_at: EXPIRES_AT.into(),
            trusted_device_approval_token: None,
        }),
        puts: 0,
        clears: 0,
    };
    let mut vault = RecordingVault {
        applied: Vec::new(),
        fail: true,
    };
    let error = block_on(apply_d2d_recovery_v2(
        &mut store,
        &mut vault,
        OWNER,
        &fixture.source_active,
        &expectation(),
        expires_unix() - 1,
        &fixture.target_secrets.keys(),
    ))
    .expect_err("vault refused");
    assert!(matches!(error, FscpV2D2dError::Storage(_)));
    assert!(vault.applied.is_empty(), "no epoch may be written");
    assert!(store.pending.is_some(), "the envelope survives for a retry");
    assert_eq!(store.clears, 0);
}

#[test]
fn apply_rejects_a_foreign_source_signature_without_touching_the_vault() {
    let fixture = Fixture::new();
    let target = block_on(prepare_d2d_target_v2::<_, HostError>(
        &{
            let mut devices = FakeDevices::default();
            devices.put_bundle(
                target_device(),
                fixture.active_bundle(target_device()),
                FscpV2StoredDeviceStatus::Active,
            );
            devices
        },
        &target_lookup(),
    ))
    .expect("target");
    let mut store = MemoryEnvelopeStore {
        pending: Some(FscpV2D2dStoredEnvelopeV2 {
            envelope: built_envelope(&fixture, &target),
            source_device_uuid: source_device(),
            recovery_request_id: recovery_request(),
            expires_at: EXPIRES_AT.into(),
            trusted_device_approval_token: None,
        }),
        puts: 0,
        clears: 0,
    };
    let mut vault = RecordingVault::default();
    // A source bundle with another signing key: the target must not trust the
    // envelope's own `sourceSigningPublicKey`.
    let other_source = device_bundle(&BundleSpec {
        device_uuid: source_device(),
        device_key: &HybridKey::new(0x2a),
        identity: Some(&HybridKey::new(0x23)),
        identity_dh_public_key_base64_url: encode_base64url_v2(&[0x24; 32]),
        signed_pre_key_ml_kem_public_key_base64_url: encode_base64url_v2(&[0x25; 1184]),
        signed_pre_key_id: uuid(41),
    });
    let other_source = ActiveDeviceBundleV2::verify(&other_source).expect("other source");
    let error = block_on(apply_d2d_recovery_v2(
        &mut store,
        &mut vault,
        OWNER,
        &other_source,
        &expectation(),
        expires_unix() - 1,
        &fixture.target_secrets.keys(),
    ))
    .expect_err("foreign source");
    assert!(matches!(
        error,
        FscpV2D2dError::D2d(fscp_client::v2::D2dRecoveryError::EnvelopeRejected(
            "sourceSigningPublicKey"
        ))
    ));
    assert!(vault.applied.is_empty());
    assert!(store.pending.is_some());
}

#[test]
fn apply_without_a_stored_envelope_is_a_no_op() {
    let fixture = Fixture::new();
    let mut store = MemoryEnvelopeStore::default();
    let mut vault = RecordingVault::default();
    let outcome = block_on(apply_d2d_recovery_v2(
        &mut store,
        &mut vault,
        OWNER,
        &fixture.source_active,
        &expectation(),
        expires_unix() - 1,
        &fixture.target_secrets.keys(),
    ))
    .expect("no envelope");
    assert_eq!(outcome, FscpV2D2dApplyOutcomeV2::NoEnvelope);
    assert!(vault.applied.is_empty());
}

#[test]
fn d2d_client_expiry_rejects_at_and_after_the_boundary_without_a_vault_write() {
    let fixture = Fixture::new();
    let target = block_on(prepare_d2d_target_v2::<_, HostError>(
        &{
            let mut devices = FakeDevices::default();
            devices.put_bundle(
                target_device(),
                fixture.active_bundle(target_device()),
                FscpV2StoredDeviceStatus::Active,
            );
            devices
        },
        &target_lookup(),
    ))
    .expect("target");
    let mut store = MemoryEnvelopeStore {
        pending: Some(FscpV2D2dStoredEnvelopeV2 {
            envelope: built_envelope(&fixture, &target),
            source_device_uuid: source_device(),
            recovery_request_id: recovery_request(),
            expires_at: EXPIRES_AT.into(),
            trusted_device_approval_token: None,
        }),
        puts: 0,
        clears: 0,
    };
    let mut vault = RecordingVault::default();
    for now in [expires_unix(), expires_unix() + 1] {
        let error = block_on(apply_d2d_recovery_v2(
            &mut store,
            &mut vault,
            OWNER,
            &fixture.source_active,
            &expectation(),
            now,
            &fixture.target_secrets.keys(),
        ))
        .expect_err("the TTL boundary rejects");
        assert!(matches!(
            error,
            FscpV2D2dError::D2d(D2dRecoveryError::Expired)
        ));
        assert!(vault.applied.is_empty(), "no epoch may be written");
        assert!(store.pending.is_some(), "the envelope survives for a retry");
    }
    assert_eq!(store.clears, 0);
}

#[test]
fn d2d_client_expiry_opens_one_second_before_the_boundary() {
    let fixture = Fixture::new();
    let target = block_on(prepare_d2d_target_v2::<_, HostError>(
        &{
            let mut devices = FakeDevices::default();
            devices.put_bundle(
                target_device(),
                fixture.active_bundle(target_device()),
                FscpV2StoredDeviceStatus::Active,
            );
            devices
        },
        &target_lookup(),
    ))
    .expect("target");
    let mut store = MemoryEnvelopeStore {
        pending: Some(FscpV2D2dStoredEnvelopeV2 {
            envelope: built_envelope(&fixture, &target),
            source_device_uuid: source_device(),
            recovery_request_id: recovery_request(),
            expires_at: EXPIRES_AT.into(),
            trusted_device_approval_token: None,
        }),
        puts: 0,
        clears: 0,
    };
    let mut vault = RecordingVault::default();
    let outcome = block_on(apply_d2d_recovery_v2(
        &mut store,
        &mut vault,
        OWNER,
        &fixture.source_active,
        &expectation(),
        expires_unix() - 1,
        &fixture.target_secrets.keys(),
    ))
    .expect("the TTL boundary is exclusive");
    assert_eq!(
        outcome,
        FscpV2D2dApplyOutcomeV2::Applied {
            recovery_request_id: recovery_request(),
            epochs_applied: 1,
            envelope_cleared: true,
        }
    );
    assert_eq!(vault.applied, vec![vec![epoch()]]);
    assert!(store.pending.is_none());
}

#[test]
fn d2d_client_expiry_rejects_a_malformed_expires_at() {
    let fixture = Fixture::new();
    let target = block_on(prepare_d2d_target_v2::<_, HostError>(
        &{
            let mut devices = FakeDevices::default();
            devices.put_bundle(
                target_device(),
                fixture.active_bundle(target_device()),
                FscpV2StoredDeviceStatus::Active,
            );
            devices
        },
        &target_lookup(),
    ))
    .expect("target");
    let mut store = MemoryEnvelopeStore {
        pending: Some(FscpV2D2dStoredEnvelopeV2 {
            envelope: built_envelope(&fixture, &target),
            source_device_uuid: source_device(),
            recovery_request_id: recovery_request(),
            expires_at: "not-a-timestamp".into(),
            trusted_device_approval_token: None,
        }),
        puts: 0,
        clears: 0,
    };
    let mut vault = RecordingVault::default();
    let error = block_on(apply_d2d_recovery_v2(
        &mut store,
        &mut vault,
        OWNER,
        &fixture.source_active,
        &expectation(),
        expires_unix() - 1,
        &fixture.target_secrets.keys(),
    ))
    .expect_err("malformed expiry");
    assert!(matches!(
        error,
        FscpV2D2dError::D2d(D2dRecoveryError::Malformed("expiresAt"))
    ));
    assert!(vault.applied.is_empty(), "no epoch may be written");
    assert!(store.pending.is_some(), "the envelope survives for a retry");
    assert_eq!(store.clears, 0);
}

#[test]
fn recovery_phrase_reasons_have_stable_codes() {
    assert_eq!(
        D2dRecoveryPhraseReasonV2::TargetApprovalUnavailable.code(),
        "recovery_phrase_target_not_approved"
    );
    assert_eq!(
        D2dRecoveryPhraseReasonV2::EpochTooLarge.code(),
        "recovery_phrase_epoch_too_large"
    );
    assert_eq!(
        D2dRecoveryPhraseReasonV2::TotalStagedTooLarge.code(),
        "recovery_phrase_total_too_large"
    );
    assert_eq!(
        D2dRecoveryPhraseReasonV2::FullSetDoesNotFit.code(),
        "recovery_phrase_full_set_too_large"
    );
}
