//! FCS-2 client tests against the independent Python harness goldens.
//!
//! The body is wrapped in a `#[cfg(test)]` item so `tools/check_fscp_purity.mjs`
//! masks the runtime golden reads: shipped code stays I/O-free.

#[cfg(test)]
mod golden {
    use std::path::PathBuf;

    use fscp_core::v2::{decode_base64url_strict_v2, device_key_id_v2};
    use fscp_crypto::v2::{
        MlKem768Ciphertext, MlKem768DecapsulationKey, MlKem768EncapsulationKey, SecureRandom,
        X25519Keypair, X25519PublicKey, X25519SecretKey,
    };
    use serde_json::Value;
    use uuid::Uuid;

    use crate::v2::bundle::{
        ActiveDeviceBundleV2, DeviceBundleExpectation, OneTimePreKeyPublicMaterial,
        PqxdhRecipientPublicMaterial,
    };
    use crate::v2::error::{PqxdhError, RatchetError};
    use crate::v2::pqxdh::{
        PqxdhInitiatorDerivation, PqxdhInitiatorInput, PqxdhResponderDerivation,
        PqxdhResponderInput, ResponderOneTimePreKey, derive_pqxdh_initiator,
        derive_pqxdh_responder,
    };
    use crate::v2::ratchet::{RatchetHeader, RatchetMessageClass};
    use crate::v2::session::{FscpV2SessionState, FscpV2SessionStatus};

    const INITIATOR_EPOCH: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    const RESPONDER_EPOCH: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";

    fn harness_root() -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("../../../../tools/fscp_harness");
        path
    }

    fn read_json(relative: &str) -> Value {
        let path = harness_root().join(relative);
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("invalid {}: {error}", path.display()))
    }

    fn uuid_field(value: &Value, field: &str) -> Uuid {
        Uuid::parse_str(value[field].as_str().expect(field)).expect(field)
    }

    fn epoch(value: &str) -> Uuid {
        Uuid::parse_str(value).expect("epoch uuid")
    }

    fn b64u(value: &Value, field: &str) -> Vec<u8> {
        decode_base64url_strict_v2(value[field].as_str().expect(field)).expect(field)
    }

    fn b64u32(value: &Value, field: &str) -> [u8; 32] {
        b64u(value, field).as_slice().try_into().expect(field)
    }

    fn b64u_str(value: &str) -> Vec<u8> {
        decode_base64url_strict_v2(value).expect("base64url")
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

    struct GoldenPqxdh {
        public: Value,
        initiator_golden: Value,
        responder_golden: Value,
        sender_user_uuid: Uuid,
        sender_device_uuid: Uuid,
        recipient_user_uuid: Uuid,
        recipient_device_uuid: Uuid,
        signed_pre_key_id: String,
        one_time_pre_key_id: Option<String>,
        initiator_identity: X25519SecretKey,
        initiator_ephemeral: X25519SecretKey,
        responder_identity: X25519SecretKey,
        responder_spk_dh: X25519SecretKey,
        responder_spk_kem: MlKem768DecapsulationKey,
        responder_opk_dh: Option<X25519SecretKey>,
        responder_opk_kem: Option<MlKem768DecapsulationKey>,
        recipient: PqxdhRecipientPublicMaterial,
        encapsulation_random: [u8; 32],
    }

    fn build_fixture(section: &Value, use_opk: bool) -> GoldenPqxdh {
        let inputs = section["inputs"].clone();
        let public = section["public"].clone();
        let recipient_user_uuid = uuid_field(&inputs, "recipient_user_uuid");
        let recipient_device_uuid = uuid_field(&inputs, "recipient_device_uuid");
        let signed_pre_key_id = inputs["signed_pre_key_id"]
            .as_str()
            .expect("signed_pre_key_id")
            .to_string();
        let one_time_pre_key_id = inputs["one_time_pre_key_id"].as_str().map(str::to_string);
        assert_eq!(one_time_pre_key_id.is_some(), use_opk, "fixture OPK flag");

        let responder_opk_dh = use_opk
            .then(|| {
                X25519SecretKey::from_slice(&b64u(&inputs, "responder_one_time_pre_key_dh_seed"))
            })
            .transpose()
            .expect("OPK DH seed");
        let responder_opk_kem = use_opk
            .then(|| {
                MlKem768DecapsulationKey::from_seed_slice(&b64u(
                    &inputs,
                    "responder_one_time_pre_key_kem_seed",
                ))
            })
            .transpose()
            .expect("OPK KEM seed");

        let one_time_pre_key = match (&one_time_pre_key_id, &responder_opk_dh, &responder_opk_kem) {
            (Some(pre_key_id), Some(_), Some(_)) => Some(OneTimePreKeyPublicMaterial {
                pre_key_id: pre_key_id.clone(),
                dh_public_key: X25519PublicKey::from_bytes(b64u32(
                    &public,
                    "responderOneTimePreKeyDhPublicKey",
                )),
                ml_kem_public_key: MlKem768EncapsulationKey::from_bytes(&b64u(
                    &public,
                    "responderOneTimePreKeyMlKemPublicKey",
                ))
                .expect("OPK KEM public"),
            }),
            (None, None, None) => None,
            _ => panic!("inconsistent OPK fixture"),
        };

        let recipient = PqxdhRecipientPublicMaterial {
            identity_dh_public_key: X25519PublicKey::from_bytes(b64u32(
                &public,
                "responderIdentityDhPublicKey",
            )),
            signed_pre_key_dh_public_key: X25519PublicKey::from_bytes(b64u32(
                &public,
                "responderSignedPreKeyDhPublicKey",
            )),
            signed_pre_key_ml_kem_public_key: MlKem768EncapsulationKey::from_bytes(&b64u(
                &public,
                "responderSignedPreKeyMlKemPublicKey",
            ))
            .expect("SPK KEM public"),
            signed_pre_key_id: signed_pre_key_id.clone(),
            one_time_pre_key,
        };

        GoldenPqxdh {
            public,
            initiator_golden: section["initiator"].clone(),
            responder_golden: section["responder"].clone(),
            sender_user_uuid: uuid_field(&inputs, "sender_user_uuid"),
            sender_device_uuid: uuid_field(&inputs, "sender_device_uuid"),
            recipient_user_uuid,
            recipient_device_uuid,
            signed_pre_key_id,
            one_time_pre_key_id,
            initiator_identity: X25519SecretKey::from_slice(&b64u(
                &inputs,
                "initiator_identity_dh_seed",
            ))
            .expect("IK_A seed"),
            initiator_ephemeral: X25519SecretKey::from_slice(&b64u(
                &inputs,
                "initiator_ephemeral_seed",
            ))
            .expect("EK_A seed"),
            responder_identity: X25519SecretKey::from_slice(&b64u(
                &inputs,
                "responder_identity_dh_seed",
            ))
            .expect("IK_B seed"),
            responder_spk_dh: X25519SecretKey::from_slice(&b64u(
                &inputs,
                "responder_signed_pre_key_dh_seed",
            ))
            .expect("SPK DH seed"),
            responder_spk_kem: MlKem768DecapsulationKey::from_seed_slice(&b64u(
                &inputs,
                "responder_signed_pre_key_kem_seed",
            ))
            .expect("SPK KEM seed"),
            responder_opk_dh,
            responder_opk_kem,
            recipient,
            encapsulation_random: b64u32(&inputs, "kem_encapsulation_random"),
        }
    }

    fn derive_pair(fixture: &GoldenPqxdh) -> (PqxdhInitiatorDerivation, PqxdhResponderDerivation) {
        let initiator = derive_pqxdh_initiator(&PqxdhInitiatorInput {
            sender_user_uuid: fixture.sender_user_uuid,
            sender_device_uuid: fixture.sender_device_uuid,
            sender_key_epoch_id: epoch(INITIATOR_EPOCH),
            recipient_user_uuid: fixture.recipient_user_uuid,
            recipient_device_uuid: fixture.recipient_device_uuid,
            recipient_key_epoch_id: epoch(RESPONDER_EPOCH),
            initiator_identity_dh_secret_key: &fixture.initiator_identity,
            initiator_ephemeral_dh_secret_key: &fixture.initiator_ephemeral,
            recipient: &fixture.recipient,
            ml_kem_encapsulation_random: fixture.encapsulation_random,
        })
        .expect("initiator derivation");

        let device_key_id = device_key_id_v2(
            &fixture.recipient_user_uuid,
            &fixture.recipient_device_uuid,
            &epoch(RESPONDER_EPOCH),
        );
        let handshake_device_key_id = device_key_id.to_string();
        let one_time_pre_key = match (
            &fixture.one_time_pre_key_id,
            &fixture.responder_opk_dh,
            &fixture.responder_opk_kem,
        ) {
            (Some(pre_key_id), Some(dh_secret_key), Some(ml_kem_secret_key)) => {
                Some(ResponderOneTimePreKey {
                    pre_key_id,
                    dh_secret_key,
                    ml_kem_secret_key,
                })
            }
            _ => None,
        };
        let responder = derive_pqxdh_responder(&PqxdhResponderInput {
            sender_user_uuid: fixture.sender_user_uuid,
            sender_device_uuid: fixture.sender_device_uuid,
            sender_key_epoch_id: epoch(INITIATOR_EPOCH),
            recipient_user_uuid: fixture.recipient_user_uuid,
            recipient_device_uuid: fixture.recipient_device_uuid,
            recipient_key_epoch_id: epoch(RESPONDER_EPOCH),
            sender_identity_dh_public_key: X25519PublicKey::from_bytes(b64u32(
                &fixture.public,
                "initiatorIdentityDhPublicKey",
            )),
            initiator_ephemeral_public_key: X25519PublicKey::from_bytes(b64u32(
                &fixture.public,
                "initiatorEphemeralPublicKey",
            )),
            recipient_device_key_id: device_key_id,
            handshake_recipient_device_key_id: &handshake_device_key_id,
            signed_pre_key_id: &fixture.signed_pre_key_id,
            handshake_signed_pre_key_id: &fixture.signed_pre_key_id,
            one_time_pre_key,
            handshake_one_time_pre_key_id: fixture.one_time_pre_key_id.as_deref(),
            received_session_id: fixture.initiator_golden["sessionId"]
                .as_str()
                .expect("golden sessionId"),
            identity_dh_secret_key: &fixture.responder_identity,
            signed_pre_key_dh_secret_key: &fixture.responder_spk_dh,
            signed_pre_key_ml_kem_secret_key: &fixture.responder_spk_kem,
            ml_kem_ciphertext: initiator.ml_kem_ciphertext(),
        })
        .expect("responder derivation");
        (initiator, responder)
    }

    fn assert_pqxdh_golden(
        fixture: &GoldenPqxdh,
        initiator: &PqxdhInitiatorDerivation,
        responder: &PqxdhResponderDerivation,
    ) {
        let public = &fixture.public;
        let golden_initiator = &fixture.initiator_golden;
        let golden_responder = &fixture.responder_golden;

        assert_eq!(
            fixture
                .initiator_identity
                .public_key()
                .as_bytes()
                .as_slice(),
            b64u(public, "initiatorIdentityDhPublicKey").as_slice(),
            "IK_A public"
        );
        assert_eq!(
            fixture
                .initiator_ephemeral
                .public_key()
                .as_bytes()
                .as_slice(),
            b64u(public, "initiatorEphemeralPublicKey").as_slice(),
            "EK_A public"
        );
        assert_eq!(
            fixture
                .responder_identity
                .public_key()
                .as_bytes()
                .as_slice(),
            b64u(public, "responderIdentityDhPublicKey").as_slice(),
            "IK_B public"
        );
        assert_eq!(
            fixture.responder_spk_dh.public_key().as_bytes().as_slice(),
            b64u(public, "responderSignedPreKeyDhPublicKey").as_slice(),
            "SPK_DH_B public"
        );
        assert_eq!(
            fixture
                .responder_spk_kem
                .encapsulation_key()
                .to_bytes()
                .as_slice(),
            b64u(public, "responderSignedPreKeyMlKemPublicKey").as_slice(),
            "SPK_KEM_B public"
        );
        if let Some(opk_dh) = &fixture.responder_opk_dh {
            assert_eq!(
                opk_dh.public_key().as_bytes().as_slice(),
                b64u(public, "responderOneTimePreKeyDhPublicKey").as_slice(),
                "OPK_DH_B public"
            );
        }
        if let Some(opk_kem) = &fixture.responder_opk_kem {
            assert_eq!(
                opk_kem.encapsulation_key().to_bytes().as_slice(),
                b64u(public, "responderOneTimePreKeyMlKemPublicKey").as_slice(),
                "OPK_KEM_B public"
            );
        }
        assert_eq!(
            public["oneTimePreKeyUsed"]
                .as_bool()
                .expect("oneTimePreKeyUsed"),
            fixture.one_time_pre_key_id.is_some(),
            "oneTimePreKeyUsed"
        );
        let used_kem_public = if fixture.one_time_pre_key_id.is_some() {
            b64u(public, "responderOneTimePreKeyMlKemPublicKey")
        } else {
            b64u(public, "responderSignedPreKeyMlKemPublicKey")
        };
        assert_eq!(
            used_kem_public.as_slice(),
            b64u(public, "kemPublicKey").as_slice(),
            "kemPublicKey"
        );

        assert_eq!(
            initiator.ephemeral_public_key().as_bytes().as_slice(),
            b64u(public, "initiatorEphemeralPublicKey").as_slice(),
            "EK_A public"
        );
        assert_eq!(
            initiator.ml_kem_ciphertext().as_bytes().as_slice(),
            b64u(public, "kemCiphertext").as_slice(),
            "ct_mlkem"
        );

        for (label, actual, expected) in [
            (
                "initiator dh1",
                initiator.dh_outputs.dh1.as_bytes().as_slice(),
                golden_initiator["dh1"].as_str().expect("dh1"),
            ),
            (
                "initiator dh2",
                initiator.dh_outputs.dh2.as_bytes().as_slice(),
                golden_initiator["dh2"].as_str().expect("dh2"),
            ),
            (
                "initiator dh3",
                initiator.dh_outputs.dh3.as_bytes().as_slice(),
                golden_initiator["dh3"].as_str().expect("dh3"),
            ),
        ] {
            assert_eq!(actual, b64u_str(expected).as_slice(), "{label}");
        }
        match (&initiator.dh_outputs.dh4, golden_initiator["dh4"].as_str()) {
            (Some(dh4), Some(expected)) => {
                assert_eq!(
                    dh4.as_bytes().as_slice(),
                    b64u_str(expected).as_slice(),
                    "dh4"
                );
            }
            (None, None) => {}
            _ => panic!("DH4 presence differs from the golden"),
        }

        for (label, derived, expected) in [
            (
                "initiator ssX25519",
                initiator.dh_outputs.ss_x25519.as_bytes(),
                golden_initiator["ssX25519"].as_str().expect("ssX25519"),
            ),
            (
                "initiator ssMlKem",
                initiator.dh_outputs.ss_mlkem.as_bytes().as_slice(),
                golden_initiator["ssMlKem"].as_str().expect("ssMlKem"),
            ),
            (
                "initiator transcript",
                initiator.transcript().as_slice(),
                golden_initiator["transcript"].as_str().expect("transcript"),
            ),
            (
                "initiator rootKey",
                initiator.root_key().as_bytes().as_slice(),
                golden_initiator["rootKey"].as_str().expect("rootKey"),
            ),
            (
                "responder ssX25519",
                responder.dh_outputs.ss_x25519.as_bytes(),
                golden_responder["ssX25519"].as_str().expect("ssX25519"),
            ),
            (
                "responder ssMlKem",
                responder.dh_outputs.ss_mlkem.as_bytes().as_slice(),
                golden_responder["ssMlKem"].as_str().expect("ssMlKem"),
            ),
            (
                "responder transcript",
                responder.transcript().as_slice(),
                golden_initiator["transcript"].as_str().expect("transcript"),
            ),
            (
                "responder rootKey",
                responder.root_key().as_bytes().as_slice(),
                golden_responder["rootKey"].as_str().expect("rootKey"),
            ),
        ] {
            assert_eq!(derived, b64u_str(expected).as_slice(), "{label}");
        }

        for (label, actual, expected) in [
            (
                "initiator sessionId",
                initiator.session_id(),
                golden_initiator["sessionId"].as_str().expect("sessionId"),
            ),
            (
                "responder sessionId",
                responder.session_id(),
                golden_responder["sessionId"].as_str().expect("sessionId"),
            ),
        ] {
            assert_eq!(actual, expected, "{label}");
        }

        assert_eq!(
            initiator.context().initiator_device_uuid(),
            fixture.sender_device_uuid
        );
        assert_eq!(
            initiator.context().initiator_key_epoch_id(),
            epoch(INITIATOR_EPOCH)
        );
        assert_eq!(
            initiator.context().responder_key_epoch_id(),
            epoch(RESPONDER_EPOCH)
        );
        assert_eq!(initiator.session_id(), responder.session_id());
    }

    #[test]
    fn pqxdh_with_one_time_pre_key_matches_harness() {
        let golden = read_json("goldens/pqxdh_v2.json");
        let fixture = build_fixture(&golden["withOneTimePreKey"], true);
        let (initiator, responder) = derive_pair(&fixture);
        assert_pqxdh_golden(&fixture, &initiator, &responder);
        assert!(fixture.one_time_pre_key_id.is_some());
    }

    #[test]
    fn pqxdh_without_one_time_pre_key_matches_harness() {
        let golden = read_json("goldens/pqxdh_v2.json");
        let fixture = build_fixture(&golden["withoutOneTimePreKey"], false);
        let (initiator, responder) = derive_pair(&fixture);
        assert_pqxdh_golden(&fixture, &initiator, &responder);
        assert!(initiator.dh_outputs.dh4.is_none());
        assert!(responder.dh_outputs.dh4.is_none());
    }

    #[test]
    fn responder_rejects_handshake_that_does_not_name_this_device() {
        let golden = read_json("goldens/pqxdh_v2.json");
        let fixture = build_fixture(&golden["withOneTimePreKey"], true);
        let (initiator, _) = derive_pair(&fixture);

        let device_key_id = device_key_id_v2(
            &fixture.recipient_user_uuid,
            &fixture.recipient_device_uuid,
            &epoch(RESPONDER_EPOCH),
        );
        let foreign_device = Uuid::from_u128(0x1234_5678_9abc_4def_8abc_1234_5678_9abc).to_string();
        let one_time_pre_key =
            fixture
                .one_time_pre_key_id
                .as_deref()
                .map(|pre_key_id| ResponderOneTimePreKey {
                    pre_key_id,
                    dh_secret_key: fixture.responder_opk_dh.as_ref().expect("OPK DH"),
                    ml_kem_secret_key: fixture.responder_opk_kem.as_ref().expect("OPK KEM"),
                });
        let input = PqxdhResponderInput {
            sender_user_uuid: fixture.sender_user_uuid,
            sender_device_uuid: fixture.sender_device_uuid,
            sender_key_epoch_id: epoch(INITIATOR_EPOCH),
            recipient_user_uuid: fixture.recipient_user_uuid,
            recipient_device_uuid: fixture.recipient_device_uuid,
            recipient_key_epoch_id: epoch(RESPONDER_EPOCH),
            sender_identity_dh_public_key: X25519PublicKey::from_bytes(b64u32(
                &fixture.public,
                "initiatorIdentityDhPublicKey",
            )),
            initiator_ephemeral_public_key: X25519PublicKey::from_bytes(b64u32(
                &fixture.public,
                "initiatorEphemeralPublicKey",
            )),
            recipient_device_key_id: device_key_id,
            handshake_recipient_device_key_id: &foreign_device,
            signed_pre_key_id: &fixture.signed_pre_key_id,
            handshake_signed_pre_key_id: &fixture.signed_pre_key_id,
            one_time_pre_key,
            handshake_one_time_pre_key_id: fixture.one_time_pre_key_id.as_deref(),
            received_session_id: fixture.initiator_golden["sessionId"]
                .as_str()
                .expect("sessionId"),
            identity_dh_secret_key: &fixture.responder_identity,
            signed_pre_key_dh_secret_key: &fixture.responder_spk_dh,
            signed_pre_key_ml_kem_secret_key: &fixture.responder_spk_kem,
            ml_kem_ciphertext: initiator.ml_kem_ciphertext(),
        };
        assert!(matches!(
            derive_pqxdh_responder(&input),
            Err(PqxdhError::RecipientDeviceKeyMismatch)
        ));
    }

    #[test]
    fn responder_rejects_foreign_session_id() {
        let golden = read_json("goldens/pqxdh_v2.json");
        let fixture = build_fixture(&golden["withOneTimePreKey"], true);
        let (initiator, _) = derive_pair(&fixture);

        let device_key_id = device_key_id_v2(
            &fixture.recipient_user_uuid,
            &fixture.recipient_device_uuid,
            &epoch(RESPONDER_EPOCH),
        );
        let handshake_device_key_id = device_key_id.to_string();
        let one_time_pre_key =
            fixture
                .one_time_pre_key_id
                .as_deref()
                .map(|pre_key_id| ResponderOneTimePreKey {
                    pre_key_id,
                    dh_secret_key: fixture.responder_opk_dh.as_ref().expect("OPK DH"),
                    ml_kem_secret_key: fixture.responder_opk_kem.as_ref().expect("OPK KEM"),
                });
        let input = PqxdhResponderInput {
            sender_user_uuid: fixture.sender_user_uuid,
            sender_device_uuid: fixture.sender_device_uuid,
            sender_key_epoch_id: epoch(INITIATOR_EPOCH),
            recipient_user_uuid: fixture.recipient_user_uuid,
            recipient_device_uuid: fixture.recipient_device_uuid,
            recipient_key_epoch_id: epoch(RESPONDER_EPOCH),
            sender_identity_dh_public_key: X25519PublicKey::from_bytes(b64u32(
                &fixture.public,
                "initiatorIdentityDhPublicKey",
            )),
            initiator_ephemeral_public_key: X25519PublicKey::from_bytes(b64u32(
                &fixture.public,
                "initiatorEphemeralPublicKey",
            )),
            recipient_device_key_id: device_key_id,
            handshake_recipient_device_key_id: &handshake_device_key_id,
            signed_pre_key_id: &fixture.signed_pre_key_id,
            handshake_signed_pre_key_id: &fixture.signed_pre_key_id,
            one_time_pre_key,
            handshake_one_time_pre_key_id: fixture.one_time_pre_key_id.as_deref(),
            received_session_id: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            identity_dh_secret_key: &fixture.responder_identity,
            signed_pre_key_dh_secret_key: &fixture.responder_spk_dh,
            signed_pre_key_ml_kem_secret_key: &fixture.responder_spk_kem,
            ml_kem_ciphertext: initiator.ml_kem_ciphertext(),
        };
        assert!(matches!(
            derive_pqxdh_responder(&input),
            Err(PqxdhError::SessionIdMismatch)
        ));
    }

    #[test]
    fn tampered_ciphertext_is_rejected_by_session_binding() {
        let golden = read_json("goldens/pqxdh_v2.json");
        let fixture = build_fixture(&golden["withOneTimePreKey"], true);
        let (initiator, responder) = derive_pair(&fixture);
        assert_eq!(
            initiator.root_key().as_bytes(),
            responder.root_key().as_bytes()
        );

        let mut tampered = *initiator.ml_kem_ciphertext().as_bytes();
        tampered[7] ^= 0x01;
        let tampered = MlKem768Ciphertext::from_array(tampered);
        let device_key_id = device_key_id_v2(
            &fixture.recipient_user_uuid,
            &fixture.recipient_device_uuid,
            &epoch(RESPONDER_EPOCH),
        );
        let handshake_device_key_id = device_key_id.to_string();
        let one_time_pre_key =
            fixture
                .one_time_pre_key_id
                .as_deref()
                .map(|pre_key_id| ResponderOneTimePreKey {
                    pre_key_id,
                    dh_secret_key: fixture.responder_opk_dh.as_ref().expect("OPK DH"),
                    ml_kem_secret_key: fixture.responder_opk_kem.as_ref().expect("OPK KEM"),
                });
        let derived = derive_pqxdh_responder(&PqxdhResponderInput {
            sender_user_uuid: fixture.sender_user_uuid,
            sender_device_uuid: fixture.sender_device_uuid,
            sender_key_epoch_id: epoch(INITIATOR_EPOCH),
            recipient_user_uuid: fixture.recipient_user_uuid,
            recipient_device_uuid: fixture.recipient_device_uuid,
            recipient_key_epoch_id: epoch(RESPONDER_EPOCH),
            sender_identity_dh_public_key: X25519PublicKey::from_bytes(b64u32(
                &fixture.public,
                "initiatorIdentityDhPublicKey",
            )),
            initiator_ephemeral_public_key: X25519PublicKey::from_bytes(b64u32(
                &fixture.public,
                "initiatorEphemeralPublicKey",
            )),
            recipient_device_key_id: device_key_id,
            handshake_recipient_device_key_id: &handshake_device_key_id,
            signed_pre_key_id: &fixture.signed_pre_key_id,
            handshake_signed_pre_key_id: &fixture.signed_pre_key_id,
            one_time_pre_key,
            handshake_one_time_pre_key_id: fixture.one_time_pre_key_id.as_deref(),
            received_session_id: fixture.initiator_golden["sessionId"]
                .as_str()
                .expect("sessionId"),
            identity_dh_secret_key: &fixture.responder_identity,
            signed_pre_key_dh_secret_key: &fixture.responder_spk_dh,
            signed_pre_key_ml_kem_secret_key: &fixture.responder_spk_kem,
            ml_kem_ciphertext: &tampered,
        });
        assert!(
            matches!(derived, Err(PqxdhError::SessionIdMismatch)),
            "a substituted ct_mlkem must move the transcript, not decrypt elsewhere"
        );
    }

    #[test]
    fn responder_rejects_a_low_order_sender_identity_key() {
        let golden = read_json("goldens/pqxdh_v2.json");
        let fixture = build_fixture(&golden["withOneTimePreKey"], true);
        let (initiator, _) = derive_pair(&fixture);
        let device_key_id = device_key_id_v2(
            &fixture.recipient_user_uuid,
            &fixture.recipient_device_uuid,
            &epoch(RESPONDER_EPOCH),
        );
        let handshake_device_key_id = device_key_id.to_string();
        let input = PqxdhResponderInput {
            sender_user_uuid: fixture.sender_user_uuid,
            sender_device_uuid: fixture.sender_device_uuid,
            sender_key_epoch_id: epoch(INITIATOR_EPOCH),
            recipient_user_uuid: fixture.recipient_user_uuid,
            recipient_device_uuid: fixture.recipient_device_uuid,
            recipient_key_epoch_id: epoch(RESPONDER_EPOCH),
            sender_identity_dh_public_key: X25519PublicKey::from_bytes([0_u8; 32]),
            initiator_ephemeral_public_key: X25519PublicKey::from_bytes(b64u32(
                &fixture.public,
                "initiatorEphemeralPublicKey",
            )),
            recipient_device_key_id: device_key_id,
            handshake_recipient_device_key_id: &handshake_device_key_id,
            signed_pre_key_id: &fixture.signed_pre_key_id,
            handshake_signed_pre_key_id: &fixture.signed_pre_key_id,
            one_time_pre_key: None,
            handshake_one_time_pre_key_id: None,
            received_session_id: fixture.initiator_golden["sessionId"]
                .as_str()
                .expect("sessionId"),
            identity_dh_secret_key: &fixture.responder_identity,
            signed_pre_key_dh_secret_key: &fixture.responder_spk_dh,
            signed_pre_key_ml_kem_secret_key: &fixture.responder_spk_kem,
            ml_kem_ciphertext: initiator.ml_kem_ciphertext(),
        };
        assert!(matches!(
            derive_pqxdh_responder(&input),
            Err(PqxdhError::Crypto(
                fscp_crypto::v2::V2CryptoError::X25519WeakPublicKey
            ))
        ));
    }

    fn established_sessions() -> (FscpV2SessionState, FscpV2SessionState, RatchetHeader) {
        let golden = read_json("goldens/pqxdh_v2.json");
        let fixture = build_fixture(&golden["withOneTimePreKey"], true);
        let (initiator, responder) = derive_pair(&fixture);
        let a_ratchet = X25519Keypair::from_secret(X25519SecretKey::from_bytes([0x11; 32]));
        let mut initiator_session = initiator
            .into_initiator_session(a_ratchet)
            .expect("initiator session");
        let (first_header, _) = initiator_session
            .next_sending_message_key(&mut FixedRandom::new(&[]))
            .expect("A message 0");
        let mut responder_session = responder
            .into_responder_session(&fixture.responder_spk_dh, first_header.dh_public)
            .expect("responder session");
        responder_session
            .receive_message_key(&first_header, &mut FixedRandom::new(&[]))
            .expect("B receives message 0");
        (initiator_session, responder_session, first_header)
    }

    #[test]
    fn pqxdh_session_ratchet_round_trip() {
        let golden = read_json("goldens/pqxdh_v2.json");
        let fixture = build_fixture(&golden["withOneTimePreKey"], true);
        let (initiator, responder) = derive_pair(&fixture);
        assert_eq!(initiator.session_id(), responder.session_id());

        let a_ratchet = X25519Keypair::from_secret(X25519SecretKey::from_bytes([0x11; 32]));
        let mut initiator_session = initiator
            .into_initiator_session(a_ratchet)
            .expect("initiator session");
        let (first_header, first_key) = initiator_session
            .next_sending_message_key(&mut FixedRandom::new(&[]))
            .expect("A message 0");
        assert_eq!(first_header.pn, 0);
        assert_eq!(first_header.n, 0);
        assert_eq!(
            first_header.dh_public.as_bytes(),
            X25519SecretKey::from_bytes([0x11; 32])
                .public_key()
                .as_bytes()
        );

        let mut responder_session = responder
            .into_responder_session(&fixture.responder_spk_dh, first_header.dh_public)
            .expect("responder session");
        let received = responder_session
            .receive_message_key(&first_header, &mut FixedRandom::new(&[]))
            .expect("B receives message 0");
        assert_eq!(received.as_bytes(), first_key.as_bytes());

        let (reply_header, reply_key) = responder_session
            .next_sending_message_key(&mut FixedRandom::new(&[&[0x22; 32]]))
            .expect("B reply");
        assert_eq!(reply_header.pn, 0);
        assert_eq!(reply_header.n, 0);
        let received_reply = initiator_session
            .receive_message_key(&reply_header, &mut FixedRandom::new(&[&[0x33; 32]]))
            .expect("A receives reply");
        assert_eq!(received_reply.as_bytes(), reply_key.as_bytes());

        let (next_header, next_key) = initiator_session
            .next_sending_message_key(&mut FixedRandom::new(&[]))
            .expect("A message on the new chain");
        assert_eq!(next_header.pn, 1);
        assert_eq!(next_header.n, 0);
        let received_next = responder_session
            .receive_message_key(&next_header, &mut FixedRandom::new(&[&[0x44; 32]]))
            .expect("B receives the new chain");
        assert_eq!(received_next.as_bytes(), next_key.as_bytes());

        assert_eq!(initiator_session.ratchet().skipped_key_count(), 0);
        assert_eq!(responder_session.ratchet().skipped_key_count(), 0);
    }

    #[test]
    fn out_of_order_and_duplicate_do_not_corrupt_state() {
        let (mut a, mut b, _) = established_sessions();
        let (header1, key1) = a
            .next_sending_message_key(&mut FixedRandom::new(&[]))
            .expect("A message 1");
        let (header2, key2) = a
            .next_sending_message_key(&mut FixedRandom::new(&[]))
            .expect("A message 2");
        assert_eq!((header1.n, header2.n), (1, 2));

        let received2 = b
            .receive_message_key(&header2, &mut FixedRandom::new(&[]))
            .expect("B receives message 2 first");
        assert_eq!(received2.as_bytes(), key2.as_bytes());
        assert_eq!(b.ratchet().skipped_key_count(), 1);
        assert_eq!(b.ratchet().recv_counter(), 3);

        assert_eq!(b.ratchet().classify(&header1), RatchetMessageClass::Skipped);
        let received1 = b
            .receive_message_key(&header1, &mut FixedRandom::new(&[]))
            .expect("B receives the skipped message");
        assert_eq!(received1.as_bytes(), key1.as_bytes());
        assert_eq!(b.ratchet().skipped_key_count(), 0);

        assert_eq!(
            b.ratchet().classify(&header2),
            RatchetMessageClass::Duplicate
        );
        let recv_counter = b.ratchet().recv_counter();
        let skipped_counter = b.ratchet().skipped_key_count();
        assert!(matches!(
            b.receive_message_key(&header2, &mut FixedRandom::new(&[])),
            Err(RatchetError::Duplicate)
        ));
        assert_eq!(b.ratchet().recv_counter(), recv_counter);
        assert_eq!(b.ratchet().skipped_key_count(), skipped_counter);
    }

    #[test]
    fn ratchet_limits_leave_state_untouched() {
        let (_, mut b, first_header) = established_sessions();
        assert_eq!(b.ratchet().recv_counter(), 1);

        let beyond_jump = RatchetHeader {
            session_id: first_header.session_id.clone(),
            dh_public: first_header.dh_public,
            pn: 0,
            n: 514,
        };
        assert_eq!(b.ratchet().classify(&beyond_jump), RatchetMessageClass::Gap);
        assert!(matches!(
            b.receive_message_key(&beyond_jump, &mut FixedRandom::new(&[])),
            Err(RatchetError::RatchetLimitExceeded)
        ));
        assert_eq!(b.ratchet().recv_counter(), 1);
        assert_eq!(b.ratchet().skipped_key_count(), 0);

        let at_limit = RatchetHeader {
            session_id: first_header.session_id.clone(),
            dh_public: first_header.dh_public,
            pn: 0,
            n: 513,
        };
        b.receive_message_key(&at_limit, &mut FixedRandom::new(&[]))
            .expect("a 512-message jump is the documented maximum");
        assert_eq!(b.ratchet().recv_counter(), 514);
        assert_eq!(
            b.ratchet().skipped_key_count(),
            crate::v2::FSCP_V2_MAX_SKIPPED_KEYS
        );

        let over_capacity = RatchetHeader {
            session_id: first_header.session_id.clone(),
            dh_public: first_header.dh_public,
            pn: 0,
            n: 515,
        };
        assert!(matches!(
            b.receive_message_key(&over_capacity, &mut FixedRandom::new(&[])),
            Err(RatchetError::RatchetLimitExceeded)
        ));
        assert_eq!(b.ratchet().recv_counter(), 514);
        assert_eq!(
            b.ratchet().skipped_key_count(),
            crate::v2::FSCP_V2_MAX_SKIPPED_KEYS
        );

        let pending = RatchetHeader {
            session_id: first_header.session_id.clone(),
            dh_public: first_header.dh_public,
            pn: 0,
            n: 1,
        };
        b.receive_message_key(&pending, &mut FixedRandom::new(&[]))
            .expect("a pending skipped key is still usable");
        assert_eq!(
            b.ratchet().skipped_key_count(),
            crate::v2::FSCP_V2_MAX_SKIPPED_KEYS - 1
        );
    }

    #[test]
    fn superseded_ratchet_key_replay_is_duplicate_without_state_change() {
        let (mut a, mut b, header0) = established_sessions();

        // Both messages of the first chain are delivered before the ratchet.
        let (header1, _) = a
            .next_sending_message_key(&mut FixedRandom::new(&[]))
            .expect("A message 1");
        b.receive_message_key(&header1, &mut FixedRandom::new(&[]))
            .expect("B receives message 1");

        // B replies with a new ratchet key; A ratchets and starts a new chain.
        let (reply_header, _) = b
            .next_sending_message_key(&mut FixedRandom::new(&[&[0x22; 32]]))
            .expect("B reply");
        a.receive_message_key(&reply_header, &mut FixedRandom::new(&[&[0x33; 32]]))
            .expect("A receives the reply");
        let (new_chain_header, _) = a
            .next_sending_message_key(&mut FixedRandom::new(&[]))
            .expect("A message on the new chain");
        assert_eq!(new_chain_header.pn, 2);
        assert_eq!(new_chain_header.n, 0);
        b.receive_message_key(&new_chain_header, &mut FixedRandom::new(&[&[0x44; 32]]))
            .expect("B advances the ratchet");
        assert_eq!(b.ratchet().recv_counter(), 1);

        // Snapshot the advanced state before the replay.
        let root_before = b.ratchet().root_key_for_test().as_bytes().to_vec();
        let local_secret_before = b.ratchet().local_secret_key_for_test().to_vec();
        let local_public_before = *b.ratchet().local_public_key_for_test().as_bytes();
        let remote_before = *b.ratchet().remote_public_key_for_test().as_bytes();
        let recv_before = b.ratchet().recv_counter();
        b.note_key_mismatch_suspect();
        let suspects_before = b.consecutive_key_mismatches();
        assert_eq!(suspects_before, 1);

        // Exact replay of a first-chain envelope: the DH key is superseded and
        // `pn < recv_n`, so it is a duplicate, not a new ratchet step.
        assert_eq!(
            b.ratchet().classify(&header0),
            RatchetMessageClass::Duplicate
        );
        assert_eq!(
            b.ratchet().classify(&header1),
            RatchetMessageClass::Duplicate
        );
        assert!(matches!(
            b.receive_message_key(&header0, &mut FixedRandom::new(&[])),
            Err(RatchetError::Duplicate)
        ));

        assert_eq!(
            b.ratchet().root_key_for_test().as_bytes().to_vec(),
            root_before
        );
        assert_eq!(
            b.ratchet().local_secret_key_for_test().to_vec(),
            local_secret_before
        );
        assert_eq!(
            *b.ratchet().local_public_key_for_test().as_bytes(),
            local_public_before
        );
        assert_eq!(
            *b.ratchet().remote_public_key_for_test().as_bytes(),
            remote_before
        );
        assert_eq!(b.ratchet().recv_counter(), recv_before);
        assert_eq!(b.consecutive_key_mismatches(), suspects_before);
        assert_eq!(b.status(), FscpV2SessionStatus::Ready);

        // A genuine next chain has `pn == recv_n` and is still a new ratchet key.
        let genuine_next_chain = RatchetHeader {
            session_id: header0.session_id.clone(),
            dh_public: X25519SecretKey::from_bytes([0x55; 32]).public_key(),
            pn: b.ratchet().recv_counter(),
            n: 0,
        };
        assert_eq!(genuine_next_chain.pn, recv_before);
        assert_eq!(
            b.ratchet().classify(&genuine_next_chain),
            RatchetMessageClass::NewRatchetKey
        );
    }

    #[test]
    fn foreign_session_and_duplicate_are_classified_without_state_change() {
        let (_, mut b, first_header) = established_sessions();
        let mut foreign = first_header.clone();
        foreign.session_id = "not-this-session".to_string();
        assert_eq!(
            b.ratchet().classify(&foreign),
            RatchetMessageClass::UnknownSession
        );
        let recv_counter = b.ratchet().recv_counter();
        assert!(matches!(
            b.receive_message_key(&foreign, &mut FixedRandom::new(&[])),
            Err(RatchetError::SessionIdMismatch)
        ));
        assert_eq!(b.ratchet().recv_counter(), recv_counter);
    }

    #[test]
    fn compromise_threshold_pauses_outgoing_only() {
        let (mut a, _, _) = established_sessions();
        assert_eq!(a.status(), FscpV2SessionStatus::Ready);

        assert_eq!(a.note_key_mismatch_suspect(), FscpV2SessionStatus::Ready);
        assert_eq!(a.note_key_mismatch_suspect(), FscpV2SessionStatus::Ready);
        assert_eq!(
            a.note_key_mismatch_suspect(),
            FscpV2SessionStatus::CompromisedLocal
        );
        assert!(!a.can_send());
        assert!(matches!(
            a.next_sending_message_key(&mut FixedRandom::new(&[])),
            Err(RatchetError::SessionCompromised)
        ));

        a.note_decrypted();
        assert_eq!(a.consecutive_key_mismatches(), 0);
        assert_eq!(a.status(), FscpV2SessionStatus::CompromisedLocal);
    }

    #[test]
    fn successful_decrypt_resets_the_mismatch_counter() {
        let (mut a, _, _) = established_sessions();
        a.note_key_mismatch_suspect();
        a.note_key_mismatch_suspect();
        a.note_decrypted();
        assert_eq!(a.consecutive_key_mismatches(), 0);
        assert_eq!(a.status(), FscpV2SessionStatus::Ready);
        assert_eq!(a.note_key_mismatch_suspect(), FscpV2SessionStatus::Ready);
    }

    #[test]
    fn d36_context_and_header_carry_the_expected_fields() {
        let (a, _, first_header) = established_sessions();
        assert_eq!(a.context().initiator_key_epoch_id(), epoch(INITIATOR_EPOCH));
        assert_eq!(a.context().responder_key_epoch_id(), epoch(RESPONDER_EPOCH));
        assert_eq!(
            a.key_epoch_id_for(crate::v2::FscpV2SessionRole::Initiator),
            epoch(INITIATOR_EPOCH)
        );
        assert_eq!(
            a.key_epoch_id_for(crate::v2::FscpV2SessionRole::Responder),
            epoch(RESPONDER_EPOCH)
        );
        assert_eq!(a.session_id(), first_header.session_id);

        let json = first_header.to_json_value();
        let object = json.as_object().expect("header object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec!["dhPublicBase64Url", "n", "pn", "sessionIdBase64Url"]
        );
        assert_eq!(json["n"], 0);
        assert_eq!(json["pn"], 0);
        assert_eq!(
            json["sessionIdBase64Url"].as_str().expect("sessionId"),
            a.session_id()
        );
    }

    #[test]
    fn active_bundle_verification_and_one_time_pre_key_selection() {
        let golden = read_json("goldens/device_bundle_v2.json");
        let bundle =
            ActiveDeviceBundleV2::verify(&golden["publishedActiveBundle"]).expect("published");
        let expectation = DeviceBundleExpectation {
            user_uuid: bundle.user_uuid(),
            device_uuid: bundle.device_uuid(),
            device_key_id: bundle.device_key_id(),
            key_epoch_id: bundle.key_epoch_id(),
        };
        bundle.check_expectation(&expectation).expect("expectation");

        let one_time_pre_key_id = "66666666-6666-4666-8666-666666666666";
        let with_opk = bundle
            .pqxdh_public_material(Some(one_time_pre_key_id))
            .expect("OPK material");
        assert!(with_opk.one_time_pre_key.is_some());
        assert_eq!(
            with_opk.one_time_pre_key.as_ref().expect("OPK").pre_key_id,
            one_time_pre_key_id
        );
        let fallback = bundle.pqxdh_public_material(None).expect("SPK material");
        assert!(fallback.one_time_pre_key.is_none());
        assert!(matches!(
            bundle.pqxdh_public_material(Some("00000000-0000-4000-8000-000000000000")),
            Err(PqxdhError::OneTimePreKeyUnavailable)
        ));

        let mut wrong = expectation;
        wrong.device_uuid = Uuid::nil();
        assert!(matches!(
            bundle.check_expectation(&wrong),
            Err(PqxdhError::BundleExpectationMismatch)
        ));

        let mut tampered = golden["publishedActiveBundle"].clone();
        let signature = tampered["deviceSignature"]["ed25519Base64Url"]
            .as_str()
            .expect("device signature")
            .to_string();
        let first = if signature.starts_with('A') { "B" } else { "A" };
        tampered["deviceSignature"]["ed25519Base64Url"] =
            Value::String(format!("{first}{}", &signature[1..]));
        assert!(matches!(
            ActiveDeviceBundleV2::verify(&tampered),
            Err(PqxdhError::BundleRejected(_))
        ));

        let envelope =
            ActiveDeviceBundleV2::verify(&golden["envelopeCopyBundle"]).expect("envelope copy");
        assert!(envelope.pqxdh_public_material(None).is_ok());
        assert!(matches!(
            envelope.pqxdh_public_material(Some(one_time_pre_key_id)),
            Err(PqxdhError::OneTimePreKeyUnavailable)
        ));
    }
}

#[cfg(test)]
#[path = "dm_envelope_tests.rs"]
mod dm_envelope_tests;
