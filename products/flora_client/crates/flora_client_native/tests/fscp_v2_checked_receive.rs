#![cfg(feature = "fcs2")]

//! Native FCS-2 checked receive (`FCS2-5b`, slice 130b): `NativeV2Stores::receive_dm` enforces
//! the D54 sender-identity check on a fresh wire against the process-local anchors, records the
//! verified account identity after a successful open, and refuses a rebind before anything is
//! written.
//!
//! Every ciphertext and signature is produced and checked by the kernel: the fixtures only
//! supply deterministic key material for two owner-bound stores.

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client_fscp::v2::{
    AccountIdentityPublicV2, FscpV2EstablishedOutboundSessionV2, FscpV2OpenedDmV2,
    FscpV2ReceiveOutcomeV2, FscpV2ReplayStore, FscpV2SessionStore, HandshakeInputV2,
    IdentityBindingVerdictV2, OwnEnvelopeRecipientV2,
};
use flora_client_fscp::v2_material::{
    FscpV2DeviceMaterialPartsV2, FscpV2DeviceMaterialV2, FscpV2OneTimePreKeyPartsV2,
};
use flora_client_native::{
    NativeV2DeviceRef, NativeV2Handshake, NativeV2ReceiveDmRequest, NativeV2SendDmRequest,
    NativeV2SendRecipient, NativeV2SenderDeviceStatus, NativeV2SessionError, NativeV2Stores,
};
use fscp_client::v2::{SenderBundleError, encode_base64url_v2, inbound_replay_keys_v2};
use fscp_core::v2::conversation_uuid_dm_v2;
use serde_json::{Value, json};
use uuid::Uuid;

const A_USER: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const A_DEVICE: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaab";
const A_EPOCH: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaac";
const A_SIGNED_PRE_KEY: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaad";

const B_USER: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const B_DEVICE: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbc";
const B_EPOCH: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbd";
const B_SIGNED_PRE_KEY: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbe";
const B_ONE_TIME_PRE_KEY: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbf";

const CREATED_AT: &str = "2026-12-04T09:10:11.012Z";
const RECEIVED_AT: i64 = 1_765_000_000;

const A_IDENTITY_DH_SECRET: &[u8] = &[0x21; 32];
const A_SIGNING_ED25519_SEED: &[u8] = &[0x22; 32];
const A_SIGNING_ML_DSA_SEED: &[u8] = &[0x23; 32];
const A_SIGNED_PRE_KEY_DH_SECRET: &[u8] = &[0x24; 32];
const A_SIGNED_PRE_KEY_ML_KEM_SEED: &[u8] = &[0x25; 64];
const A_ACCOUNT_ED25519_SEED: &[u8] = &[0x26; 32];
const A_ACCOUNT_ML_DSA_SEED: &[u8] = &[0x27; 32];

const B_IDENTITY_DH_SECRET: &[u8] = &[0x31; 32];
const B_SIGNING_ED25519_SEED: &[u8] = &[0x32; 32];
const B_SIGNING_ML_DSA_SEED: &[u8] = &[0x33; 32];
const B_SIGNED_PRE_KEY_DH_SECRET: &[u8] = &[0x34; 32];
const B_SIGNED_PRE_KEY_ML_KEM_SEED: &[u8] = &[0x35; 64];
const B_ACCOUNT_ED25519_SEED: &[u8] = &[0x36; 32];
const B_ACCOUNT_ML_DSA_SEED: &[u8] = &[0x37; 32];
const B_ONE_TIME_DH_SECRET: &[u8] = &[0x38; 32];
const B_ONE_TIME_ML_KEM_SEED: &[u8] = &[0x39; 64];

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
// Fixtures
// ---------------------------------------------------------------------------

fn uuid(value: &str) -> Uuid {
    Uuid::parse_str(value).expect("uuid")
}

fn a_user() -> Uuid {
    uuid(A_USER)
}

fn a_device() -> Uuid {
    uuid(A_DEVICE)
}

fn a_epoch() -> Uuid {
    uuid(A_EPOCH)
}

fn b_user() -> Uuid {
    uuid(B_USER)
}

fn b_device() -> Uuid {
    uuid(B_DEVICE)
}

fn message_uuid(index: u32) -> Uuid {
    Uuid::parse_str(&format!("0192f3a4-5b6c-7d8e-9f01-{index:012x}")).expect("message uuid")
}

fn import_a(store: &NativeV2Stores) -> Arc<FscpV2DeviceMaterialV2> {
    store
        .import_device_material(FscpV2DeviceMaterialPartsV2 {
            user_uuid: a_user(),
            device_uuid: a_device(),
            key_epoch_id: a_epoch(),
            signed_pre_key_id: uuid(A_SIGNED_PRE_KEY),
            identity_dh_secret_key: A_IDENTITY_DH_SECRET,
            signing_ed25519_secret_key: A_SIGNING_ED25519_SEED,
            signing_ml_dsa_65_seed: A_SIGNING_ML_DSA_SEED,
            signed_pre_key_dh_secret_key: A_SIGNED_PRE_KEY_DH_SECRET,
            signed_pre_key_ml_kem_seed: A_SIGNED_PRE_KEY_ML_KEM_SEED,
            one_time_pre_keys: &[],
            account_identity_ed25519_secret_key: A_ACCOUNT_ED25519_SEED,
            account_identity_ml_dsa_65_seed: A_ACCOUNT_ML_DSA_SEED,
            preview_key: None,
        })
        .expect("initiator material")
}

fn import_b(store: &NativeV2Stores) -> Arc<FscpV2DeviceMaterialV2> {
    let one_time_pre_keys = [FscpV2OneTimePreKeyPartsV2 {
        pre_key_id: uuid(B_ONE_TIME_PRE_KEY),
        dh_secret_key: B_ONE_TIME_DH_SECRET,
        ml_kem_seed: B_ONE_TIME_ML_KEM_SEED,
    }];
    store
        .import_device_material(FscpV2DeviceMaterialPartsV2 {
            user_uuid: b_user(),
            device_uuid: b_device(),
            key_epoch_id: uuid(B_EPOCH),
            signed_pre_key_id: uuid(B_SIGNED_PRE_KEY),
            identity_dh_secret_key: B_IDENTITY_DH_SECRET,
            signing_ed25519_secret_key: B_SIGNING_ED25519_SEED,
            signing_ml_dsa_65_seed: B_SIGNING_ML_DSA_SEED,
            signed_pre_key_dh_secret_key: B_SIGNED_PRE_KEY_DH_SECRET,
            signed_pre_key_ml_kem_seed: B_SIGNED_PRE_KEY_ML_KEM_SEED,
            one_time_pre_keys: &one_time_pre_keys,
            account_identity_ed25519_secret_key: B_ACCOUNT_ED25519_SEED,
            account_identity_ml_dsa_65_seed: B_ACCOUNT_ML_DSA_SEED,
            preview_key: None,
        })
        .expect("responder material")
}

/// Two owner-bound stores, each holding the material of one end of the DM.
struct Endpoints {
    store_a: NativeV2Stores,
    store_b: NativeV2Stores,
    material_a: Arc<FscpV2DeviceMaterialV2>,
    material_b: Arc<FscpV2DeviceMaterialV2>,
}

impl Endpoints {
    fn new() -> Self {
        let store_a = NativeV2Stores::new(A_USER).expect("initiator store");
        let store_b = NativeV2Stores::new(B_USER).expect("responder store");
        let material_a = import_a(&store_a);
        let material_b = import_b(&store_b);
        Self {
            store_a,
            store_b,
            material_a,
            material_b,
        }
    }

    fn initiator_ref(&self) -> NativeV2DeviceRef {
        NativeV2DeviceRef {
            user_uuid: self.material_a.user_uuid(),
            device_uuid: self.material_a.device_uuid(),
            device_key_id: self.material_a.device_key_id(),
        }
    }

    fn responder_ref(&self) -> NativeV2DeviceRef {
        NativeV2DeviceRef {
            user_uuid: self.material_b.user_uuid(),
            device_uuid: self.material_b.device_uuid(),
            device_key_id: self.material_b.device_key_id(),
        }
    }

    fn own_responder(&self) -> OwnEnvelopeRecipientV2 {
        OwnEnvelopeRecipientV2 {
            user_uuid: self.material_b.user_uuid(),
            device_uuid: self.material_b.device_uuid(),
            device_key_id: self.material_b.device_key_id(),
        }
    }

    fn responder_bundle(&self) -> Value {
        self.material_b
            .active_device_bundle()
            .expect("responder active bundle")
    }

    /// Active-bundle copy the sender attaches to a handshake-bearing envelope.
    fn initiator_bundle(&self) -> Value {
        self.material_a
            .active_device_bundle()
            .expect("initiator active bundle")
    }

    /// The account identity the kernel extracts from A's verified sender bundle.
    fn initiator_account_identity(&self) -> AccountIdentityPublicV2 {
        let (ed25519, ml_dsa_65) = self.material_a.account_identity_public();
        AccountIdentityPublicV2::from_public_keys(ed25519, ml_dsa_65)
            .expect("account identity public keys")
    }
}

/// An account identity that is not A's, used to provoke a D54 rebind.
fn foreign_identity() -> AccountIdentityPublicV2 {
    AccountIdentityPublicV2::from_public_keys([0xEE; 32], vec![0xEE; 1952])
        .expect("foreign account identity public keys")
}

/// Encode the kernel handshake back into the wire DTO, so the tests exercise the
/// native decode path instead of copying the struct through.
fn handshake_dto(handshake: &HandshakeInputV2) -> NativeV2Handshake {
    NativeV2Handshake {
        recipient_device_key_id: handshake.recipient_device_key_id,
        recipient_signed_pre_key_id: handshake.recipient_signed_pre_key_id,
        recipient_one_time_pre_key_id: handshake.recipient_one_time_pre_key_id,
        ephemeral_public_key_base64_url: encode_base64url_v2(
            handshake.ephemeral_public_key.as_bytes(),
        ),
        ml_kem_ciphertext_base64_url: encode_base64url_v2(&handshake.ml_kem_ciphertext),
    }
}

fn sent_plaintext() -> Value {
    json!({
        "type": "blocks",
        "version": 2,
        "blocks": [{"kind": "text", "body": "FCS-2 checked receive on the native facade"}],
        "clientCreatedAt": CREATED_AT,
        "frankingKeyBase64Url": null,
    })
}

fn send_request(
    endpoints: &Endpoints,
    established: &FscpV2EstablishedOutboundSessionV2,
    message_uuid: Uuid,
    with_handshake: bool,
) -> NativeV2SendDmRequest {
    NativeV2SendDmRequest {
        conversation_uuid: conversation_uuid_dm_v2(&a_user(), &b_user()),
        key_epoch_id: a_epoch(),
        message_uuid,
        message_key_id: message_uuid,
        sender_user_uuid: a_user(),
        sender_device_uuid: a_device(),
        created_at: CREATED_AT.to_owned(),
        plaintext: sent_plaintext(),
        recipients: vec![NativeV2SendRecipient {
            user_uuid: b_user(),
            device_uuid: b_device(),
            recipient_device_key_id: endpoints.material_b.device_key_id(),
            session_id: established.session_id.clone(),
            handshake: with_handshake.then(|| handshake_dto(&established.handshake)),
        }],
        sender_device_key_bundle: with_handshake.then(|| endpoints.initiator_bundle()),
        frank_tag_base64_url: None,
        sender_devices: vec![endpoints.initiator_ref()],
        receiver_devices: vec![endpoints.responder_ref()],
        sender_other_epoch_devices: Vec::new(),
    }
}

fn receive_request(wire: &str) -> NativeV2ReceiveDmRequest {
    NativeV2ReceiveDmRequest {
        wire: wire.to_owned(),
        sender_user_uuid: a_user(),
        sender_device_uuid: a_device(),
        sender_device_status: NativeV2SenderDeviceStatus::Active,
        sender_epoch_current: true,
        sender_bundle_revision_retained: true,
        received_at_unix_seconds: RECEIVED_AT,
    }
}

/// One fresh A→B wire: a new A session whose envelope announces its handshake and bundle.
struct FreshWire {
    established: FscpV2EstablishedOutboundSessionV2,
    wire: String,
}

fn fresh_wire(endpoints: &mut Endpoints, message_uuid: Uuid) -> FreshWire {
    let bundle = endpoints.responder_bundle();
    let established = block_on(
        endpoints
            .store_a
            .establish_outbound_session(&bundle, Some(B_ONE_TIME_PRE_KEY)),
    )
    .expect("outbound establishment");
    let request = send_request(endpoints, &established, message_uuid, true);
    let wire = block_on(endpoints.store_a.send_dm(request))
        .expect("send")
        .built
        .wire;
    FreshWire { established, wire }
}

fn assert_opened(outcome: FscpV2ReceiveOutcomeV2) -> FscpV2OpenedDmV2 {
    match outcome {
        FscpV2ReceiveOutcomeV2::Opened(opened) => {
            let decoded: Value =
                serde_json::from_str(&opened.opened.plaintext_json).expect("plaintext json");
            assert_eq!(decoded, sent_plaintext());
            opened
        }
        other => panic!("expected Opened, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// First contact records the verified anchor
// ---------------------------------------------------------------------------

#[test]
fn a_pinned_sender_mismatch_is_refused_before_any_write() {
    let mut endpoints = Endpoints::new();
    let fresh = fresh_wire(&mut endpoints, message_uuid(1));

    let mut wrong_user = receive_request(&fresh.wire);
    wrong_user.sender_user_uuid = b_user();
    let error = block_on(endpoints.store_b.receive_dm(wrong_user))
        .expect_err("a wire naming another sender is refused");
    assert!(
        matches!(
            error,
            NativeV2SessionError::Receive(
                flora_client_fscp::v2::FscpV2ReceiveError::SenderMismatch
            )
        ),
        "got {error:?}"
    );
    let mut wrong_device = receive_request(&fresh.wire);
    wrong_device.sender_device_uuid = b_device();
    let error = block_on(endpoints.store_b.receive_dm(wrong_device))
        .expect_err("a wire naming another device is refused");
    assert!(
        matches!(
            error,
            NativeV2SessionError::Receive(
                flora_client_fscp::v2::FscpV2ReceiveError::SenderMismatch
            )
        ),
        "got {error:?}"
    );
    assert!(
        endpoints
            .store_b
            .cached_sender_identity(a_user(), a_epoch())
            .is_none(),
        "a refused pin mismatch records no identity anchor"
    );

    let outcome = block_on(endpoints.store_b.receive_dm(receive_request(&fresh.wire)))
        .expect("matching pins open the same wire");
    assert_opened(outcome);
}

#[test]
fn first_contact_receive_records_the_sender_identity_anchor() {
    let mut endpoints = Endpoints::new();
    let fresh = fresh_wire(&mut endpoints, message_uuid(1));

    let outcome = block_on(endpoints.store_b.receive_dm(receive_request(&fresh.wire)))
        .expect("first-contact receive");
    assert_opened(outcome);

    assert_eq!(
        endpoints
            .store_b
            .cached_sender_identity(a_user(), a_epoch()),
        Some(endpoints.initiator_account_identity()),
        "the verified sender bundle becomes the anchor for the next receive"
    );
}

// ---------------------------------------------------------------------------
// A second fresh handshake stays bound
// ---------------------------------------------------------------------------

#[test]
fn a_second_fresh_handshake_from_the_same_epoch_binds_the_existing_anchor() {
    let mut endpoints = Endpoints::new();

    let first = fresh_wire(&mut endpoints, message_uuid(1));
    assert_opened(
        block_on(endpoints.store_b.receive_dm(receive_request(&first.wire)))
            .expect("first contact"),
    );
    let anchor = endpoints.initiator_account_identity();
    assert_eq!(
        endpoints
            .store_b
            .cached_sender_identity(a_user(), a_epoch()),
        Some(anchor.clone())
    );

    // A second outbound establishment derives a new session, so B answers a fresh handshake:
    // the bundle still carries the recorded identity, D54 must reach `Bound` and store it again
    // unchanged. The mismatch negative lives in the rebind test below.
    let second = fresh_wire(&mut endpoints, message_uuid(2));
    assert_ne!(
        first.established.session_id, second.established.session_id,
        "a fresh establishment derives a new session"
    );
    assert_opened(
        block_on(endpoints.store_b.receive_dm(receive_request(&second.wire)))
            .expect("second fresh handshake"),
    );
    assert_eq!(
        endpoints
            .store_b
            .cached_sender_identity(a_user(), a_epoch()),
        Some(anchor),
        "a bound verdict keeps the recorded anchor"
    );
}

// ---------------------------------------------------------------------------
// D54 rebind rejects before anything is written
// ---------------------------------------------------------------------------

#[test]
fn a_foreign_anchor_refuses_a_fresh_wire_without_writing() {
    let mut endpoints = Endpoints::new();
    let fresh = fresh_wire(&mut endpoints, message_uuid(1));
    let own = endpoints.own_responder();
    let keys = inbound_replay_keys_v2(&fresh.wire, &own).expect("replay keys");

    endpoints
        .store_b
        .record_sender_identity(a_user(), a_epoch(), foreign_identity());

    let error = block_on(endpoints.store_b.receive_dm(receive_request(&fresh.wire)))
        .expect_err("a foreign anchor must reject the sender bundle");
    assert!(
        matches!(
            error,
            NativeV2SessionError::SenderIdentityRebind(SenderBundleError::IdentityRebind)
        ),
        "expected a D54 identity rebind, got {error:?}"
    );

    // The kernel rejects the bundle before session access, so the first-contact answer never
    // runs: no session, no stored result and no consumed ratchet position exist.
    assert!(
        block_on(endpoints.store_b.get_session(
            endpoints.store_b.owner_norm(),
            &fresh.established.session_id
        ))
        .expect("session read")
        .is_none(),
        "a rebind must not answer or store a session"
    );
    assert!(
        block_on(endpoints.store_b.get_stored_inbound(&keys.message))
            .expect("stored read")
            .is_none(),
        "a rebind must not record the wire"
    );
    assert!(
        !block_on(endpoints.store_b.has_ratchet_position(&keys.position)).expect("position read"),
        "a rebind must not consume the ratchet position"
    );
    assert_eq!(
        endpoints
            .store_b
            .cached_sender_identity(a_user(), a_epoch()),
        Some(foreign_identity()),
        "a rejected wire must not overwrite the anchor"
    );

    // Positive control: without the foreign anchor the exact same wire opens, so the rejected
    // attempt left both the wire and the store untouched.
    endpoints.store_b.clear_sender_identities();
    assert_opened(
        block_on(endpoints.store_b.receive_dm(receive_request(&fresh.wire)))
            .expect("positive control receive"),
    );
    assert_eq!(
        endpoints
            .store_b
            .cached_sender_identity(a_user(), a_epoch()),
        Some(endpoints.initiator_account_identity()),
        "the positive control records A's verified identity"
    );
}

// ---------------------------------------------------------------------------
// Replays are decided before the anchors
// ---------------------------------------------------------------------------

#[test]
fn an_exact_replay_returns_the_stored_result_without_consulting_anchors() {
    let mut endpoints = Endpoints::new();
    let fresh = fresh_wire(&mut endpoints, message_uuid(1));
    let own = endpoints.own_responder();
    let keys = inbound_replay_keys_v2(&fresh.wire, &own).expect("replay keys");

    let opened = assert_opened(
        block_on(endpoints.store_b.receive_dm(receive_request(&fresh.wire)))
            .expect("first receive"),
    );
    let stored_before = opened.stored.clone();
    let session_before = block_on(endpoints.store_b.get_session(
        endpoints.store_b.owner_norm(),
        &fresh.established.session_id,
    ))
    .expect("session read")
    .expect("the opened session is stored");

    // A foreign anchor would reject a fresh envelope; a replay is terminal before the anchors,
    // so it must return the stored result and leave the anchor as it is.
    endpoints
        .store_b
        .record_sender_identity(a_user(), a_epoch(), foreign_identity());

    let replay =
        block_on(endpoints.store_b.receive_dm(receive_request(&fresh.wire))).expect("exact replay");
    match replay {
        FscpV2ReceiveOutcomeV2::Stored(stored) => {
            assert_eq!(stored, stored_before);
            let decoded: Value =
                serde_json::from_str(&stored.plaintext_json).expect("plaintext json");
            assert_eq!(decoded, sent_plaintext());
        }
        other => panic!("expected Stored, got {other:?}"),
    }

    // The replay mutated nothing: the session snapshot and the stored result are byte-identical
    // and the anchor was neither consulted nor rewritten.
    let session_after = block_on(endpoints.store_b.get_session(
        endpoints.store_b.owner_norm(),
        &fresh.established.session_id,
    ))
    .expect("session read")
    .expect("the session stays stored");
    assert_eq!(
        session_after, session_before,
        "a replay mutates no session snapshot"
    );
    assert_eq!(
        block_on(endpoints.store_b.get_stored_inbound(&keys.message))
            .expect("stored read")
            .expect("the stored result stays recorded"),
        stored_before
    );
    assert_eq!(
        endpoints
            .store_b
            .cached_sender_identity(a_user(), a_epoch()),
        Some(foreign_identity()),
        "a replay neither consults nor rewrites the anchor"
    );
}

// ---------------------------------------------------------------------------
// A bundle-less follow-up skips the identity check
// ---------------------------------------------------------------------------

#[test]
fn a_follow_up_without_a_sender_bundle_opens() {
    let mut endpoints = Endpoints::new();
    let fresh = fresh_wire(&mut endpoints, message_uuid(1));
    assert_opened(
        block_on(endpoints.store_b.receive_dm(receive_request(&fresh.wire)))
            .expect("first contact"),
    );

    // The wire carries neither a handshake nor its bundle, so D54 has nothing to check: a
    // foreign anchor must not gate or be rewritten by the bundle-less path.
    endpoints
        .store_b
        .record_sender_identity(a_user(), a_epoch(), foreign_identity());

    let second = send_request(&endpoints, &fresh.established, message_uuid(2), false);
    let wire = block_on(endpoints.store_a.send_dm(second))
        .expect("follow-up send")
        .built
        .wire;
    assert_opened(
        block_on(endpoints.store_b.receive_dm(receive_request(&wire))).expect("follow-up receive"),
    );
    assert_eq!(
        endpoints
            .store_b
            .cached_sender_identity(a_user(), a_epoch()),
        Some(foreign_identity()),
        "a bundle-less wire neither consults nor rewrites the anchor"
    );
}

// ---------------------------------------------------------------------------
// receive_dm_with_identity returns the D54 verdict alongside the outcome
// ---------------------------------------------------------------------------

#[test]
fn receive_dm_with_identity_reports_first_contact_and_the_verified_identity() {
    let mut endpoints = Endpoints::new();
    let fresh = fresh_wire(&mut endpoints, message_uuid(1));

    let received = block_on(
        endpoints
            .store_b
            .receive_dm_with_identity(receive_request(&fresh.wire)),
    )
    .expect("first-contact checked receive");
    assert_eq!(
        received.identity,
        Some(IdentityBindingVerdictV2::FirstContact)
    );
    assert_eq!(
        received.account_identity,
        Some(endpoints.initiator_account_identity())
    );
    assert_opened(received.outcome);
}

#[test]
fn receive_dm_with_identity_binds_the_recorded_anchor() {
    let mut endpoints = Endpoints::new();

    let first = fresh_wire(&mut endpoints, message_uuid(1));
    let first_received = block_on(
        endpoints
            .store_b
            .receive_dm_with_identity(receive_request(&first.wire)),
    )
    .expect("first contact");
    assert_eq!(
        first_received.identity,
        Some(IdentityBindingVerdictV2::FirstContact)
    );

    // A second outbound establishment derives a new session; the bundle still carries the
    // recorded identity, so D54 must reach `Bound` and report it again.
    let second = fresh_wire(&mut endpoints, message_uuid(2));
    let second_received = block_on(
        endpoints
            .store_b
            .receive_dm_with_identity(receive_request(&second.wire)),
    )
    .expect("second fresh handshake");
    assert_eq!(
        second_received.identity,
        Some(IdentityBindingVerdictV2::Bound)
    );
    assert_eq!(
        second_received.account_identity,
        Some(endpoints.initiator_account_identity())
    );
    assert_opened(second_received.outcome);
}

#[test]
fn receive_dm_with_identity_returns_no_identity_for_a_replay() {
    let mut endpoints = Endpoints::new();
    let fresh = fresh_wire(&mut endpoints, message_uuid(1));
    assert_opened(
        block_on(
            endpoints
                .store_b
                .receive_dm_with_identity(receive_request(&fresh.wire)),
        )
        .expect("first receive")
        .outcome,
    );

    let replay = block_on(
        endpoints
            .store_b
            .receive_dm_with_identity(receive_request(&fresh.wire)),
    )
    .expect("exact replay");
    assert!(
        matches!(&replay.outcome, FscpV2ReceiveOutcomeV2::Stored(_)),
        "expected Stored, got {:?}",
        replay.outcome
    );
    assert_eq!(replay.identity, None);
    assert_eq!(replay.account_identity, None);
}

#[test]
fn receive_dm_with_identity_returns_no_identity_for_a_bundle_less_wire() {
    let mut endpoints = Endpoints::new();
    let fresh = fresh_wire(&mut endpoints, message_uuid(1));
    assert_opened(
        block_on(
            endpoints
                .store_b
                .receive_dm_with_identity(receive_request(&fresh.wire)),
        )
        .expect("first contact")
        .outcome,
    );

    let second = send_request(&endpoints, &fresh.established, message_uuid(2), false);
    let wire = block_on(endpoints.store_a.send_dm(second))
        .expect("follow-up send")
        .built
        .wire;
    let received = block_on(
        endpoints
            .store_b
            .receive_dm_with_identity(receive_request(&wire)),
    )
    .expect("bundle-less follow-up");
    assert_eq!(received.identity, None);
    assert_eq!(received.account_identity, None);
    assert_opened(received.outcome);
}

#[test]
fn receive_dm_with_identity_refuses_a_rebind() {
    let mut endpoints = Endpoints::new();
    let fresh = fresh_wire(&mut endpoints, message_uuid(1));

    endpoints
        .store_b
        .record_sender_identity(a_user(), a_epoch(), foreign_identity());
    let error = block_on(
        endpoints
            .store_b
            .receive_dm_with_identity(receive_request(&fresh.wire)),
    )
    .expect_err("a foreign anchor must reject the sender bundle");
    assert!(
        matches!(
            error,
            NativeV2SessionError::SenderIdentityRebind(SenderBundleError::IdentityRebind)
        ),
        "expected a D54 identity rebind, got {error:?}"
    );
    assert_eq!(
        endpoints
            .store_b
            .cached_sender_identity(a_user(), a_epoch()),
        Some(foreign_identity()),
        "a rejected wire must not overwrite the anchor"
    );
}
