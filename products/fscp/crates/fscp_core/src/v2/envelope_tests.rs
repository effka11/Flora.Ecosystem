mod envelope_golden {
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use uuid::Uuid;

    use crate::v2::aad::{
        MessageBodyAadInputV2, RecipientKeyEnvelopeAadInputV2, message_body_aad_v2,
        recipient_key_envelope_aad_v2,
    };
    use crate::v2::canonical::canonical_json_v2_bytes;
    use crate::v2::envelope::{
        DeviceKeyRefV2, EnvelopeErrorV2, EnvelopeRecipientPolicyV2, FSCP_V2_MAX_BODY_CIPHER_BYTES,
        FSCP_V2_MAX_INNER_BYTES, FSCP_V2_MAX_WIRE_CHARS, check_envelope_recipients_v2,
        encode_fscp2_wire_v2, envelope_body_aad_v2, envelope_recipient_refs_v2,
        parse_fscp2_wire_v2, recipient_key_envelope_aad_for_v2, validate_envelope_policy_v2,
        validate_message_envelope_v2, verify_envelope_sender_v2, verify_envelope_signature_v2,
    };
    use crate::v2::ids::{
        conversation_uuid_dm_v2, decode_base64url_strict_v2, device_key_id_v2, encode_base64url_v2,
    };
    use crate::v2::plaintext::{
        pad_plaintext_json_v2, padding_v2, validate_message_plaintext_v2,
        validate_padded_plaintext_json_v2,
    };

    const ENVELOPE_GOLDEN: &str =
        include_str!("../../../../../../tools/fscp_harness/goldens/envelope_v2.json");

    fn golden() -> Value {
        serde_json::from_str(ENVELOPE_GOLDEN).expect("envelope golden")
    }

    fn bytes(value: &Value, field: &str) -> Vec<u8> {
        decode_base64url_strict_v2(value[field].as_str().expect(field)).expect(field)
    }

    fn uuid(value: &Value) -> Uuid {
        value.as_str().expect("uuid string").parse().expect("uuid")
    }

    fn refs(value: &Value) -> Vec<DeviceKeyRefV2> {
        value
            .as_array()
            .expect("device array")
            .iter()
            .map(|device| DeviceKeyRefV2 {
                user_uuid: uuid(&device["userUuid"]),
                device_uuid: uuid(&device["deviceUuid"]),
                device_key_id: uuid(&device["deviceKeyId"]),
            })
            .collect()
    }

    #[test]
    fn harness_envelope_wire_matches_bytes() {
        let golden = golden();
        for section_name in ["message", "messageAcknowledged"] {
            let section = &golden[section_name];
            let wire = section["wire"].as_str().expect("wire");
            let envelope = parse_fscp2_wire_v2(wire).expect("wire parses");
            assert_eq!(envelope.version, 2);
            assert_eq!(envelope.crypto_suite, "FCS-2");
            assert_eq!(
                envelope.message_uuid,
                uuid(&section["envelope"]["messageUuid"])
            );
            assert_eq!(
                envelope.created_at,
                section["envelope"]["createdAt"]
                    .as_str()
                    .expect("createdAt")
            );
            assert_eq!(
                envelope.inner_json_bytes,
                usize::try_from(section["sizes"]["innerJsonBytes"].as_u64().expect("size"))
                    .expect("usize")
            );
            assert_eq!(
                envelope.wire_chars,
                usize::try_from(section["sizes"]["wireChars"].as_u64().expect("size"))
                    .expect("usize")
            );
            assert_eq!(
                envelope.body_ciphertext_bytes,
                usize::try_from(section["bodyCiphertextBytes"].as_u64().expect("body bytes"))
                    .expect("usize")
            );
            assert_eq!(
                envelope.signature_preimage,
                bytes(section, "signaturePreimageBase64Url")
            );
            assert_eq!(
                envelope_body_aad_v2(&envelope),
                section["bodyAad"].as_str().expect("bodyAad")
            );

            let golden_recipients = section["recipients"].as_array().expect("recipients");
            assert_eq!(envelope.recipients.len(), golden_recipients.len());
            for (recipient, golden_recipient) in envelope.recipients.iter().zip(golden_recipients) {
                assert_eq!(
                    recipient.ratchet_header.session_id_base64_url,
                    golden_recipient["sessionIdBase64Url"]
                        .as_str()
                        .expect("session id")
                );
                assert_eq!(
                    recipient.ratchet_header.dh_public_base64_url,
                    golden_recipient["dhPublicBase64Url"]
                        .as_str()
                        .expect("dh public")
                );
                assert_eq!(
                    usize::try_from(recipient.ratchet_header.pn).expect("pn"),
                    usize::try_from(golden_recipient["pn"].as_u64().expect("pn")).expect("pn")
                );
                assert_eq!(
                    recipient_key_envelope_aad_for_v2(&envelope, recipient),
                    golden_recipient["recipientAad"]
                        .as_str()
                        .expect("recipientAad")
                );
                assert_eq!(
                    recipient.canonical_bytes,
                    usize::try_from(
                        golden_recipient["canonicalEntryBytes"]
                            .as_u64()
                            .expect("canonical bytes")
                    )
                    .expect("usize")
                );
            }

            verify_envelope_signature_v2(&envelope).expect("envelope signature");
            let verified = verify_envelope_sender_v2(&envelope).expect("sender verification");
            if section_name == "message" {
                let bundle = verified.bundle.expect("bundle present with a handshake");
                assert_eq!(bundle.one_time_pre_key_count, 0);
                assert_eq!(bundle.user_uuid, envelope.sender_user_uuid);
                assert_eq!(bundle.device_uuid, envelope.sender_device_uuid);
                assert_eq!(bundle.key_epoch_id, envelope.key_epoch_id);
            } else {
                assert!(
                    verified.bundle.is_none(),
                    "acknowledged envelope has no bundle"
                );
                assert!(
                    envelope
                        .recipients
                        .iter()
                        .all(|entry| entry.handshake.is_none())
                );
            }

            let canonical_full = bytes(section, "canonicalFullBase64Url");
            let value: Value = serde_json::from_slice(&canonical_full).expect("canonical json");
            assert_eq!(
                canonical_json_v2_bytes(&value).expect("canonical"),
                canonical_full
            );
            assert_eq!(encode_fscp2_wire_v2(&value).expect("wire encoding"), wire);
            assert_eq!(
                Sha256::digest(&canonical_full)
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>(),
                section["wireSha256Hex"].as_str().expect("sha")
            );
        }
    }

    #[test]
    fn harness_envelope_policy_accepts_the_golden_recipient_set() {
        let golden = golden();
        let section = &golden["message"];
        let inputs = &section["inputs"];
        let envelope =
            parse_fscp2_wire_v2(section["wire"].as_str().expect("wire")).expect("wire parses");

        let sender_user_uuid = uuid(&inputs["senderUserUuid"]);
        let sender_device_uuid = uuid(&inputs["senderDeviceUuid"]);
        let receiver_user_uuid = uuid(&inputs["receiverUserUuid"]);
        let envelope_epoch = uuid(&inputs["keyEpochId"]);
        let receiver_epoch = uuid(&inputs["receiverKeyEpochId"]);

        let sender_devices = vec![
            DeviceKeyRefV2 {
                user_uuid: sender_user_uuid,
                device_uuid: sender_device_uuid,
                device_key_id: device_key_id_v2(
                    &sender_user_uuid,
                    &sender_device_uuid,
                    &envelope_epoch,
                ),
            },
            DeviceKeyRefV2 {
                user_uuid: sender_user_uuid,
                device_uuid: uuid(&inputs["selfCopyDeviceUuid"]),
                device_key_id: device_key_id_v2(
                    &sender_user_uuid,
                    &uuid(&inputs["selfCopyDeviceUuid"]),
                    &envelope_epoch,
                ),
            },
        ];
        let receiver_devices = vec![DeviceKeyRefV2 {
            user_uuid: receiver_user_uuid,
            device_uuid: uuid(&inputs["receiverDeviceUuid"]),
            device_key_id: device_key_id_v2(
                &receiver_user_uuid,
                &uuid(&inputs["receiverDeviceUuid"]),
                &receiver_epoch,
            ),
        }];
        let policy = EnvelopeRecipientPolicyV2 {
            sender_user_uuid,
            sender_device_uuid,
            receiver_user_uuid,
            sender_devices: &sender_devices,
            receiver_devices: &receiver_devices,
            sender_other_epoch_devices: &[],
        };

        assert_eq!(
            conversation_uuid_dm_v2(&sender_user_uuid, &receiver_user_uuid),
            envelope.conversation_uuid
        );
        validate_envelope_policy_v2(&envelope, &policy).expect("recipient policy");
        assert_eq!(
            envelope_recipient_refs_v2(&envelope).len(),
            envelope.recipients.len()
        );
        assert_eq!(sender_devices.len() - 1, 1, "one self-copy target");
    }

    #[test]
    fn harness_recipient_policy_cases() {
        let golden = golden();
        let cases = golden["recipientPolicy"]["cases"]
            .as_array()
            .expect("policy cases");
        assert!(!cases.is_empty());
        for case in cases {
            let policy_value = &case["policy"];
            let sender_devices = refs(&policy_value["senderDevices"]);
            let receiver_devices = refs(&policy_value["receiverDevices"]);
            let other_epoch = refs(&policy_value["senderOtherEpochDevices"]);
            let policy = EnvelopeRecipientPolicyV2 {
                sender_user_uuid: uuid(&policy_value["senderUserUuid"]),
                sender_device_uuid: uuid(&policy_value["senderDeviceUuid"]),
                receiver_user_uuid: uuid(&policy_value["receiverUserUuid"]),
                sender_devices: &sender_devices,
                receiver_devices: &receiver_devices,
                sender_other_epoch_devices: &other_epoch,
            };
            let recipients = refs(&case["recipients"]);
            let expected = case["expected"].as_str().expect("expected");
            let result = check_envelope_recipients_v2(&policy, &recipients);
            if expected == "ok" {
                assert!(
                    result.is_ok(),
                    "case `{}` should pass: {result:?}",
                    case["label"].as_str().expect("label")
                );
            } else {
                assert_eq!(
                    result.expect_err("case must fail").code(),
                    expected,
                    "case `{}`",
                    case["label"].as_str().expect("label")
                );
            }
        }
    }

    fn recipient_policy_case<'a>(golden: &'a Value, label: &str) -> &'a Value {
        golden["recipientPolicy"]["cases"]
            .as_array()
            .expect("policy cases")
            .iter()
            .find(|case| case["label"].as_str() == Some(label))
            .unwrap_or_else(|| {
                panic!("recipient policy case `{label}` is absent from envelope_v2.json")
            })
    }

    fn check_recipient_policy_case(case: &Value) -> Result<(), EnvelopeErrorV2> {
        let policy_value = &case["policy"];
        let sender_devices = refs(&policy_value["senderDevices"]);
        let receiver_devices = refs(&policy_value["receiverDevices"]);
        let other_epoch = refs(&policy_value["senderOtherEpochDevices"]);
        let policy = EnvelopeRecipientPolicyV2 {
            sender_user_uuid: uuid(&policy_value["senderUserUuid"]),
            sender_device_uuid: uuid(&policy_value["senderDeviceUuid"]),
            receiver_user_uuid: uuid(&policy_value["receiverUserUuid"]),
            sender_devices: &sender_devices,
            receiver_devices: &receiver_devices,
            sender_other_epoch_devices: &other_epoch,
        };
        check_envelope_recipients_v2(&policy, &refs(&case["recipients"]))
    }

    fn assert_recipient_policy_verdict(case: &Value, expected: &str) {
        let label = case["label"].as_str().expect("label");
        assert_eq!(
            case["expected"].as_str().expect("expected verdict"),
            expected,
            "golden verdict for case `{label}` changed"
        );
        let result = check_recipient_policy_case(case);
        if expected == "ok" {
            assert!(result.is_ok(), "case `{label}` should pass: {result:?}");
        } else {
            assert_eq!(
                result.expect_err("case must fail").code(),
                expected,
                "case `{label}`"
            );
        }
    }

    #[test]
    fn fscp_v2_self_copy_count_accepts_32_recipients_with_the_sending_device() {
        let golden = golden();
        let case = recipient_policy_case(&golden, "32 recipients with the sending device");
        assert_recipient_policy_verdict(case, "ok");
    }

    #[test]
    fn fscp_v2_self_copy_count_accepts_31_recipients_without_the_sending_device() {
        let golden = golden();
        let case = recipient_policy_case(&golden, "31 recipients without the sending device");
        assert_recipient_policy_verdict(case, "ok");
    }

    #[test]
    fn fscp_v2_self_copy_count_rejects_a_missing_self_copy() {
        let golden = golden();
        let case = recipient_policy_case(&golden, "missing self-copy device");
        assert_recipient_policy_verdict(case, "recipients_incomplete");
    }

    #[test]
    fn fscp_v2_self_dm_accepts_every_device_including_the_sender() {
        let golden = golden();
        let case = recipient_policy_case(&golden, "self-DM with every device");
        assert_recipient_policy_verdict(case, "ok");
    }

    #[test]
    fn fscp_v2_self_dm_rejects_a_set_without_the_sending_device() {
        let golden = golden();
        let case = recipient_policy_case(&golden, "self-DM without the sending device");
        assert_recipient_policy_verdict(case, "recipients_incomplete");
    }

    #[test]
    fn harness_padding_round_trip_and_negatives() {
        let golden = golden();
        let section = &golden["message"];
        let padded =
            String::from_utf8(bytes(section, "paddedPlaintextBase64Url")).expect("padded utf8");
        let unpadded = validate_padded_plaintext_json_v2(&padded).expect("padding validates");
        assert_eq!(
            unpadded,
            section["plaintextJson"].as_str().expect("plaintext")
        );
        assert_eq!(pad_plaintext_json_v2(&unpadded).expect("padding"), padded);
        assert_eq!(
            usize::try_from(
                section["padding"]["padLength"]
                    .as_u64()
                    .expect("pad length")
            )
            .expect("usize"),
            padded.len() - unpadded.len() - 9
        );

        for negative in golden["paddingNegatives"].as_array().expect("negatives") {
            let text =
                String::from_utf8(bytes(negative, "paddedBase64Url")).expect("negative utf8");
            let error = validate_padded_plaintext_json_v2(&text)
                .expect_err("non-canonical padding must be rejected");
            assert_eq!(
                error.code(),
                negative["expected"].as_str().expect("expected"),
                "negative `{}`",
                negative["label"].as_str().expect("label")
            );
        }
    }

    #[test]
    fn envelope_rejects_version_suite_unknown_and_non_canonical_text() {
        let golden = golden();
        let section = &golden["message"];
        let envelope = &section["envelope"];

        let mut version = envelope.clone();
        version["version"] = json!(1);
        assert!(validate_message_envelope_v2(&version).is_err());

        let mut suite = envelope.clone();
        suite["cryptoSuite"] = json!("FCS-1");
        assert!(validate_message_envelope_v2(&suite).is_err());

        let mut unknown = envelope.clone();
        unknown["extra"] = json!(1);
        assert!(validate_message_envelope_v2(&unknown).is_err());

        let mut short_date = envelope.clone();
        short_date["createdAt"] = json!("2026-11-27T12:34:56.78Z");
        assert!(validate_message_envelope_v2(&short_date).is_err());

        let canonical =
            String::from_utf8(bytes(section, "canonicalFullBase64Url")).expect("canonical utf8");
        let duplicate = canonical.replacen("\"version\":2", "\"version\":2,\"version\":2", 1);
        let duplicate_wire = format!("fscp2:{}", encode_base64url_v2(duplicate.as_bytes()));
        assert!(
            parse_fscp2_wire_v2(&duplicate_wire).is_err(),
            "duplicate object keys must be rejected"
        );

        let negative_zero = canonical.replacen("\"pn\":0", "\"pn\":-0", 1);
        assert_ne!(negative_zero, canonical, "pn field must exist");
        let negative_zero_wire = format!("fscp2:{}", encode_base64url_v2(negative_zero.as_bytes()));
        assert!(
            parse_fscp2_wire_v2(&negative_zero_wire).is_err(),
            "-0 must be rejected"
        );

        let too_long_wire = format!("fscp2:{}", "A".repeat(FSCP_V2_MAX_WIRE_CHARS));
        assert_eq!(
            parse_fscp2_wire_v2(&too_long_wire)
                .expect_err("wire limit")
                .code(),
            "envelope_too_large"
        );
        let too_long_inner = format!(
            "fscp2:{}",
            encode_base64url_v2(&vec![b' '; FSCP_V2_MAX_INNER_BYTES + 1])
        );
        assert_eq!(
            parse_fscp2_wire_v2(&too_long_inner)
                .expect_err("inner limit")
                .code(),
            "envelope_too_large"
        );

        let mut oversize_body = envelope.clone();
        oversize_body["ciphertextBase64Url"] = json!(encode_base64url_v2(&vec![
            0_u8;
            FSCP_V2_MAX_BODY_CIPHER_BYTES
                + 1
        ]));
        assert_eq!(
            validate_message_envelope_v2(&oversize_body)
                .expect_err("body limit")
                .code(),
            "envelope_too_large"
        );
    }

    #[test]
    fn envelope_signature_rejects_tampered_aad_fields() {
        let golden = golden();
        let section = &golden["message"];
        for field in ["createdAt", "messageKeyId", "conversationUuid"] {
            let mut tampered = section["envelope"].clone();
            tampered[field] = match field {
                "createdAt" => json!("2026-11-27T12:34:56.790Z"),
                "messageKeyId" => json!("0192f3a4-5b6c-7abc-8def-23456789abce"),
                _ => json!("835f0ab8-b549-5557-8220-1624a95ea516"),
            };
            let parsed = validate_message_envelope_v2(&tampered).expect("shape");
            assert!(
                verify_envelope_signature_v2(&parsed).is_err(),
                "tampered {field} must fail the hybrid signature"
            );
        }
    }

    #[test]
    fn envelope_bundle_presence_rules() {
        let golden = golden();
        let message = &golden["message"]["envelope"];
        let acknowledged = &golden["messageAcknowledged"]["envelope"];

        let mut bundle_without_handshake = acknowledged.clone();
        bundle_without_handshake["senderDeviceKeyBundle"] =
            message["senderDeviceKeyBundle"].clone();
        assert!(validate_message_envelope_v2(&bundle_without_handshake).is_err());

        let mut handshake_without_bundle = message.clone();
        handshake_without_bundle["senderDeviceKeyBundle"] = Value::Null;
        assert!(validate_message_envelope_v2(&handshake_without_bundle).is_err());

        validate_message_envelope_v2(acknowledged).expect("acknowledged shape");
    }

    #[test]
    fn bundle_envelope_copy_is_strictly_checked() {
        let golden = golden();
        let message = golden["message"]["envelope"].clone();

        fn assert_malformed(mut envelope: Value, mutate: impl FnOnce(&mut Value)) {
            mutate(&mut envelope);
            assert!(
                matches!(
                    validate_message_envelope_v2(&envelope),
                    Err(EnvelopeErrorV2::Malformed(_))
                ),
                "bundle mutation must be malformed_envelope"
            );
        }

        for (field, value) in [
            ("userUuid", "55555555-5555-4555-8555-555555555555"),
            ("deviceUuid", "66666666-6666-4666-8666-666666666666"),
            ("keyEpochId", "77777777-7777-4777-8777-777777777777"),
        ] {
            assert_malformed(message.clone(), |envelope| {
                envelope["senderDeviceKeyBundle"][field] = json!(value);
            });
        }

        assert_malformed(message.clone(), |envelope| {
            envelope["senderDeviceKeyBundle"]["signingEd25519PublicKeyBase64Url"] =
                json!(encode_base64url_v2(&[1_u8; 32]));
        });

        assert_malformed(message.clone(), |envelope| {
            envelope["senderDeviceKeyBundle"]["oneTimePreKeys"] = json!([{
                "preKeyId": "77777777-7777-4777-8777-777777777777",
                "dhPublicKeyBase64Url": encode_base64url_v2(&[2_u8; 32]),
                "mlKemPublicKeyBase64Url": encode_base64url_v2(&[3_u8; 1184]),
            }]);
        });

        assert_malformed(message.clone(), |envelope| {
            envelope["senderDeviceKeyBundle"]
                .as_object_mut()
                .expect("sender bundle")
                .remove("deviceSignature");
        });

        assert_malformed(message.clone(), |envelope| {
            envelope["senderDeviceKeyBundle"]["previewKey"] = json!("not-an-object");
        });

        assert_malformed(message, |envelope| {
            envelope["senderDeviceKeyBundle"]["accountIdentity"]
                .as_object_mut()
                .expect("account identity")
                .remove("signature");
        });
    }

    #[test]
    fn golden_plaintext_negatives_are_rejected() {
        let golden = golden();
        let positive: Value = serde_json::from_str(
            golden["message"]["plaintextJson"]
                .as_str()
                .expect("plaintext"),
        )
        .expect("plaintext json");
        validate_message_plaintext_v2(&positive).expect("positive plaintext");
        for case in golden["plaintextNegatives"]
            .as_array()
            .expect("plaintext negatives")
        {
            let error = validate_message_plaintext_v2(&case["plaintext"])
                .expect_err("plaintext negative must be rejected");
            assert_eq!(
                error.code(),
                case["expected"].as_str().expect("expected"),
                "case `{}`",
                case["label"].as_str().expect("label")
            );
        }
    }

    #[test]
    fn padding_boundaries_pin_the_step() {
        let golden = golden();
        let cases = golden["paddingBoundaries"]
            .as_array()
            .expect("padding boundaries");
        assert_eq!(cases.len(), 2);
        for case in cases {
            let text = String::from_utf8(bytes(case, "jsonBase64Url")).expect("boundary utf8");
            let padding = padding_v2(&text).expect("padding details");
            assert_eq!(
                padding.utf8_bytes as u64,
                case["utf8Bytes"].as_u64().expect("utf8Bytes")
            );
            assert_eq!(padding.step as u64, case["step"].as_u64().expect("step"));
            assert_eq!(
                padding.bucket as u64,
                case["bucketBytes"].as_u64().expect("bucket")
            );
            assert_eq!(
                padding.pad_length as u64,
                case["padLength"].as_u64().expect("padLength")
            );
            assert_eq!(
                pad_plaintext_json_v2(&text).expect("padding").as_bytes(),
                bytes(case, "paddedBase64Url").as_slice()
            );
        }
        assert_eq!(cases[0]["step"].as_u64(), Some(256));
        assert_eq!(cases[1]["step"].as_u64(), Some(1024));
    }

    #[test]
    fn frank_tag_aad_lines_use_the_literal_field() {
        let tag = encode_base64url_v2(&[0x5a_u8; 32]);
        let body = message_body_aad_v2(&MessageBodyAadInputV2 {
            conversation_uuid: "2028c4d6-f04e-54ad-8b8d-ad0158b928b9",
            key_epoch_id: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            message_uuid: "0192f3a4-5b6c-7d8e-9f01-23456789abcd",
            message_key_id: "0192f3a4-5b6c-7abc-8def-23456789abcd",
            sender_user_uuid: "11111111-1111-4111-8111-111111111111",
            sender_device_uuid: "22222222-2222-4222-8222-222222222222",
            created_at: "2026-11-27T12:34:56.789Z",
            frank_tag_base64_url: Some(&tag),
        });
        assert!(body.ends_with(&format!("FCS-2 | frank:{tag}")));
        let recipient = recipient_key_envelope_aad_v2(&RecipientKeyEnvelopeAadInputV2 {
            conversation_uuid: "2028c4d6-f04e-54ad-8b8d-ad0158b928b9",
            key_epoch_id: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
            message_uuid: "0192f3a4-5b6c-7d8e-9f01-23456789abcd",
            message_key_id: "0192f3a4-5b6c-7abc-8def-23456789abcd",
            sender_user_uuid: "11111111-1111-4111-8111-111111111111",
            sender_device_uuid: "22222222-2222-4222-8222-222222222222",
            recipient_user_uuid: "33333333-3333-4333-8333-333333333333",
            recipient_device_uuid: "44444444-4444-4444-8444-444444444444",
            recipient_device_key_id: "b5b3fc4c-777e-524f-82cc-2af778a417a4",
            session_id_base64_url: "_ziMHIPN5VbcK7cdJr_nLSRB_2YQd8aCQbANbXpBuNU",
            dh_public_base64_url: "tmNOv9jDqXuYfTC90t2ZC_bzhJBoNHKXR4n4po-J8nU",
            pn: 0,
            n: 0,
            frank_tag_base64_url: Some(&tag),
        });
        assert!(recipient.ends_with(&format!(" | frank:{tag}")));
    }
}
