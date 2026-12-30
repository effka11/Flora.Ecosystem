//! Consumer golden transcript `message_session_revoked_device_v1_failure`
//! (FSCP.md §Device revocation) — ported from `products/fscp/ts/src/revoked_device_vector.test.ts`.
//!
//! Chain: 1:1 session → decrypt M1 → revoke the sender device → M2 is rejected by
//! the policy layer while the wire remains cryptographically valid. Outbound is
//! then blocked by the FSM until re-handshake. The server-side consumer is
//! `fscp_revoked_device_vectors.rs` in `flora-parity`; the vector is regenerate-only
//! (`python documents/test-vectors/_gen_fscp_revoked_device_v1.py`).

use fscp_crypto::base64url;
use serde_json::Value;

use crate::{
    DecryptFscpWireEnvelopeParams, FscpDeviceBindingStatus, FscpSessionCompromiseReason,
    FscpSessionState, FscpV1ConversationSession, can_send_outbound, create_conversation_session,
    decrypt_fscp_wire_envelope, evaluate_inbound_sender_device, mark_compromised_local,
    note_inbound_decrypted, note_outbound_accepted, re_handshake,
};

const REVOKED_VECTOR: &str =
    include_str!("../../../../../documents/test-vectors/fscp-revoked-device-v1.json");

fn vector() -> Value {
    serde_json::from_str(REVOKED_VECTOR).expect("checked-in vector is valid JSON")
}

fn receiver_private_key(v: &Value) -> Vec<u8> {
    base64url::decode(
        v["keys"]["receiverAgreementPrivateKeyBase64Url"]
            .as_str()
            .expect("receiver agreement private key"),
    )
    .expect("canonical base64url")
}

fn fresh_peer_session(v: &Value) -> FscpV1ConversationSession {
    create_conversation_session(
        v["uuids"]["conversationUuid"]
            .as_str()
            .expect("conversation uuid"),
        v["uuids"]["keyEpochId"].as_str().expect("epoch id"),
        v["uuids"]["senderUserUuid"]
            .as_str()
            .expect("sender user uuid"),
    )
}

fn sender_device_status(v: &Value, set_name: &str) -> Option<FscpDeviceBindingStatus> {
    let sender = v["uuids"]["senderDeviceUuid"]
        .as_str()
        .expect("sender device uuid")
        .to_lowercase();
    v[set_name]
        .as_array()
        .expect("device set array")
        .iter()
        .find(|d| {
            d["deviceUuid"]
                .as_str()
                .expect("device uuid")
                .to_lowercase()
                == sender
        })
        .map(|d| match d["status"].as_str().expect("device status") {
            "Active" => FscpDeviceBindingStatus::Active,
            "Pending" => FscpDeviceBindingStatus::Pending,
            "Revoked" => FscpDeviceBindingStatus::Revoked,
            other => panic!("unexpected device status {other}"),
        })
}

fn decrypt_as_receiver(v: &Value, wire: &str) -> String {
    let key = receiver_private_key(v);
    let plaintext = decrypt_fscp_wire_envelope(&DecryptFscpWireEnvelopeParams {
        wire,
        viewer_user_uuid: v["uuids"]["receiverUserUuid"]
            .as_str()
            .expect("receiver user uuid"),
        agreement_private_key: &key,
        allow_unsigned_legacy: false,
    })
    .expect("vector wire decrypts");
    serde_json::to_string(&plaintext).expect("plaintext serializes")
}

#[test]
fn vector_id_matches_the_compliance_table() {
    let v = vector();
    assert_eq!(
        v["vectorId"].as_str().expect("vectorId"),
        "message_session_revoked_device_v1_failure"
    );
}

#[test]
fn before_revoke_the_peer_accepts_m1_and_becomes_ready() {
    let v = vector();
    let policy = evaluate_inbound_sender_device(
        fresh_peer_session(&v),
        sender_device_status(&v, "deviceSetBeforeRevoke"),
    );
    assert!(policy.accept_inbound);

    let plain_json =
        decrypt_as_receiver(&v, v["messageBeforeRevoke"]["wire"].as_str().expect("wire"));
    assert_eq!(
        plain_json,
        v["messageBeforeRevoke"]["plaintextUtf8"]
            .as_str()
            .expect("plaintext")
    );

    let outcome = note_inbound_decrypted(
        policy.session,
        v["messageBeforeRevoke"]["messageUuid"]
            .as_str()
            .expect("message uuid"),
    );
    assert!(outcome.is_new_message);
    assert_eq!(outcome.session.session_state, FscpSessionState::Ready);
}

#[test]
fn after_revoke_inbound_policy_rejects_m2_and_the_replayed_m1() {
    let v = vector();
    let mut session = note_inbound_decrypted(
        fresh_peer_session(&v),
        v["messageBeforeRevoke"]["messageUuid"]
            .as_str()
            .expect("message uuid"),
    )
    .session;

    let status = sender_device_status(&v, "deviceSetAfterRevoke");
    assert_eq!(status, Some(FscpDeviceBindingStatus::Revoked));

    for wire in [
        v["messageAfterRevoke"]["wire"].as_str().expect("wire"),
        v["messageBeforeRevoke"]["wire"].as_str().expect("wire"),
    ] {
        let policy = evaluate_inbound_sender_device(session, status);
        session = policy.session;
        assert!(!policy.accept_inbound);
        assert!(wire.starts_with(fscp_core::WIRE_PREFIX));
    }
    assert_eq!(session.session_state, FscpSessionState::CompromisedLocal);
    assert_eq!(
        session.compromise_reason,
        Some(FscpSessionCompromiseReason::DeviceRevoked)
    );
}

#[test]
fn outbound_from_the_revoked_device_is_blocked_with_the_golden_error() {
    let v = vector();
    let sender = mark_compromised_local(
        create_conversation_session(
            v["uuids"]["conversationUuid"]
                .as_str()
                .expect("conversation uuid"),
            v["uuids"]["keyEpochId"].as_str().expect("epoch id"),
            v["uuids"]["receiverUserUuid"]
                .as_str()
                .expect("receiver user uuid"),
        ),
        FscpSessionCompromiseReason::DeviceRevoked,
    );
    assert!(!can_send_outbound(&sender));
    let error = note_outbound_accepted(
        sender,
        v["messageAfterRevoke"]["messageUuid"]
            .as_str()
            .expect("message uuid"),
    )
    .expect_err("outbound must be blocked");
    assert_eq!(
        error.to_string(),
        v["expected"]["afterRevoke"]["clientOutboundError"]
            .as_str()
            .expect("golden outbound error")
    );
}

#[test]
fn the_revoked_wire_is_still_cryptographically_valid() {
    let v = vector();
    assert_eq!(
        v["expected"]["afterRevoke"]["cryptoBypassDecrypt"]
            .as_str()
            .expect("crypto bypass flag"),
        "ok"
    );
    let plain_json =
        decrypt_as_receiver(&v, v["messageAfterRevoke"]["wire"].as_str().expect("wire"));
    assert_eq!(
        plain_json,
        v["messageAfterRevoke"]["plaintextUtf8"]
            .as_str()
            .expect("plaintext")
    );
}

#[test]
fn re_handshake_is_the_only_exit_from_compromised_local() {
    let v = vector();
    let compromised = mark_compromised_local(
        fresh_peer_session(&v),
        FscpSessionCompromiseReason::DeviceRevoked,
    );
    let next = re_handshake(compromised, None);
    assert_eq!(next.session_state, FscpSessionState::Uninitialized);
    assert_eq!(next.compromise_reason, None);
    assert!(can_send_outbound(&next));
}
