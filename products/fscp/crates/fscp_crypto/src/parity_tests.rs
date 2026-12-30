//! Parity tests against vectors produced by the TypeScript SoT (`products/fscp/ts`).
//!
//! Every expected value is either a checked-in vector from `documents/test-vectors/`
//! or a libsodium known answer taken from the same library the SoT runs
//! (`libsodium-wrappers-sumo`); the parameters of each generated answer are spelled
//! out next to it. Secret hygiene (redacted `Debug`) is asserted here as well, next
//! to the key material it covers.

use serde_json::Value;

use crate::aad::{
    MessageBodyAadParams, RecipientKeyEnvelopeAadParams, message_body_aad_line,
    recipient_key_envelope_aad_line,
};
use crate::aead::{AeadKey, AeadNonce, XCHACHA20_POLY1305_TAG_BYTES, decrypt, encrypt};
use crate::base64url;
use crate::ed25519::{Ed25519Keypair, Ed25519PublicKey, Ed25519Signature, verify_detached};
use crate::error::CryptoError;
use crate::pwhash::{PWHASH_ALG_ARGON2ID13, crypto_pwhash};
use crate::random::randombytes_buf;
use crate::x25519::{X25519Keypair, X25519PublicKey, X25519SecretKey, scalarmult, scalarmult_base};

const TRANSCRIPT_VECTOR: &str =
    include_str!("../../../../../documents/test-vectors/fscp-message-transcript-v1.json");
const RKE_VECTOR: &str =
    include_str!("../../../../../documents/test-vectors/fscp-rke-wrap-key-v1.json");
const FRANKING_WIRE_VECTOR: &str =
    include_str!("../../../../../documents/test-vectors/fscp-franking-wire-v1_1.json");

fn vector(source: &str) -> Value {
    serde_json::from_str(source).expect("checked-in vector is valid JSON")
}

fn b64u(value: &str) -> Vec<u8> {
    base64url::decode(value).expect("vector value is canonical base64url")
}

fn b64u_array<const N: usize>(value: &str) -> [u8; N] {
    b64u(value)
        .try_into()
        .expect("vector value has the expected length")
}

fn rising_bytes<const N: usize>(start: u8) -> [u8; N] {
    let mut bytes = [0_u8; N];
    for (offset, slot) in bytes.iter_mut().enumerate() {
        *slot = start.wrapping_add(offset as u8);
    }
    bytes
}

fn sequence_random() -> impl FnMut(&mut [u8]) -> Result<(), CryptoError> {
    let mut next = 0_u8;
    move |dst: &mut [u8]| {
        for slot in dst {
            *slot = next;
            next = next.wrapping_add(1);
        }
        Ok(())
    }
}

fn constant_random(byte: u8) -> impl FnMut(&mut [u8]) -> Result<(), CryptoError> {
    move |dst: &mut [u8]| {
        dst.fill(byte);
        Ok(())
    }
}

fn transcript_body_params(vector: &Value) -> MessageBodyAadParams<'_> {
    let uuids = &vector["uuids"];
    MessageBodyAadParams {
        conversation_uuid: uuids["conversationUuid"].as_str().unwrap(),
        key_epoch_id: uuids["keyEpochId"].as_str().unwrap(),
        message_uuid: uuids["messageUuid"].as_str().unwrap(),
        message_key_id: uuids["messageKeyId"].as_str().unwrap(),
        sender_user_uuid: uuids["senderUserUuid"].as_str().unwrap(),
        sender_device_uuid: uuids["senderDeviceUuid"].as_str().unwrap(),
        created_at: vector["createdAt"].as_str().unwrap(),
        frank_tag_base64_url: None,
    }
}

// ---------- AAD lines (aad.ts) ----------

#[test]
fn message_body_aad_line_matches_typescript_v1_vector() {
    let vector = vector(TRANSCRIPT_VECTOR);
    let line = message_body_aad_line(&transcript_body_params(&vector));

    assert_eq!(
        line,
        vector["body"]["aadUtf8"].as_str().unwrap(),
        "v1 body AAD must be byte-identical to the TS vector"
    );
    assert!(line.starts_with("flora.messaging.message.v1 | "));
}

#[test]
fn message_body_aad_line_matches_typescript_v1_1_vector() {
    let vector = vector(FRANKING_WIRE_VECTOR);
    let inputs = &vector["deterministicAlgorithmA"]["inputs"];
    let commit = &inputs["commit"];
    let tag = vector["deterministicAlgorithmA"]["expected"]["frankTagBase64Url"]
        .as_str()
        .unwrap();
    let params = MessageBodyAadParams {
        conversation_uuid: commit["conversationUuid"].as_str().unwrap(),
        key_epoch_id: inputs["keyEpochId"].as_str().unwrap(),
        message_uuid: commit["messageUuid"].as_str().unwrap(),
        message_key_id: inputs["messageKeyId"].as_str().unwrap(),
        sender_user_uuid: commit["senderUserUuid"].as_str().unwrap(),
        sender_device_uuid: commit["senderDeviceUuid"].as_str().unwrap(),
        created_at: commit["createdAt"].as_str().unwrap(),
        frank_tag_base64_url: Some(tag),
    };
    let line = message_body_aad_line(&params);

    assert_eq!(
        line,
        vector["deterministicAlgorithmA"]["expected"]["bodyAadUtf8"]
            .as_str()
            .unwrap(),
        "v1_1 body AAD must be byte-identical to the TS vector"
    );
    assert!(line.starts_with("flora.messaging.message.v1_1 | "));
    assert!(line.ends_with(&format!(" | {tag}")));
}

#[test]
fn message_body_aad_line_keeps_v1_for_blank_frank_tags() {
    let vector = vector(TRANSCRIPT_VECTOR);
    let v1 = vector["body"]["aadUtf8"].as_str().unwrap();
    let base = transcript_body_params(&vector);

    for tag in [
        None,
        Some(""),
        Some("   "),
        // JS WhiteSpace includes U+00A0, U+FEFF and U+2028; Rust's char::is_whitespace does not.
        Some("\u{00A0}\u{FEFF}\u{2028}"),
        Some("\t\r\n"),
    ] {
        let params = MessageBodyAadParams {
            frank_tag_base64_url: tag,
            ..base
        };
        assert_eq!(message_body_aad_line(&params), v1, "tag {tag:?}");
    }

    // U+0085 is whitespace for Rust but not for JavaScript: the tag stays and v1_1 wins.
    let nel = MessageBodyAadParams {
        frank_tag_base64_url: Some("\u{0085}"),
        ..base
    };
    let line = message_body_aad_line(&nel);
    assert!(line.starts_with("flora.messaging.message.v1_1 | "));
    assert!(line.ends_with(" | \u{0085}"));
}

#[test]
fn message_body_aad_line_trims_the_tag_without_transforming_it() {
    let vector = vector(TRANSCRIPT_VECTOR);
    let params = MessageBodyAadParams {
        frank_tag_base64_url: Some("  AbC_-9\t "),
        ..transcript_body_params(&vector)
    };
    let line = message_body_aad_line(&params);

    assert!(line.starts_with("flora.messaging.message.v1_1 | "));
    assert!(
        line.ends_with(" | AbC_-9"),
        "only surrounding whitespace is stripped; the tag is neither lowercased nor re-encoded"
    );
}

#[test]
fn recipient_key_envelope_aad_line_matches_typescript_vectors() {
    let rke = vector(RKE_VECTOR);
    let uuids = &rke["uuids"];
    let params = RecipientKeyEnvelopeAadParams {
        conversation_uuid: uuids["conversationUuid"].as_str().unwrap(),
        key_epoch_id: uuids["keyEpochId"].as_str().unwrap(),
        message_uuid: uuids["messageUuid"].as_str().unwrap(),
        message_key_id: uuids["messageKeyId"].as_str().unwrap(),
        sender_user_uuid: uuids["senderUserUuid"].as_str().unwrap(),
        sender_device_uuid: uuids["senderDeviceUuid"].as_str().unwrap(),
        recipient_user_uuid: uuids["recipientUserUuid"].as_str().unwrap(),
        recipient_device_uuid: uuids["recipientDeviceUuid"].as_str().unwrap(),
        recipient_agreement_public_key_id: uuids["recipientAgreementPublicKeyId"].as_str().unwrap(),
    };
    assert_eq!(
        recipient_key_envelope_aad_line(&params),
        rke["aadUtf8"].as_str().unwrap()
    );

    // Mixed-case input is lowercased field by field, exactly like `toLowerCase()`.
    let upper: Vec<String> = [
        "conversationUuid",
        "keyEpochId",
        "messageUuid",
        "messageKeyId",
        "senderUserUuid",
        "senderDeviceUuid",
        "recipientUserUuid",
        "recipientDeviceUuid",
        "recipientAgreementPublicKeyId",
    ]
    .iter()
    .map(|key| uuids[*key].as_str().unwrap().to_uppercase())
    .collect();
    let mixed = RecipientKeyEnvelopeAadParams {
        conversation_uuid: &upper[0],
        key_epoch_id: &upper[1],
        message_uuid: &upper[2],
        message_key_id: &upper[3],
        sender_user_uuid: &upper[4],
        sender_device_uuid: &upper[5],
        recipient_user_uuid: &upper[6],
        recipient_device_uuid: &upper[7],
        recipient_agreement_public_key_id: &upper[8],
    };
    assert_eq!(
        recipient_key_envelope_aad_line(&mixed),
        rke["aadUtf8"].as_str().unwrap()
    );

    // Both transcript recipient rows, with their own agreement key ids.
    let transcript = vector(TRANSCRIPT_VECTOR);
    let ids = &transcript["uuids"];
    for row in transcript["recipients"].as_array().unwrap() {
        let user_uuid = row["userUuid"].as_str().unwrap();
        let agreement_key_id = if user_uuid == ids["senderUserUuid"].as_str().unwrap() {
            ids["senderAgreementPublicKeyId"].as_str().unwrap()
        } else {
            ids["receiverAgreementPublicKeyId"].as_str().unwrap()
        };
        let row_params = RecipientKeyEnvelopeAadParams {
            conversation_uuid: ids["conversationUuid"].as_str().unwrap(),
            key_epoch_id: ids["keyEpochId"].as_str().unwrap(),
            message_uuid: ids["messageUuid"].as_str().unwrap(),
            message_key_id: ids["messageKeyId"].as_str().unwrap(),
            sender_user_uuid: ids["senderUserUuid"].as_str().unwrap(),
            sender_device_uuid: ids["senderDeviceUuid"].as_str().unwrap(),
            recipient_user_uuid: user_uuid,
            recipient_device_uuid: row["deviceUuid"].as_str().unwrap(),
            recipient_agreement_public_key_id: agreement_key_id,
        };
        assert_eq!(
            recipient_key_envelope_aad_line(&row_params),
            row["aadUtf8"].as_str().unwrap()
        );
    }
}

// ---------- X25519 ----------

#[test]
fn x25519_keys_and_shared_secret_match_typescript_vector() {
    let vector = vector(RKE_VECTOR);
    let alice_secret = X25519SecretKey::from_slice(&b64u(
        vector["aliceEphemeralPrivateKeyBase64Url"]
            .as_str()
            .unwrap(),
    ))
    .unwrap();
    let bob_secret = X25519SecretKey::from_slice(&b64u(
        vector["bobAgreementPrivateKeyBase64Url"].as_str().unwrap(),
    ))
    .unwrap();
    let alice_public = X25519PublicKey::from_slice(&b64u(
        vector["aliceEphemeralPublicKeyBase64Url"].as_str().unwrap(),
    ))
    .unwrap();
    let bob_public = X25519PublicKey::from_slice(&b64u(
        vector["bobAgreementPublicKeyBase64Url"].as_str().unwrap(),
    ))
    .unwrap();

    assert_eq!(
        scalarmult_base(&alice_secret).as_bytes(),
        alice_public.as_bytes(),
        "scalarmult_base clamps like libsodium"
    );
    assert_eq!(
        scalarmult_base(&bob_secret).as_bytes(),
        bob_public.as_bytes()
    );

    let expected = b64u_array::<32>(vector["x25519SharedSecretBase64Url"].as_str().unwrap());
    assert_eq!(
        scalarmult(&alice_secret, &bob_public).unwrap().as_bytes(),
        &expected,
        "sender-side shared secret"
    );
    assert_eq!(
        scalarmult(&bob_secret, &alice_public).unwrap().as_bytes(),
        &expected,
        "recipient-side shared secret"
    );
}

#[test]
fn x25519_keypair_generation_draws_one_secret_from_the_host_source() {
    let mut source = constant_random(0x2a);
    let keypair = X25519Keypair::generate(&mut source).unwrap();

    assert_eq!(keypair.secret_key().as_bytes(), &[0x2a_u8; 32]);
    assert_eq!(
        keypair.public_key().as_bytes(),
        scalarmult_base(keypair.secret_key()).as_bytes()
    );
}

#[test]
fn x25519_rejects_low_order_peer_points() {
    let secret = X25519SecretKey::from_bytes([9; 32]);
    let weak = X25519PublicKey::from_bytes([0; 32]);

    assert_eq!(
        scalarmult(&secret, &weak).unwrap_err(),
        CryptoError::X25519WeakPublicKey
    );
}

#[test]
fn x25519_rejects_malformed_lengths() {
    assert!(matches!(
        X25519SecretKey::from_slice(&[0; 31]),
        Err(CryptoError::Length {
            expected: 32,
            actual: 31,
            ..
        })
    ));
    assert!(X25519SecretKey::from_slice(&[0; 33]).is_err());
    assert!(X25519PublicKey::from_slice(&[]).is_err());
}

// ---------- Ed25519 ----------

#[test]
fn ed25519_seed_matches_the_typescript_secret_key_layout() {
    let vector = vector(TRANSCRIPT_VECTOR);
    let keys = &vector["keys"];
    let seed = b64u_array::<32>(keys["senderSigningSeedBase64Url"].as_str().unwrap());
    let keypair = Ed25519Keypair::from_seed(&seed);

    assert_eq!(
        keypair.secret_key_bytes().as_slice(),
        b64u(keys["senderSigningSecretKeyBase64Url"].as_str().unwrap()).as_slice(),
        "secret key is seed || public, as libsodium crypto_sign writes it"
    );
    assert_eq!(
        keypair.public_key().as_bytes(),
        &b64u_array::<32>(keys["senderSigningPublicKeyBase64Url"].as_str().unwrap())
    );
    let secret = keypair.secret_key_bytes();
    assert_eq!(&secret[..32], &seed);
    assert_eq!(&secret[32..], keypair.public_key().as_bytes());
}

#[test]
fn ed25519_signature_matches_the_typescript_vector() {
    let vector = vector(TRANSCRIPT_VECTOR);
    let keys = &vector["keys"];
    let keypair = Ed25519Keypair::from_seed(&b64u_array::<32>(
        keys["senderSigningSeedBase64Url"].as_str().unwrap(),
    ));
    let payload = vector["canonicalSigningPayloadUtf8"]
        .as_str()
        .unwrap()
        .as_bytes();

    let signature = keypair.sign_detached(payload);
    assert_eq!(
        signature.as_bytes(),
        &b64u_array::<64>(vector["signatureBase64Url"].as_str().unwrap())
    );
    assert_eq!(
        signature.as_bytes(),
        keypair.sign_detached(payload).as_bytes(),
        "Ed25519 is deterministic"
    );
    assert!(verify_detached(&keypair.public_key(), payload, &signature).is_ok());
}

#[test]
fn ed25519_verification_rejects_tampering() {
    let keypair = Ed25519Keypair::from_seed(&[7; 32]);
    let message = b"flora.fscp.self-check.v1";
    let signature = keypair.sign_detached(message);
    assert!(verify_detached(&keypair.public_key(), message, &signature).is_ok());

    let mut tampered_message = message.to_vec();
    tampered_message[0] ^= 0x01;
    assert_eq!(
        verify_detached(&keypair.public_key(), &tampered_message, &signature).unwrap_err(),
        CryptoError::Ed25519Verification
    );

    let mut tampered_bytes = *signature.as_bytes();
    tampered_bytes[63] ^= 0x01;
    assert_eq!(
        verify_detached(
            &keypair.public_key(),
            message,
            &Ed25519Signature::from_bytes(tampered_bytes)
        )
        .unwrap_err(),
        CryptoError::Ed25519Verification
    );

    let other_key = Ed25519Keypair::from_seed(&[8; 32]);
    assert!(verify_detached(&other_key.public_key(), message, &signature).is_err());
}

#[test]
fn ed25519_keypair_from_secret_key_bytes_round_trips_and_fails_closed() {
    let vector = vector(TRANSCRIPT_VECTOR);
    let secret = b64u_array::<64>(
        vector["keys"]["senderSigningSecretKeyBase64Url"]
            .as_str()
            .unwrap(),
    );
    let keypair = Ed25519Keypair::from_secret_key_bytes(&secret).unwrap();
    assert_eq!(keypair.secret_key_bytes().as_slice(), secret.as_slice());

    // A public half that does not match the seed must be rejected, not silently re-derived.
    let mut corrupted = secret;
    corrupted[63] ^= 0xff;
    assert_eq!(
        Ed25519Keypair::from_secret_key_bytes(&corrupted).unwrap_err(),
        CryptoError::Ed25519Keypair
    );
}

#[test]
fn ed25519_generation_and_malformed_lengths() {
    let mut source = constant_random(7);
    let keypair = Ed25519Keypair::generate(&mut source).unwrap();
    assert_eq!(&keypair.secret_key_bytes()[..32], &[7_u8; 32]);
    assert_eq!(
        keypair.public_key(),
        Ed25519Keypair::from_seed(&[7; 32]).public_key()
    );

    assert!(matches!(
        Ed25519Keypair::from_seed_slice(&[0; 31]),
        Err(CryptoError::Length {
            expected: 32,
            actual: 31,
            ..
        })
    ));
    assert!(Ed25519Keypair::from_secret_key_slice(&[0; 63]).is_err());
    assert!(Ed25519Signature::from_slice(&[0; 63]).is_err());
    assert!(Ed25519PublicKey::from_slice(&[0; 33]).is_err());
}

// ---------- XChaCha20-Poly1305 IETF ----------

#[test]
fn aead_decrypts_the_typescript_body_ciphertext() {
    let vector = vector(TRANSCRIPT_VECTOR);
    let key = AeadKey::from_slice(&b64u(
        vector["keys"]["messageKeyBase64Url"].as_str().unwrap(),
    ))
    .unwrap();
    let nonce =
        AeadNonce::from_slice(&b64u(vector["body"]["nonceBase64Url"].as_str().unwrap())).unwrap();
    let aad = vector["body"]["aadUtf8"].as_str().unwrap();
    let ciphertext = b64u(vector["body"]["ciphertextBase64Url"].as_str().unwrap());

    let plaintext = decrypt(&key, &nonce, Some(aad.as_bytes()), &ciphertext).unwrap();
    assert_eq!(
        plaintext.as_slice(),
        vector["plaintextUtf8"].as_str().unwrap().as_bytes()
    );

    let re_encrypted = encrypt(&key, &nonce, Some(aad.as_bytes()), plaintext.as_slice()).unwrap();
    assert_eq!(re_encrypted, ciphertext, "AEAD is deterministic per nonce");
}

#[test]
fn aead_empty_message_matches_the_libsodium_known_answer() {
    // libsodium-wrappers-sumo crypto_aead_xchacha20poly1305_ietf_encrypt(
    //   message = "", aad = "flora.fscp.aead.empty.v1",
    //   public_nonce = bytes 0x40..0x57, key = bytes 0x00..0x1f)
    let key = AeadKey::from_bytes(rising_bytes::<32>(0x00));
    let nonce = AeadNonce::from_bytes(rising_bytes::<24>(0x40));
    let aad = b"flora.fscp.aead.empty.v1";

    let ciphertext = encrypt(&key, &nonce, Some(aad), &[]).unwrap();
    assert_eq!(base64url::encode(&ciphertext), "-4NLAknb_d0Lenwk2I7viQ");
    assert_eq!(ciphertext.len(), XCHACHA20_POLY1305_TAG_BYTES);

    let plaintext = decrypt(&key, &nonce, Some(aad), &ciphertext).unwrap();
    assert!(plaintext.is_empty());
}

#[test]
fn aead_none_aad_equals_empty_aad_and_matches_libsodium() {
    // libsodium-wrappers-sumo crypto_aead_xchacha20poly1305_ietf_encrypt(
    //   message = "flora", additional_data = null,
    //   public_nonce = bytes 0x40..0x57, key = bytes 0x00..0x1f)
    let key = AeadKey::from_bytes(rising_bytes::<32>(0x00));
    let nonce = AeadNonce::from_bytes(rising_bytes::<24>(0x40));

    let with_none = encrypt(&key, &nonce, None, b"flora").unwrap();
    assert_eq!(
        base64url::encode(&with_none),
        "slVqArHzeCjnM3tMyiGD2la4b4Tk"
    );
    assert_eq!(
        with_none,
        encrypt(&key, &nonce, Some(&[]), b"flora").unwrap(),
        "null AAD is the empty AAD"
    );
}

#[test]
fn aead_rejects_tampered_ciphertext_nonce_and_aad() {
    let vector = vector(TRANSCRIPT_VECTOR);
    let key = AeadKey::from_slice(&b64u(
        vector["keys"]["messageKeyBase64Url"].as_str().unwrap(),
    ))
    .unwrap();
    let nonce =
        AeadNonce::from_slice(&b64u(vector["body"]["nonceBase64Url"].as_str().unwrap())).unwrap();
    let aad = vector["body"]["aadUtf8"].as_str().unwrap().as_bytes();
    let ciphertext = b64u(vector["body"]["ciphertextBase64Url"].as_str().unwrap());

    let mut tampered = ciphertext.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;
    assert_eq!(
        decrypt(&key, &nonce, Some(aad), &tampered).unwrap_err(),
        CryptoError::AeadAuthentication
    );

    assert_eq!(
        decrypt(
            &key,
            &nonce,
            Some(b"flora.messaging.message.v2"),
            &ciphertext
        )
        .unwrap_err(),
        CryptoError::AeadAuthentication,
        "an AAD mismatch must fail closed"
    );

    let other_nonce = AeadNonce::from_bytes([0x11; 24]);
    assert_eq!(
        decrypt(&key, &other_nonce, Some(aad), &ciphertext).unwrap_err(),
        CryptoError::AeadAuthentication
    );

    let other_key = AeadKey::from_bytes([0x22; 32]);
    assert!(decrypt(&other_key, &nonce, Some(aad), &ciphertext).is_err());
    assert!(decrypt(&key, &nonce, Some(aad), &ciphertext[..ciphertext.len() - 1]).is_err());
    assert!(decrypt(&key, &nonce, Some(aad), &[]).is_err());
}

#[test]
fn aead_rejects_malformed_key_and_nonce_lengths() {
    assert!(matches!(
        AeadKey::from_slice(&[0; 31]),
        Err(CryptoError::Length {
            expected: 32,
            actual: 31,
            ..
        })
    ));
    assert!(matches!(
        AeadNonce::from_slice(&[0; 23]),
        Err(CryptoError::Length {
            expected: 24,
            actual: 23,
            ..
        })
    ));
}

// ---------- Argon2id (crypto_pwhash) ----------

#[test]
fn argon2id_matches_libsodium_known_answers() {
    // libsodium-wrappers-sumo crypto_pwhash(..., crypto_pwhash_ALG_ARGON2ID13),
    // password "flora-fscp-argon2id-kat", salt bytes 0x00..0x0f,
    // opslimit 1, memlimit 8192 bytes (8 KiB), outlen 16.
    let short = crypto_pwhash(
        16,
        b"flora-fscp-argon2id-kat",
        &b64u("AAECAwQFBgcICQoLDA0ODw"),
        1,
        8 * 1024,
        PWHASH_ALG_ARGON2ID13,
    )
    .unwrap();
    assert_eq!(short.len(), 16);
    assert_eq!(base64url::encode(&short), "MQdpknc-TP6Zj9yFdpNkDQ");
    assert_eq!(
        short,
        crypto_pwhash(
            16,
            b"flora-fscp-argon2id-kat",
            &b64u("AAECAwQFBgcICQoLDA0ODw"),
            1,
            8 * 1024,
            PWHASH_ALG_ARGON2ID13,
        )
        .unwrap(),
        "Argon2id is deterministic"
    );

    // Same library, password "correct horse battery staple", salt bytes 0xa0..0xaf,
    // opslimit 3, memlimit 32768 bytes (32 KiB), outlen 32.
    let long = crypto_pwhash(
        32,
        b"correct horse battery staple",
        &b64u("oKGio6SlpqeoqaqrrK2urw"),
        3,
        32 * 1024,
        PWHASH_ALG_ARGON2ID13,
    )
    .unwrap();
    assert_eq!(long.len(), 32);
    assert_eq!(
        base64url::encode(&long),
        "EObXOrUkq1CUnMcmCcZexUlVUe-wTrthwJzimLbcHWg"
    );
}

#[test]
fn argon2id_enforces_the_libsodium_parameter_contract() {
    let salt = b64u("AAECAwQFBgcICQoLDA0ODw");

    assert_eq!(
        crypto_pwhash(16, b"pw", &salt, 1, 8 * 1024, 1).unwrap_err(),
        CryptoError::PwhashParameters,
        "only crypto_pwhash_ALG_ARGON2ID13 (2) is implemented"
    );
    assert!(matches!(
        crypto_pwhash(16, b"pw", &salt[..15], 1, 8 * 1024, PWHASH_ALG_ARGON2ID13),
        Err(CryptoError::Length {
            expected: 16,
            actual: 15,
            ..
        })
    ));
    assert!(crypto_pwhash(15, b"pw", &salt, 1, 8 * 1024, PWHASH_ALG_ARGON2ID13).is_err());
    assert!(crypto_pwhash(16, b"pw", &salt, 0, 8 * 1024, PWHASH_ALG_ARGON2ID13).is_err());
    assert!(crypto_pwhash(16, b"pw", &salt, 1, 8191, PWHASH_ALG_ARGON2ID13).is_err());
    assert!(crypto_pwhash(16, b"pw", &salt, 1, 8 * 1024, PWHASH_ALG_ARGON2ID13).is_ok());
    assert_eq!(
        crypto_pwhash(16, b"pw", &salt, 17, 8 * 1024, PWHASH_ALG_ARGON2ID13).unwrap_err(),
        CryptoError::PwhashParameters,
        "opslimit above the bounded window is refused before Argon2 runs"
    );
    assert_eq!(
        crypto_pwhash(
            16,
            b"pw",
            &salt,
            1,
            262_144 * 1024 + 1,
            PWHASH_ALG_ARGON2ID13
        )
        .unwrap_err(),
        CryptoError::PwhashParameters,
        "memlimit above the bounded window is refused before Argon2 runs"
    );

    // libsodium floors memlimit to 1 KiB blocks: 8192 and 9215 both cost 8 KiB.
    let exact = crypto_pwhash(16, b"pw", &salt, 1, 8 * 1024, PWHASH_ALG_ARGON2ID13).unwrap();
    let floored =
        crypto_pwhash(16, b"pw", &salt, 1, 8 * 1024 + 1023, PWHASH_ALG_ARGON2ID13).unwrap();
    assert_eq!(exact, floored);
}

// ---------- base64url ----------

#[test]
fn base64url_round_trips_and_rejects_non_canonical_input() {
    assert_eq!(base64url::encode(b""), "");
    assert_eq!(base64url::encode(b"f"), "Zg");
    assert_eq!(base64url::encode(b"fo"), "Zm8");
    assert_eq!(base64url::encode(b"foo"), "Zm9v");
    assert_eq!(base64url::encode(&[0xfb, 0xff]), "-_8");

    for value in [
        Vec::new(),
        b"f".to_vec(),
        b"fo".to_vec(),
        b"foo".to_vec(),
        vec![0xfb, 0xff],
    ] {
        assert_eq!(
            base64url::decode(&base64url::encode(&value)).unwrap(),
            value
        );
    }

    for rejected in ["Zg==", "Zg=", "+w", "/w", "Zm9 v", "Z", "Zm9v\n", "AB"] {
        assert_eq!(
            base64url::decode(rejected).unwrap_err(),
            CryptoError::Base64Url,
            "{rejected:?} must be rejected"
        );
    }
}

// ---------- host randomness ----------

#[test]
fn randombytes_buf_draws_from_the_host_source() {
    let mut source = sequence_random();

    assert_eq!(
        randombytes_buf(&mut source, 4).unwrap().as_slice(),
        &[0_u8, 1, 2, 3]
    );
    assert_eq!(
        randombytes_buf(&mut source, 2).unwrap().as_slice(),
        &[4_u8, 5]
    );
}

#[test]
fn random_source_failure_propagates() {
    let mut failing = |_: &mut [u8]| Err::<(), CryptoError>(CryptoError::RandomSource);

    assert_eq!(
        randombytes_buf(&mut failing, 1).unwrap_err(),
        CryptoError::RandomSource
    );
    assert_eq!(
        X25519Keypair::generate(&mut failing).unwrap_err(),
        CryptoError::RandomSource
    );
    assert_eq!(
        Ed25519Keypair::generate(&mut failing).unwrap_err(),
        CryptoError::RandomSource
    );
}

// ---------- secret hygiene ----------

#[test]
fn secret_types_redact_debug_output() {
    let x25519_secret = X25519SecretKey::from_bytes([0xab; 32]);
    let aead_key = AeadKey::from_bytes([0xab; 32]);
    let ed25519_keypair = Ed25519Keypair::from_seed(&[0xab; 32]);
    let secret_base64url = base64url::encode(&[0xab; 32]);

    assert_eq!(format!("{x25519_secret:?}"), "X25519SecretKey(<redacted>)");
    assert_eq!(format!("{aead_key:?}"), "AeadKey(<redacted>)");
    for rendered in [
        format!("{x25519_secret:?}"),
        format!("{aead_key:?}"),
        format!("{ed25519_keypair:?}"),
        format!(
            "{:?}",
            X25519Keypair::from_secret(X25519SecretKey::from_bytes([0xab; 32]))
        ),
    ] {
        assert!(
            !rendered.contains(&secret_base64url) && !rendered.contains("abab"),
            "secret bytes leaked through Debug: {rendered}"
        );
    }
}

// ---------- reuse of fscp-core primitives ----------

#[test]
fn canonical_json_reexport_matches_the_typescript_canonical_payload() {
    let vector = vector(TRANSCRIPT_VECTOR);
    let prefix = "flora.messaging.envelope-signature.v1 | ";
    let payload = vector["canonicalSigningPayloadUtf8"].as_str().unwrap();
    let expected = payload
        .strip_prefix(prefix)
        .expect("payload carries the signature domain");

    let mut envelope: Value =
        serde_json::from_str(vector["envelopeJsonUtf8"].as_str().unwrap()).unwrap();
    envelope
        .as_object_mut()
        .unwrap()
        .remove("senderSignatureBase64Url");

    assert_eq!(crate::canonical_json(&envelope), expected);
}

#[test]
fn agreement_public_key_id_reexport_matches_the_typescript_ids() {
    let vector = vector(TRANSCRIPT_VECTOR);
    let uuids = &vector["uuids"];
    let key_epoch_id = uuid::Uuid::parse_str(uuids["keyEpochId"].as_str().unwrap()).unwrap();

    for (user_key, id_key) in [
        ("senderUserUuid", "senderAgreementPublicKeyId"),
        ("receiverUserUuid", "receiverAgreementPublicKeyId"),
    ] {
        let user_uuid = uuid::Uuid::parse_str(uuids[user_key].as_str().unwrap()).unwrap();
        assert_eq!(
            crate::agreement_public_key_id(&user_uuid, &key_epoch_id).to_string(),
            uuids[id_key].as_str().unwrap()
        );
    }
}
