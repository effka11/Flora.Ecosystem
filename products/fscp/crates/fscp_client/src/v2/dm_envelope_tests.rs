//! FCS-2 DM envelope, safety-number, replay and ratchet-state tests against the
//! independent Python harness goldens.

#[cfg(test)]
mod dm_envelope {
    use fscp_core::v2::{
        DeviceKeyRefV2, EnvelopeRecipientPolicyV2, SenderSignatureV2, SenderSigningPublicKeyV2,
        canonical_json_v2_bytes, decode_base64url_strict_v2, encode_base64url_v2,
        encode_fscp2_wire_v2, parse_fscp2_wire_v2,
    };
    use fscp_crypto::v2::{
        ChainKey, RootKey, SecureRandom, X25519Keypair, X25519PublicKey, X25519SecretKey,
        aead_encrypt_v2, kdf_ck,
    };
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::v2::envelope::{
        DmEnvelopeInputV2, EnvelopeSignerV2, HandshakeInputV2, OwnEnvelopeRecipientV2,
        RecipientEnvelopeInputV2, build_dm_envelope_v2, open_dm_envelope_v2,
        open_dm_envelope_with_message_key_v2, open_verified_dm_envelope_with_message_key_v2,
        verify_dm_envelope_v2,
    };
    use crate::v2::error::{EnvelopeError, SafetyNumberError, StateBackupError};
    use crate::v2::pqxdh::PqxdhSessionContext;
    use crate::v2::ratchet::RatchetHeader;
    use crate::v2::ratchet_backup::{
        FSCP_V2_MAX_SESSION_STATE_BYTES, restore_session_from_ratchet_state_v2,
    };
    use crate::v2::replay::{
        DuplicateStatusV2, FreshnessV2, MessageReplayKeyV2, RatchetPositionStatusV2,
        classify_created_at_freshness_v2, classify_message_replay_v2,
        classify_ratchet_position_in_state_v2,
    };
    use crate::v2::safety_number::{SafetyNumberIdentityV2, safety_number_v2};
    use crate::v2::session::{FscpV2SessionRole, FscpV2SessionState};

    const ENVELOPE_GOLDEN: &str =
        include_str!("../../../../../../tools/fscp_harness/goldens/envelope_v2.json");
    const SAFETY_GOLDEN: &str =
        include_str!("../../../../../../tools/fscp_harness/goldens/safety_number_v2.json");

    fn envelope_golden() -> Value {
        serde_json::from_str(ENVELOPE_GOLDEN).expect("envelope golden")
    }

    fn safety_golden() -> Value {
        serde_json::from_str(SAFETY_GOLDEN).expect("safety golden")
    }

    fn bytes(value: &Value, field: &str) -> Vec<u8> {
        decode_base64url_strict_v2(value[field].as_str().expect(field)).expect(field)
    }

    fn bytes32(value: &Value, field: &str) -> [u8; 32] {
        bytes(value, field).as_slice().try_into().expect(field)
    }

    fn bytes24(value: &Value, field: &str) -> [u8; 24] {
        bytes(value, field).as_slice().try_into().expect(field)
    }

    fn bytes64(value: &Value, field: &str) -> [u8; 64] {
        bytes(value, field).as_slice().try_into().expect(field)
    }

    fn uuid(value: &Value) -> Uuid {
        value.as_str().expect("uuid").parse().expect("uuid")
    }

    fn uuid_at(value: &str) -> Uuid {
        value.parse().expect("uuid")
    }

    struct FixedRandom {
        bytes: Vec<u8>,
        offset: usize,
    }

    impl FixedRandom {
        fn new(chunks: &[&[u8]]) -> Self {
            let mut bytes = Vec::new();
            for chunk in chunks {
                bytes.extend_from_slice(chunk);
            }
            Self { bytes, offset: 0 }
        }
    }

    impl SecureRandom for FixedRandom {
        fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), fscp_crypto::CryptoError> {
            let end = self.offset + dst.len();
            assert!(end <= self.bytes.len(), "fixed RNG exhausted");
            dst.copy_from_slice(&self.bytes[self.offset..end]);
            self.offset = end;
            Ok(())
        }
    }

    struct ZeroRandom;

    impl SecureRandom for ZeroRandom {
        fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), fscp_crypto::CryptoError> {
            dst.fill(0x42);
            Ok(())
        }
    }

    struct GoldenSigner {
        public_key: SenderSigningPublicKeyV2,
        preimage: Vec<u8>,
        signature: SenderSignatureV2,
    }

    impl EnvelopeSignerV2 for GoldenSigner {
        fn signing_public_key(&self) -> SenderSigningPublicKeyV2 {
            self.public_key.clone()
        }

        fn sign(&self, preimage: &[u8]) -> Result<SenderSignatureV2, String> {
            assert_eq!(preimage, self.preimage, "signature preimage drift");
            Ok(self.signature.clone())
        }
    }

    struct StaticSigner;

    impl EnvelopeSignerV2 for StaticSigner {
        fn signing_public_key(&self) -> SenderSigningPublicKeyV2 {
            SenderSigningPublicKeyV2 {
                ed25519_public_key: [1_u8; 32],
                ml_dsa_65_public_key: vec![2_u8; 1952],
            }
        }

        fn sign(&self, _preimage: &[u8]) -> Result<SenderSignatureV2, String> {
            Ok(SenderSignatureV2 {
                ed25519_signature: [0_u8; 64],
                ml_dsa_65_signature: vec![0_u8; 3309],
            })
        }
    }

    fn golden_signer(section: &Value) -> GoldenSigner {
        let public = &section["senderSigningPublicKey"];
        let signature = &section["senderSignature"];
        GoldenSigner {
            public_key: SenderSigningPublicKeyV2 {
                ed25519_public_key: bytes32(public, "ed25519Base64Url"),
                ml_dsa_65_public_key: bytes(public, "mlDsa65Base64Url"),
            },
            preimage: bytes(section, "signaturePreimageBase64Url"),
            signature: SenderSignatureV2 {
                ed25519_signature: bytes64(signature, "ed25519Base64Url"),
                ml_dsa_65_signature: bytes(signature, "mlDsa65Base64Url"),
            },
        }
    }

    fn golden_policy(
        inputs: &Value,
    ) -> (
        EnvelopeRecipientPolicyV2<'static>,
        Vec<DeviceKeyRefV2>,
        Vec<DeviceKeyRefV2>,
    ) {
        let sender_user = uuid(&inputs["senderUserUuid"]);
        let sender_device = uuid(&inputs["senderDeviceUuid"]);
        let receiver_user = uuid(&inputs["receiverUserUuid"]);
        let epoch = uuid(&inputs["keyEpochId"]);
        let receiver_epoch = uuid(&inputs["receiverKeyEpochId"]);
        let sender_devices = vec![
            DeviceKeyRefV2 {
                user_uuid: sender_user,
                device_uuid: sender_device,
                device_key_id: fscp_core::v2::device_key_id_v2(
                    &sender_user,
                    &sender_device,
                    &epoch,
                ),
            },
            DeviceKeyRefV2 {
                user_uuid: sender_user,
                device_uuid: uuid(&inputs["selfCopyDeviceUuid"]),
                device_key_id: fscp_core::v2::device_key_id_v2(
                    &sender_user,
                    &uuid(&inputs["selfCopyDeviceUuid"]),
                    &epoch,
                ),
            },
        ];
        let receiver_devices = vec![DeviceKeyRefV2 {
            user_uuid: receiver_user,
            device_uuid: uuid(&inputs["receiverDeviceUuid"]),
            device_key_id: fscp_core::v2::device_key_id_v2(
                &receiver_user,
                &uuid(&inputs["receiverDeviceUuid"]),
                &receiver_epoch,
            ),
        }];
        let sender_snapshot = sender_devices.clone();
        let receiver_snapshot = receiver_devices.clone();
        let sender_devices: &'static [DeviceKeyRefV2] =
            Box::leak(sender_devices.into_boxed_slice());
        let receiver_devices: &'static [DeviceKeyRefV2] =
            Box::leak(receiver_devices.into_boxed_slice());
        let policy = EnvelopeRecipientPolicyV2 {
            sender_user_uuid: sender_user,
            sender_device_uuid: sender_device,
            receiver_user_uuid: receiver_user,
            sender_devices,
            receiver_devices,
            sender_other_epoch_devices: &[],
        };
        (policy, sender_snapshot, receiver_snapshot)
    }

    fn golden_recipients(section: &Value) -> Vec<RecipientEnvelopeInputV2> {
        let inputs = &section["inputs"];
        let details = section["recipients"].as_array().expect("recipient details");
        inputs["recipients"]
            .as_array()
            .expect("recipients")
            .iter()
            .map(|entry| {
                let dh_seed = bytes32(entry, "dhSeed");
                let dh_public = X25519SecretKey::from_bytes(dh_seed).public_key();
                let chain_key = ChainKey::from_bytes(bytes32(entry, "chainKey"));
                let (message_key, _) = kdf_ck(&chain_key).expect("message key");
                let detail = details
                    .iter()
                    .find(|detail| detail["deviceUuid"] == entry["deviceUuid"])
                    .expect("recipient detail");
                assert_eq!(
                    hex::encode(message_key.as_bytes()),
                    detail["messageKeyHex"].as_str().expect("messageKeyHex"),
                    "message key derivation"
                );
                let handshake = entry.get("handshake").and_then(|handshake| {
                    if handshake.is_null() {
                        return None;
                    }
                    Some(HandshakeInputV2 {
                        recipient_device_key_id: uuid(&handshake["recipientDeviceKeyId"]),
                        recipient_signed_pre_key_id: uuid(&handshake["recipientSignedPreKeyId"]),
                        recipient_one_time_pre_key_id: handshake["recipientOneTimePreKeyId"]
                            .as_str()
                            .map(uuid_at),
                        ephemeral_public_key: X25519PublicKey::from_bytes(bytes32(
                            handshake,
                            "ephemeralPublicKeyBase64Url",
                        )),
                        ml_kem_ciphertext: bytes(handshake, "kemCiphertextBase64Url"),
                    })
                });
                RecipientEnvelopeInputV2 {
                    user_uuid: uuid(&entry["userUuid"]),
                    device_uuid: uuid(&entry["deviceUuid"]),
                    recipient_device_key_id: uuid(&entry["recipientDeviceKeyId"]),
                    ratchet_header: RatchetHeader {
                        session_id: entry["sessionIdBase64Url"]
                            .as_str()
                            .expect("session id")
                            .to_string(),
                        dh_public,
                        pn: u32::try_from(entry["pn"].as_u64().expect("pn")).expect("pn"),
                        n: u32::try_from(entry["n"].as_u64().expect("n")).expect("n"),
                    },
                    handshake,
                    message_key,
                }
            })
            .collect()
    }

    fn random_chunks(inputs: &Value) -> Vec<Vec<u8>> {
        let mut recipients: Vec<&Value> = inputs["recipients"]
            .as_array()
            .expect("recipients")
            .iter()
            .collect();
        recipients.sort_by_key(|entry| {
            (
                entry["userUuid"].as_str().expect("user").to_string(),
                entry["deviceUuid"].as_str().expect("device").to_string(),
            )
        });
        let mut chunks = vec![bytes(inputs, "bodyKey"), bytes(inputs, "bodyNonce")];
        for entry in recipients {
            chunks.push(bytes(entry, "keyNonce"));
        }
        chunks
    }

    #[test]
    fn harness_envelope_builds_byte_exact() {
        let golden = envelope_golden();
        let section = &golden["message"];
        let inputs = &section["inputs"];
        let (policy, _, _) = golden_policy(inputs);
        let recipients = golden_recipients(section);
        let chunks = random_chunks(inputs);
        let chunk_refs: Vec<&[u8]> = chunks.iter().map(Vec::as_slice).collect();
        let mut rng = FixedRandom::new(&chunk_refs);
        let signer = golden_signer(section);
        let input = DmEnvelopeInputV2 {
            conversation_uuid: uuid(&inputs["conversationUuid"]),
            key_epoch_id: uuid(&inputs["keyEpochId"]),
            message_uuid: uuid(&inputs["messageUuid"]),
            message_key_id: uuid(&inputs["messageKeyId"]),
            sender_user_uuid: uuid(&inputs["senderUserUuid"]),
            sender_device_uuid: uuid(&inputs["senderDeviceUuid"]),
            created_at: inputs["createdAt"].as_str().expect("createdAt"),
            plaintext: &inputs["plaintext"],
            recipients: &recipients,
            sender_device_key_bundle: Some(&inputs["senderBundle"]),
            frank_tag_base64_url: None,
        };
        let built =
            build_dm_envelope_v2(&mut rng, &signer, &input, &policy).expect("envelope build");
        assert_eq!(built.wire, section["wire"].as_str().expect("wire"));
        assert_eq!(built.envelope, section["envelope"]);
        let verified = verify_dm_envelope_v2(&built.wire).expect("sender verify");
        assert_eq!(verified.envelope().message_uuid, built.parsed.message_uuid);
        assert_eq!(verified.wire(), built.wire.as_str());
        assert_eq!(
            built.body_key.as_bytes().as_slice(),
            bytes(inputs, "bodyKey").as_slice()
        );
        assert_eq!(
            built.padding.pad_length,
            usize::try_from(section["padding"]["padLength"].as_u64().expect("pad")).expect("usize")
        );

        for entry in inputs["recipients"].as_array().expect("recipients") {
            let chain_key = ChainKey::from_bytes(bytes32(entry, "chainKey"));
            let (message_key, _) = kdf_ck(&chain_key).expect("message key");
            let own = OwnEnvelopeRecipientV2 {
                user_uuid: uuid(&entry["userUuid"]),
                device_uuid: uuid(&entry["deviceUuid"]),
                device_key_id: uuid(&entry["recipientDeviceKeyId"]),
            };
            let opened =
                open_verified_dm_envelope_with_message_key_v2(&verified, &own, &message_key)
                    .expect("open golden envelope");
            assert_eq!(
                opened.plaintext_json,
                section["plaintextJson"].as_str().expect("plaintext")
            );
            assert_eq!(
                opened.body_key.as_bytes().as_slice(),
                bytes(inputs, "bodyKey").as_slice()
            );
        }
    }

    #[test]
    fn media_plaintext_round_trips_through_build_and_open() {
        let golden = envelope_golden();
        let section = &golden["message"];
        let inputs = &section["inputs"];
        let (policy, _, _) = golden_policy(inputs);
        let mut recipients = golden_recipients(section);
        for recipient in &mut recipients {
            recipient.handshake = None;
        }
        let plaintext = json!({
            "type": "blocks",
            "version": 2,
            "blocks": [
                {"kind": "text", "body": "hello"},
                {
                    "kind": "image",
                    "assetUuid": "66666666-6666-4666-8666-666666666666",
                    "encryption": {"name": "frc-a-v1"},
                },
                {
                    "kind": "voice",
                    "assetUuid": "77777777-7777-4777-8777-777777777777",
                    "encryption": {},
                },
            ],
            "clientCreatedAt": "2026-11-27T12:34:50.123Z",
            "frankingKeyBase64Url": null,
        });
        let chunks = random_chunks(inputs);
        let chunk_refs: Vec<&[u8]> = chunks.iter().map(Vec::as_slice).collect();
        let mut rng = FixedRandom::new(&chunk_refs);
        let input = DmEnvelopeInputV2 {
            conversation_uuid: uuid(&inputs["conversationUuid"]),
            key_epoch_id: uuid(&inputs["keyEpochId"]),
            message_uuid: uuid(&inputs["messageUuid"]),
            message_key_id: uuid(&inputs["messageKeyId"]),
            sender_user_uuid: uuid(&inputs["senderUserUuid"]),
            sender_device_uuid: uuid(&inputs["senderDeviceUuid"]),
            created_at: inputs["createdAt"].as_str().expect("createdAt"),
            plaintext: &plaintext,
            recipients: &recipients,
            sender_device_key_bundle: None,
            frank_tag_base64_url: None,
        };
        let built = build_dm_envelope_v2(&mut rng, &StaticSigner, &input, &policy)
            .expect("media envelope build");
        let receiver = inputs["recipients"]
            .as_array()
            .expect("recipients")
            .iter()
            .find(|entry| entry["userUuid"] == inputs["receiverUserUuid"])
            .expect("receiver entry");
        let chain_key = ChainKey::from_bytes(bytes32(receiver, "chainKey"));
        let (message_key, _) = kdf_ck(&chain_key).expect("message key");
        let own = OwnEnvelopeRecipientV2 {
            user_uuid: uuid(&receiver["userUuid"]),
            device_uuid: uuid(&receiver["deviceUuid"]),
            device_key_id: uuid(&receiver["recipientDeviceKeyId"]),
        };
        let opened = open_dm_envelope_with_message_key_v2(&built.wire, &own, &message_key)
            .expect("media envelope open");
        assert_eq!(
            opened.plaintext_json,
            serde_json::to_string(&plaintext).expect("plaintext")
        );

        let mut with_body = plaintext.clone();
        with_body["blocks"][1]["body"] = json!("not allowed");
        let mut rng = ZeroRandom;
        let invalid = DmEnvelopeInputV2 {
            conversation_uuid: uuid(&inputs["conversationUuid"]),
            key_epoch_id: uuid(&inputs["keyEpochId"]),
            message_uuid: uuid(&inputs["messageUuid"]),
            message_key_id: uuid(&inputs["messageKeyId"]),
            sender_user_uuid: uuid(&inputs["senderUserUuid"]),
            sender_device_uuid: uuid(&inputs["senderDeviceUuid"]),
            created_at: inputs["createdAt"].as_str().expect("createdAt"),
            plaintext: &with_body,
            recipients: &[],
            sender_device_key_bundle: None,
            frank_tag_base64_url: None,
        };
        let error = build_dm_envelope_v2(&mut rng, &StaticSigner, &invalid, &policy)
            .expect_err("media block with body must be rejected");
        assert_eq!(error.code(), "malformed_plaintext");
        assert!(matches!(error, EnvelopeError::Plaintext(_)));
    }

    #[test]
    fn envelope_open_rejects_aad_and_padding_tampering() {
        let golden = envelope_golden();
        let section = &golden["message"];
        let inputs = &section["inputs"];
        let receiver = inputs["recipients"]
            .as_array()
            .expect("recipients")
            .iter()
            .find(|entry| entry["userUuid"] == inputs["receiverUserUuid"])
            .expect("receiver entry");
        let chain_key = ChainKey::from_bytes(bytes32(receiver, "chainKey"));
        let (message_key, _) = kdf_ck(&chain_key).expect("message key");
        let own = OwnEnvelopeRecipientV2 {
            user_uuid: uuid(&receiver["userUuid"]),
            device_uuid: uuid(&receiver["deviceUuid"]),
            device_key_id: uuid(&receiver["recipientDeviceKeyId"]),
        };

        let mut aad_tampered = section["envelope"].clone();
        aad_tampered["createdAt"] = json!("2026-11-27T12:34:56.790Z");
        let wire = encode_fscp2_wire_v2(&aad_tampered).expect("wire");
        assert!(matches!(
            open_dm_envelope_with_message_key_v2(&wire, &own, &message_key),
            Err(EnvelopeError::Crypto(_))
        ));

        let mut recipient_tampered = section["envelope"].clone();
        let entries = recipient_tampered["recipients"]
            .as_array_mut()
            .expect("recipients");
        for entry in entries.iter_mut() {
            if entry["userUuid"] == inputs["receiverUserUuid"] {
                entry["ratchetHeader"]["n"] = json!(1);
            }
        }
        let wire = encode_fscp2_wire_v2(&recipient_tampered).expect("wire");
        assert!(matches!(
            open_dm_envelope_with_message_key_v2(&wire, &own, &message_key),
            Err(EnvelopeError::Crypto(_))
        ));

        let padded =
            String::from_utf8(bytes(section, "paddedPlaintextBase64Url")).expect("padded utf8");
        let non_canonical = format!(
            "{}{}",
            &padded[..padded.len() - 3],
            &padded[padded.len() - 2..]
        );
        let body_key = bytes32(inputs, "bodyKey");
        let body_nonce = bytes24(inputs, "bodyNonce");
        let body_ciphertext = aead_encrypt_v2(
            &body_key,
            &body_nonce,
            section["bodyAad"].as_str().expect("body aad").as_bytes(),
            non_canonical.as_bytes(),
        )
        .expect("body encryption");
        let mut padding_tampered = section["envelope"].clone();
        padding_tampered["ciphertextBase64Url"] = json!(encode_base64url_v2(&body_ciphertext));
        let wire = encode_fscp2_wire_v2(&padding_tampered).expect("wire");
        assert!(matches!(
            open_dm_envelope_with_message_key_v2(&wire, &own, &message_key),
            Err(EnvelopeError::Padding(_))
        ));
    }

    #[test]
    fn envelope_version_and_suite_mismatch_are_rejected() {
        let golden = envelope_golden();
        let section = &golden["message"];
        let mut version = section["envelope"].clone();
        version["version"] = json!(1);
        let wire = encode_fscp2_wire_v2(&version).expect("wire");
        assert!(parse_fscp2_wire_v2(&wire).is_err());

        let mut suite = section["envelope"].clone();
        suite["cryptoSuite"] = json!("FCS-1");
        let wire = encode_fscp2_wire_v2(&suite).expect("wire");
        assert!(parse_fscp2_wire_v2(&wire).is_err());
    }

    #[test]
    fn verify_dm_envelope_rejects_tampered_signature() {
        let golden = envelope_golden();
        let section = &golden["message"];
        let mut tampered = section["envelope"].clone();
        let signature = tampered["senderSignature"]["mlDsa65Base64Url"]
            .as_str()
            .expect("signature")
            .to_string();
        let first = if signature.starts_with('A') { "B" } else { "A" };
        tampered["senderSignature"]["mlDsa65Base64Url"] =
            json!(format!("{first}{}", &signature[1..]));
        let wire = encode_fscp2_wire_v2(&tampered).expect("wire");
        assert!(verify_dm_envelope_v2(&wire).is_err());
    }

    #[test]
    fn build_rejects_plaintext_over_twenty_kib() {
        let golden = envelope_golden();
        let section = &golden["message"];
        let inputs = &section["inputs"];
        let (policy, _, _) = golden_policy(inputs);
        let plaintext = json!({
            "type": "blocks",
            "version": 2,
            "blocks": [{"kind": "text", "body": "x".repeat(21 * 1024)}],
            "clientCreatedAt": "2026-11-27T12:34:50.123Z",
            "frankingKeyBase64Url": null,
        });
        let mut rng = ZeroRandom;
        let input = DmEnvelopeInputV2 {
            conversation_uuid: uuid(&inputs["conversationUuid"]),
            key_epoch_id: uuid(&inputs["keyEpochId"]),
            message_uuid: uuid(&inputs["messageUuid"]),
            message_key_id: uuid(&inputs["messageKeyId"]),
            sender_user_uuid: uuid(&inputs["senderUserUuid"]),
            sender_device_uuid: uuid(&inputs["senderDeviceUuid"]),
            created_at: inputs["createdAt"].as_str().expect("createdAt"),
            plaintext: &plaintext,
            recipients: &[],
            sender_device_key_bundle: None,
            frank_tag_base64_url: None,
        };
        let error = build_dm_envelope_v2(&mut rng, &StaticSigner, &input, &policy)
            .expect_err("plaintext over 20 KiB must be rejected");
        assert_eq!(error.code(), "envelope_too_large");
    }

    #[test]
    fn build_rejects_malformed_plaintext() {
        let golden = envelope_golden();
        let section = &golden["message"];
        let inputs = &section["inputs"];
        let (policy, _, _) = golden_policy(inputs);
        let mut rng = ZeroRandom;
        for case in golden["plaintextNegatives"]
            .as_array()
            .expect("plaintext negatives")
        {
            let input = DmEnvelopeInputV2 {
                conversation_uuid: uuid(&inputs["conversationUuid"]),
                key_epoch_id: uuid(&inputs["keyEpochId"]),
                message_uuid: uuid(&inputs["messageUuid"]),
                message_key_id: uuid(&inputs["messageKeyId"]),
                sender_user_uuid: uuid(&inputs["senderUserUuid"]),
                sender_device_uuid: uuid(&inputs["senderDeviceUuid"]),
                created_at: inputs["createdAt"].as_str().expect("createdAt"),
                plaintext: &case["plaintext"],
                recipients: &[],
                sender_device_key_bundle: None,
                frank_tag_base64_url: None,
            };
            let error = build_dm_envelope_v2(&mut rng, &StaticSigner, &input, &policy)
                .expect_err("malformed plaintext must be rejected");
            assert_eq!(
                error.code(),
                case["expected"].as_str().expect("expected"),
                "case `{}`",
                case["label"].as_str().expect("label")
            );
            assert!(matches!(error, EnvelopeError::Plaintext(_)));
        }
    }

    #[test]
    fn open_rejects_plaintext_rules_and_oversized_padding() {
        let golden = envelope_golden();
        let section = &golden["message"];
        let inputs = &section["inputs"];
        let receiver = inputs["recipients"]
            .as_array()
            .expect("recipients")
            .iter()
            .find(|entry| entry["userUuid"] == inputs["receiverUserUuid"])
            .expect("receiver entry");
        let chain_key = ChainKey::from_bytes(bytes32(receiver, "chainKey"));
        let (message_key, _) = kdf_ck(&chain_key).expect("message key");
        let own = OwnEnvelopeRecipientV2 {
            user_uuid: uuid(&receiver["userUuid"]),
            device_uuid: uuid(&receiver["deviceUuid"]),
            device_key_id: uuid(&receiver["recipientDeviceKeyId"]),
        };
        let body_key = bytes32(inputs, "bodyKey");
        let body_nonce = bytes24(inputs, "bodyNonce");
        let body_aad = section["bodyAad"].as_str().expect("body aad");

        let invalid_plaintexts = golden["plaintextNegatives"]
            .as_array()
            .expect("plaintext negatives");
        for case in invalid_plaintexts {
            let padded = fscp_core::v2::pad_plaintext_json_v2(
                &serde_json::to_string(&case["plaintext"]).expect("plaintext json"),
            )
            .expect("padding");
            let ciphertext = aead_encrypt_v2(
                &body_key,
                &body_nonce,
                body_aad.as_bytes(),
                padded.as_bytes(),
            )
            .expect("body encryption");
            let mut tampered = section["envelope"].clone();
            tampered["ciphertextBase64Url"] = json!(encode_base64url_v2(&ciphertext));
            let wire = encode_fscp2_wire_v2(&tampered).expect("wire");
            let error = open_dm_envelope_with_message_key_v2(&wire, &own, &message_key)
                .expect_err("malformed plaintext must be rejected on open");
            assert_eq!(
                error.code(),
                case["expected"].as_str().expect("expected"),
                "open case `{}`",
                case["label"].as_str().expect("label")
            );
            assert!(matches!(error, EnvelopeError::Plaintext(_)));
        }

        let oversized_plaintext = json!({
            "type": "blocks",
            "version": 2,
            "blocks": [{"kind": "text", "body": "x".repeat(21 * 1024)}],
            "clientCreatedAt": "2026-11-27T12:34:50.123Z",
            "frankingKeyBase64Url": null,
        });
        let padded = fscp_core::v2::pad_plaintext_json_v2(
            &serde_json::to_string(&oversized_plaintext).expect("plaintext json"),
        )
        .expect("padding");
        let ciphertext = aead_encrypt_v2(
            &body_key,
            &body_nonce,
            body_aad.as_bytes(),
            padded.as_bytes(),
        )
        .expect("body encryption");
        let mut oversized = section["envelope"].clone();
        oversized["ciphertextBase64Url"] = json!(encode_base64url_v2(&ciphertext));
        let wire = encode_fscp2_wire_v2(&oversized).expect("wire");
        let error = open_dm_envelope_with_message_key_v2(&wire, &own, &message_key)
            .expect_err("oversized plaintext must be rejected");
        assert_eq!(error.code(), "envelope_too_large");
    }

    #[test]
    fn build_rejects_an_old_epoch_self_copy() {
        let golden = envelope_golden();
        let section = &golden["message"];
        let inputs = &section["inputs"];
        let (mut policy, _, _) = golden_policy(inputs);
        let old_epoch = vec![DeviceKeyRefV2 {
            user_uuid: uuid(&inputs["senderUserUuid"]),
            device_uuid: uuid_at("99999999-9999-4999-8999-999999999999"),
            device_key_id: uuid_at("88888888-8888-4888-8888-888888888888"),
        }];
        policy.sender_other_epoch_devices = Box::leak(old_epoch.into_boxed_slice());
        let recipients = golden_recipients(section);
        let chunks = random_chunks(inputs);
        let chunk_refs: Vec<&[u8]> = chunks.iter().map(Vec::as_slice).collect();
        let mut rng = FixedRandom::new(&chunk_refs);
        let signer = golden_signer(section);
        let input = DmEnvelopeInputV2 {
            conversation_uuid: uuid(&inputs["conversationUuid"]),
            key_epoch_id: uuid(&inputs["keyEpochId"]),
            message_uuid: uuid(&inputs["messageUuid"]),
            message_key_id: uuid(&inputs["messageKeyId"]),
            sender_user_uuid: uuid(&inputs["senderUserUuid"]),
            sender_device_uuid: uuid(&inputs["senderDeviceUuid"]),
            created_at: inputs["createdAt"].as_str().expect("createdAt"),
            plaintext: &inputs["plaintext"],
            recipients: &recipients,
            sender_device_key_bundle: Some(&inputs["senderBundle"]),
            frank_tag_base64_url: None,
        };
        let error = build_dm_envelope_v2(&mut rng, &signer, &input, &policy)
            .expect_err("old-epoch device must reject the send");
        assert_eq!(error.code(), "recipients_incomplete");
    }

    #[test]
    fn harness_safety_number_matches() {
        let golden = safety_golden();
        let inputs = &golden["inputs"];
        let identities: Vec<SafetyNumberIdentityV2> = inputs["identities"]
            .as_array()
            .expect("identities")
            .iter()
            .map(|identity| SafetyNumberIdentityV2 {
                user_uuid: uuid(&identity["userUuid"]),
                key_epoch_id: uuid(&identity["keyEpochId"]),
                ed25519_public_key: bytes32(identity, "ed25519PublicKey"),
                ml_dsa_65_public_key: bytes(identity, "mlDsa65PublicKey"),
            })
            .collect();
        let conversation = uuid(&inputs["conversationUuid"]);
        let forward =
            safety_number_v2(&conversation, &identities[0], &identities[1]).expect("safety number");
        assert_eq!(
            forward.preimage(),
            golden["preimage"].as_str().expect("preimage")
        );
        assert_eq!(
            forward.as_str(),
            golden["safetyNumber"].as_str().expect("safety number")
        );
        assert!(forward.matches(golden["safetyNumber"].as_str().expect("safety number")));
        assert!(!forward.matches("00"));

        let reversed = safety_number_v2(&conversation, &identities[1], &identities[0])
            .expect("reversed safety number");
        assert_eq!(reversed.preimage(), forward.preimage());
        assert_eq!(reversed.as_str(), forward.as_str());

        let mut epoch_swapped = identities[0].clone();
        epoch_swapped.key_epoch_id = identities[1].key_epoch_id;
        let negative = safety_number_v2(&conversation, &epoch_swapped, &identities[1])
            .expect("negative safety number");
        assert_eq!(
            negative.as_str(),
            golden["negatives"]["oneEpochForBoth"]["safetyNumber"]
                .as_str()
                .expect("negative")
        );
        assert_ne!(negative.as_str(), forward.as_str());

        let mut keys_swapped_low = identities[0].clone();
        keys_swapped_low.ed25519_public_key = identities[1].ed25519_public_key;
        keys_swapped_low.ml_dsa_65_public_key = identities[1].ml_dsa_65_public_key.clone();
        let mut keys_swapped_high = identities[1].clone();
        keys_swapped_high.ed25519_public_key = identities[0].ed25519_public_key;
        keys_swapped_high.ml_dsa_65_public_key = identities[0].ml_dsa_65_public_key.clone();
        let keys_negative = safety_number_v2(&conversation, &keys_swapped_low, &keys_swapped_high)
            .expect("keys swapped safety number");
        assert_eq!(
            keys_negative.as_str(),
            golden["negatives"]["keysSwappedAcrossIdentities"]["safetyNumber"]
                .as_str()
                .expect("negative")
        );
        assert_ne!(keys_negative.as_str(), forward.as_str());

        let identical = safety_number_v2(&conversation, &identities[0], &identities[0]);
        assert!(matches!(
            identical,
            Err(SafetyNumberError::IdenticalSigningKeys)
        ));
    }

    #[test]
    fn harness_ratchet_state_shape_round_trips() {
        let golden = envelope_golden();
        let section = &golden["ratchetState"];
        let canonical = bytes(section, "canonicalJsonBase64Url");
        let text = String::from_utf8(canonical.clone()).expect("state utf8");
        let state: Value = serde_json::from_str(&text).expect("state json");
        assert_eq!(
            fscp_core::v2::canonical_json_v2_bytes(&state).expect("canonical"),
            canonical
        );
        let own_device = uuid(&state["initiatorDeviceUuid"]);
        let session =
            restore_session_from_ratchet_state_v2(&state, own_device).expect("restore state");
        assert_eq!(session.role(), FscpV2SessionRole::Initiator);
        assert_eq!(
            session.session_id(),
            state["sessionIdBase64Url"].as_str().expect("session")
        );
        assert_eq!(session.ratchet().send_counter(), 2);
        assert_eq!(session.ratchet().recv_counter(), 0);
        assert_eq!(
            session.ratchet_state_base64url_v2().expect("serialize"),
            section["ratchetStateBase64Url"].as_str().expect("state")
        );
        let reserialized = session.ratchet_state_json_v2().expect("state json");
        assert_eq!(
            fscp_core::v2::canonical_json_v2_bytes(&reserialized).expect("canonical"),
            canonical
        );
        assert_eq!(reserialized, state);

        let mut with_skipped = state.clone();
        with_skipped["skipped"] = json!([{
            "dhPublic": encode_base64url_v2(&[4_u8; 32]),
            "n": 4,
            "messageKey": encode_base64url_v2(&[3_u8; 32]),
        }]);
        let restored =
            restore_session_from_ratchet_state_v2(&with_skipped, own_device).expect("restore");
        assert_eq!(restored.ratchet().skipped_key_count(), 1);
        let round_trip = restored.ratchet_state_json_v2().expect("state json");
        assert_eq!(round_trip["skipped"], with_skipped["skipped"]);

        let mut wrong_public = state.clone();
        wrong_public["dhSelfPublic"] = json!(encode_base64url_v2(&[9_u8; 32]));
        assert!(matches!(
            restore_session_from_ratchet_state_v2(&wrong_public, own_device),
            Err(crate::v2::error::StateBackupError::SelfKeyMismatch)
        ));

        let mut wrong_version = state.clone();
        wrong_version["version"] = json!(1);
        assert!(restore_session_from_ratchet_state_v2(&wrong_version, own_device).is_err());
    }

    #[test]
    fn ratchet_state_boundaries() {
        let golden = envelope_golden();
        let section = &golden["ratchetState"];
        let state: Value =
            serde_json::from_slice(&bytes(section, "canonicalJsonBase64Url")).expect("state json");
        let own_device = uuid(&state["initiatorDeviceUuid"]);

        let mut skipped = Vec::new();
        for index in 0..512_u32 {
            let mut dh_public = [0_u8; 32];
            dh_public[..4].copy_from_slice(&index.to_be_bytes());
            skipped.push(json!({
                "dhPublic": encode_base64url_v2(&dh_public),
                "n": index,
                "messageKey": encode_base64url_v2(&[5_u8; 32]),
            }));
        }
        let mut at_limit = state.clone();
        at_limit["skipped"] = Value::Array(skipped.clone());
        let restored =
            restore_session_from_ratchet_state_v2(&at_limit, own_device).expect("512 skipped");
        assert_eq!(restored.ratchet().skipped_key_count(), 512);

        let mut over_limit = state.clone();
        let mut too_many = skipped;
        too_many.push(json!({
            "dhPublic": encode_base64url_v2(&[9_u8; 32]),
            "n": 513,
            "messageKey": encode_base64url_v2(&[5_u8; 32]),
        }));
        over_limit["skipped"] = Value::Array(too_many);
        assert!(matches!(
            restore_session_from_ratchet_state_v2(&over_limit, own_device),
            Err(StateBackupError::Ratchet(
                crate::v2::error::RatchetError::RatchetLimitExceeded
            ))
        ));

        let base = restore_session_from_ratchet_state_v2(&state, own_device).expect("restore");
        let initiator_epoch = uuid(&state["initiatorKeyEpochId"]);
        let responder_epoch = uuid(&state["responderKeyEpochId"]);
        let empty_ratchet = crate::v2::ratchet::RatchetState::from_parts_v2(
            String::new(),
            base.ratchet().export_parts_v2(),
        )
        .expect("empty session id parts");
        let empty_session = FscpV2SessionState::from_restored_ratchet(
            empty_ratchet,
            own_device,
            initiator_epoch,
            responder_epoch,
            FscpV2SessionRole::Initiator,
        );
        let base_length =
            canonical_json_v2_bytes(&empty_session.ratchet_state_json_v2().expect("empty state"))
                .expect("canonical")
                .len();
        assert!(base_length < 73_729, "base state length {base_length}");

        const ACCEPT_ENCODED: usize = 98_304;
        const REJECT_ENCODED: usize = 98_306;
        assert_eq!(FSCP_V2_MAX_SESSION_STATE_BYTES, ACCEPT_ENCODED);

        for (decoded_length, encoded_length, accepted) in [
            (73_728_usize, ACCEPT_ENCODED, true),
            (73_729, REJECT_ENCODED, false),
        ] {
            let session_id_length = decoded_length - base_length;
            let ratchet = crate::v2::ratchet::RatchetState::from_parts_v2(
                "a".repeat(session_id_length),
                base.ratchet().export_parts_v2(),
            )
            .expect("boundary state parts");
            let session = FscpV2SessionState::from_restored_ratchet(
                ratchet,
                own_device,
                initiator_epoch,
                responder_epoch,
                FscpV2SessionRole::Initiator,
            );
            let value = session
                .ratchet_state_json_v2()
                .expect("boundary state json");
            let canonical = canonical_json_v2_bytes(&value).expect("canonical");
            assert_eq!(canonical.len(), decoded_length);
            assert_eq!(
                encode_base64url_v2(&canonical).len(),
                encoded_length,
                "boundary encoded length"
            );
            if accepted {
                let encoded = session
                    .ratchet_state_base64url_v2()
                    .expect("exactly 96 KiB must be accepted");
                assert_eq!(encoded.len(), ACCEPT_ENCODED);
                assert_eq!(encoded.len(), FSCP_V2_MAX_SESSION_STATE_BYTES);
            } else {
                assert!(matches!(
                    session.ratchet_state_base64url_v2(),
                    Err(StateBackupError::TooLarge)
                ));
            }
        }
    }

    #[test]
    fn replay_and_freshness_classification() {
        let golden = envelope_golden();
        let envelope =
            parse_fscp2_wire_v2(golden["message"]["wire"].as_str().expect("wire")).expect("wire");
        let created = envelope.created_at_unix_millis / 1000;
        let fresh = classify_created_at_freshness_v2(&envelope.created_at, created + 300)
            .expect("freshness");
        assert_eq!(fresh.status, FreshnessV2::Fresh);
        let stale = classify_created_at_freshness_v2(&envelope.created_at, created + 301)
            .expect("freshness");
        assert_eq!(stale.status, FreshnessV2::Stale);
        let future = classify_created_at_freshness_v2(&envelope.created_at, created - 301)
            .expect("freshness");
        assert_eq!(future.status, FreshnessV2::Future);
        assert!(classify_created_at_freshness_v2("2026-11-27T12:34:56.78Z", created).is_err());

        let device = Uuid::parse_str("22222222-2222-4222-8222-222222222222").expect("uuid");
        let seen = [MessageReplayKeyV2::new(device, envelope.message_uuid)];
        assert_eq!(
            classify_message_replay_v2(seen.iter(), &seen[0]),
            DuplicateStatusV2::Duplicate
        );
        let other = MessageReplayKeyV2::new(
            device,
            Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-23456789abcf").expect("uuid"),
        );
        assert_eq!(
            classify_message_replay_v2(seen.iter(), &other),
            DuplicateStatusV2::Fresh
        );

        assert_eq!(
            classify_ratchet_position_in_state_v2(
                None,
                &RatchetHeader {
                    session_id: "session".to_string(),
                    dh_public: X25519PublicKey::from_bytes([1_u8; 32]),
                    pn: 0,
                    n: 0,
                }
            ),
            RatchetPositionStatusV2::UnknownSession
        );
    }

    fn test_sessions() -> (
        FscpV2SessionState,
        FscpV2SessionState,
        Uuid,
        Uuid,
        Uuid,
        Uuid,
    ) {
        let initiator_user = Uuid::parse_str("11111111-1111-4111-8111-111111111111").expect("user");
        let initiator_device =
            Uuid::parse_str("22222222-2222-4222-8222-222222222222").expect("device");
        let responder_user = Uuid::parse_str("33333333-3333-4333-8333-333333333333").expect("user");
        let responder_device =
            Uuid::parse_str("44444444-4444-4444-8444-444444444444").expect("device");
        let initiator_epoch =
            Uuid::parse_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").expect("epoch");
        let responder_epoch =
            Uuid::parse_str("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb").expect("epoch");
        let session_id = encode_base64url_v2(&[9_u8; 32]);
        let context = || {
            PqxdhSessionContext::new(
                session_id.clone(),
                initiator_device,
                initiator_epoch,
                responder_epoch,
            )
        };
        let root = RootKey::from_bytes([7_u8; 32]);
        let initiator_secret = X25519SecretKey::from_bytes([1_u8; 32]);
        let initiator_keypair = X25519Keypair::from_secret(initiator_secret.clone());
        let signed_pre_key = X25519SecretKey::from_bytes([2_u8; 32]);
        let initiator = FscpV2SessionState::initiator(
            context(),
            root.clone(),
            initiator_keypair,
            signed_pre_key.public_key(),
        )
        .expect("initiator session");
        let responder = FscpV2SessionState::responder(
            context(),
            root,
            &signed_pre_key,
            initiator_secret.public_key(),
        )
        .expect("responder session");
        (
            initiator,
            responder,
            initiator_user,
            initiator_device,
            responder_user,
            responder_device,
        )
    }

    #[test]
    fn envelope_ratchet_round_trip_with_distinct_epochs() {
        let (
            mut initiator,
            mut responder,
            initiator_user,
            initiator_device,
            responder_user,
            responder_device,
        ) = test_sessions();
        let initiator_epoch =
            Uuid::parse_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").expect("epoch");
        let responder_epoch =
            Uuid::parse_str("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb").expect("epoch");
        let conversation = fscp_core::v2::conversation_uuid_dm_v2(&initiator_user, &responder_user);
        let mut rng = ZeroRandom;
        let (header, message_key) = initiator.next_sending_message_key(&mut rng).expect("send");
        let responder_device_key_id =
            fscp_core::v2::device_key_id_v2(&responder_user, &responder_device, &responder_epoch);
        let initiator_device_key_id =
            fscp_core::v2::device_key_id_v2(&initiator_user, &initiator_device, &initiator_epoch);

        let recipients = vec![RecipientEnvelopeInputV2 {
            user_uuid: responder_user,
            device_uuid: responder_device,
            recipient_device_key_id: responder_device_key_id,
            ratchet_header: header,
            handshake: None,
            message_key,
        }];
        let sender_devices = vec![DeviceKeyRefV2 {
            user_uuid: initiator_user,
            device_uuid: initiator_device,
            device_key_id: initiator_device_key_id,
        }];
        let receiver_devices = vec![DeviceKeyRefV2 {
            user_uuid: responder_user,
            device_uuid: responder_device,
            device_key_id: responder_device_key_id,
        }];
        let policy = EnvelopeRecipientPolicyV2 {
            sender_user_uuid: initiator_user,
            sender_device_uuid: initiator_device,
            receiver_user_uuid: responder_user,
            sender_devices: &sender_devices,
            receiver_devices: &receiver_devices,
            sender_other_epoch_devices: &[],
        };
        let plaintext = json!({
            "type": "blocks",
            "version": 2,
            "blocks": [{"kind": "text", "body": "ratchet round trip"}],
            "clientCreatedAt": "2026-11-27T12:34:50.123Z",
            "frankingKeyBase64Url": null,
        });
        let input = DmEnvelopeInputV2 {
            conversation_uuid: conversation,
            key_epoch_id: initiator_epoch,
            message_uuid: Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-23456789abcd").expect("uuid"),
            message_key_id: Uuid::parse_str("0192f3a4-5b6c-7abc-8def-23456789abcd").expect("uuid"),
            sender_user_uuid: initiator_user,
            sender_device_uuid: initiator_device,
            created_at: "2026-11-27T12:34:56.789Z",
            plaintext: &plaintext,
            recipients: &recipients,
            sender_device_key_bundle: None,
            frank_tag_base64_url: None,
        };
        let built =
            build_dm_envelope_v2(&mut rng, &StaticSigner, &input, &policy).expect("build envelope");
        let own = OwnEnvelopeRecipientV2 {
            user_uuid: responder_user,
            device_uuid: responder_device,
            device_key_id: responder_device_key_id,
        };
        let opened =
            open_dm_envelope_v2(&built.wire, &own, &mut responder, &mut rng).expect("open");
        assert_eq!(
            opened.plaintext_json,
            serde_json::to_string(&plaintext).expect("plaintext")
        );
        assert_eq!(opened.body_key.as_bytes(), built.body_key.as_bytes());

        let (reply_header, reply_key) =
            responder.next_sending_message_key(&mut rng).expect("reply");
        let reply_recipients = vec![RecipientEnvelopeInputV2 {
            user_uuid: initiator_user,
            device_uuid: initiator_device,
            recipient_device_key_id: initiator_device_key_id,
            ratchet_header: reply_header,
            handshake: None,
            message_key: reply_key,
        }];
        let reply_policy = EnvelopeRecipientPolicyV2 {
            sender_user_uuid: responder_user,
            sender_device_uuid: responder_device,
            receiver_user_uuid: initiator_user,
            sender_devices: &receiver_devices,
            receiver_devices: &sender_devices,
            sender_other_epoch_devices: &[],
        };
        let reply = DmEnvelopeInputV2 {
            conversation_uuid: conversation,
            key_epoch_id: responder_epoch,
            message_uuid: Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-23456789abce").expect("uuid"),
            message_key_id: Uuid::parse_str("0192f3a4-5b6c-7abc-8def-23456789abcf").expect("uuid"),
            sender_user_uuid: responder_user,
            sender_device_uuid: responder_device,
            created_at: "2026-11-27T12:34:57.789Z",
            plaintext: &plaintext,
            recipients: &reply_recipients,
            sender_device_key_bundle: None,
            frank_tag_base64_url: None,
        };
        let reply_built = build_dm_envelope_v2(&mut rng, &StaticSigner, &reply, &reply_policy)
            .expect("reply envelope");
        let own_initiator = OwnEnvelopeRecipientV2 {
            user_uuid: initiator_user,
            device_uuid: initiator_device,
            device_key_id: initiator_device_key_id,
        };
        let reply_opened =
            open_dm_envelope_v2(&reply_built.wire, &own_initiator, &mut initiator, &mut rng)
                .expect("open reply");
        assert_eq!(
            reply_opened.plaintext_json,
            serde_json::to_string(&plaintext).expect("plaintext")
        );
    }
}
