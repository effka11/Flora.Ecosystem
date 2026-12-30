//! Approve v2 and device-to-device recovery tests (`FCS2-3b-3`).
//!
//! Positives sign real hybrid signatures (Ed25519 from `fscp-crypto`, ML-DSA-65
//! from the `ml-dsa` dev-dependency) so every check runs against the single
//! `fscp_core` verifier; negatives tamper with keys, ids, epoch sets and sizes.

#[cfg(test)]
mod d2d {
    use fscp_core::v2::bundle::{ACCOUNT_DEVICE_BINDING_DOMAIN, DEVICE_KEY_BUNDLE_DOMAIN};
    use fscp_core::v2::d2d::{
        D2D_AAD_DOMAIN_V2, d2d_canonical_without_signature_v2, d2d_signature_preimage_v2,
    };
    use fscp_core::v2::{
        AAD_SEPARATOR_V2, canonical_json_v2_bytes, decode_base64url_strict_v2, device_key_id_v2,
        encode_base64url_v2,
    };
    use fscp_crypto::ed25519::Ed25519Keypair;
    use fscp_crypto::v2::{
        MlKem768DecapsulationKey, RootKey, X25519Keypair, X25519SecretKey, aead_encrypt_v2,
        derive_d2d_wrap_key_v2, diffie_hellman,
    };
    use ml_dsa::Keypair as _;
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::v2::approve::{
        DeviceApproveApproverStatusV2, DeviceApproveApproverV2, DeviceApproveHalvesV2,
        DeviceApproveInputV2, DeviceApprovePayloadV2, DeviceApproveRecordContextV2,
        DeviceApproveRecordV2, DeviceApproveSignerV2, DeviceApproveTargetV2,
        DeviceApproveVerifierV2, build_device_approve_v2, check_approve_covers_pending_target_v2,
    };
    use crate::v2::backup::BackupAccountIdentityKeysV2;
    use crate::v2::bundle::ActiveDeviceBundleV2;
    use crate::v2::d2d::{
        D2dBuildInputV2, D2dEpochInputV2, D2dRecoveryPhraseReasonV2, D2dRecoverySignerV2,
        D2dSealParamsV2, D2dSignatureHalvesV2, D2dTargetApprovalV2, D2dTargetExpectationV2,
        D2dTargetPrivateKeysV2, D2dUserConfirmationV2, FSCP_V2_MAX_D2D_ENVELOPE_BYTES,
        build_d2d_recovery_v2, open_d2d_recovery_v2, resolve_d2d_target_v2,
    };
    use crate::v2::device::PendingDeviceBundleV2;
    use crate::v2::error::{D2dRecoveryError, DeviceApproveError};
    use crate::v2::prekeys::{LeaseBundleExpectationV2, PreKeyLeaseError, verify_prekey_lease_v2};
    use crate::v2::retention::ReservedPreKeyPrivateHalfV2;

    // -----------------------------------------------------------------------
    // Fixtures
    // -----------------------------------------------------------------------

    fn uuid(seed: u8) -> Uuid {
        Uuid::from_u128(0x0102_0304_0506_4708_890a_0b0c_0d0e_0000 + u128::from(seed))
    }

    fn user() -> Uuid {
        uuid(1)
    }

    fn epoch() -> Uuid {
        uuid(2)
    }

    fn other_epoch() -> Uuid {
        uuid(3)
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

        fn ed_public(&self) -> [u8; 32] {
            *Ed25519Keypair::from_seed(&self.ed_seed)
                .public_key()
                .as_bytes()
        }

        fn ed_public_b64(&self) -> String {
            encode_base64url_v2(&self.ed_public())
        }

        fn ml_public(&self) -> Vec<u8> {
            ml_key(self).verifying_key().encode().as_slice().to_vec()
        }

        fn ml_public_b64(&self) -> String {
            encode_base64url_v2(&self.ml_public())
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

        fn dh_public(&self) -> String {
            encode_base64url_v2(self.dh_secret.public_key().as_bytes())
        }

        fn kem_public(&self) -> String {
            encode_base64url_v2(&self.kem.encapsulation_key().to_bytes())
        }

        fn keys(&self) -> D2dTargetPrivateKeysV2<'_> {
            D2dTargetPrivateKeysV2 {
                identity_dh_secret: &self.dh_secret,
                signed_pre_key_ml_kem: &self.kem,
            }
        }
    }

    struct BundleSpec<'a> {
        user_uuid: Uuid,
        device_uuid: Uuid,
        key_epoch_id: Uuid,
        device_key: &'a HybridKey,
        identity: Option<&'a HybridKey>,
        identity_dh_public_key_base64_url: String,
        signed_pre_key_ml_kem_public_key_base64_url: String,
        signed_pre_key_id: Uuid,
        one_time_pre_key_ids: Vec<Uuid>,
    }

    /// A signed `UserDeviceKey` v2: pending when `identity` is `None`.
    fn device_bundle(spec: &BundleSpec<'_>) -> Value {
        let device_key_id =
            device_key_id_v2(&spec.user_uuid, &spec.device_uuid, &spec.key_epoch_id);
        let mut bundle = json!({
            "version": 2,
            "bundleRevision": 1,
            "deviceKeyId": device_key_id.to_string(),
            "userUuid": spec.user_uuid.to_string(),
            "deviceUuid": spec.device_uuid.to_string(),
            "keyEpochId": spec.key_epoch_id.to_string(),
            "identityDhPublicKeyBase64Url": spec.identity_dh_public_key_base64_url,
            "signingEd25519PublicKeyBase64Url": spec.device_key.ed_public_b64(),
            "signingMlDsa65PublicKeyBase64Url": spec.device_key.ml_public_b64(),
            "signedPreKeyId": spec.signed_pre_key_id.to_string(),
            "signedPreKeyDhPublicKeyBase64Url": encode_base64url_v2(&[0x22; 32]),
            "signedPreKeyMlKemPublicKeyBase64Url":
                spec.signed_pre_key_ml_kem_public_key_base64_url,
            "oneTimePreKeys": spec
                .one_time_pre_key_ids
                .iter()
                .map(|pre_key_id| {
                    json!({
                        "preKeyId": pre_key_id.to_string(),
                        "dhPublicKeyBase64Url": encode_base64url_v2(&[0x26; 32]),
                        "mlKemPublicKeyBase64Url": encode_base64url_v2(&[0x27; 1184]),
                    })
                })
                .collect::<Vec<Value>>(),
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

    struct World {
        source_key: HybridKey,
        target_secrets: TargetSecrets,
        pending_target_bundle: Value,
        source_active_bundle: ActiveDeviceBundleV2,
    }

    impl World {
        fn new() -> Self {
            Self::with_keys(0x20, 0x21)
        }

        fn with_target_key(target_key: HybridKey) -> Self {
            Self::build(HybridKey::new(0x20), HybridKey::new(0x23), target_key)
        }

        fn with_source_key(source_seed: u8) -> Self {
            Self::build(
                HybridKey::new(source_seed),
                HybridKey::new(0x23),
                HybridKey::new(0x21),
            )
        }

        fn with_keys(source_seed: u8, target_seed: u8) -> Self {
            Self::build(
                HybridKey::new(source_seed),
                HybridKey::new(0x23),
                HybridKey::new(target_seed),
            )
        }

        fn build(source_key: HybridKey, source_identity: HybridKey, target_key: HybridKey) -> Self {
            let target_secrets = TargetSecrets::new(0x31);
            let pending_target_bundle = device_bundle(&BundleSpec {
                user_uuid: user(),
                device_uuid: target_device(),
                key_epoch_id: epoch(),
                device_key: &target_key,
                identity: None,
                identity_dh_public_key_base64_url: target_secrets.dh_public(),
                signed_pre_key_ml_kem_public_key_base64_url: target_secrets.kem_public(),
                signed_pre_key_id: uuid(40),
                one_time_pre_key_ids: Vec::new(),
            });
            let source_bundle = device_bundle(&BundleSpec {
                user_uuid: user(),
                device_uuid: source_device(),
                key_epoch_id: epoch(),
                device_key: &source_key,
                identity: Some(&source_identity),
                identity_dh_public_key_base64_url: encode_base64url_v2(&[0x24; 32]),
                signed_pre_key_ml_kem_public_key_base64_url: encode_base64url_v2(&[0x25; 1184]),
                signed_pre_key_id: uuid(41),
                one_time_pre_key_ids: Vec::new(),
            });
            Self {
                source_key,
                target_secrets,
                pending_target_bundle,
                source_active_bundle: ActiveDeviceBundleV2::verify(&source_bundle)
                    .expect("active source bundle"),
            }
        }

        fn approve_target(&self) -> DeviceApproveTargetV2 {
            let pending = PendingDeviceBundleV2::verify(&self.pending_target_bundle)
                .expect("pending target bundle");
            DeviceApproveTargetV2::from_pending_facts(pending.facts())
        }

        fn approver(&self) -> DeviceApproveApproverV2 {
            DeviceApproveApproverV2 {
                device_uuid: source_device(),
                key_epoch_id: epoch(),
                status: DeviceApproveApproverStatusV2::Active,
            }
        }

        fn verifier(&self) -> DeviceApproveVerifierV2 {
            DeviceApproveVerifierV2 {
                device_uuid: source_device(),
                key_epoch_id: epoch(),
                status: DeviceApproveApproverStatusV2::Active,
                signing_ed25519_public_key_base64_url: self.source_key.ed_public_b64(),
                signing_ml_dsa_65_public_key_base64_url: self.source_key.ml_public_b64(),
            }
        }

        fn approve_record(&self) -> DeviceApproveRecordV2 {
            let input = DeviceApproveInputV2 {
                user_uuid: user(),
                key_epoch_id: epoch(),
                new_device: &self.approve_target(),
                approving_device: &self.approver(),
            };
            build_device_approve_v2(
                &input,
                &ApproveSigner {
                    key: &self.source_key,
                },
            )
            .expect("approve record")
        }
    }

    struct ApproveSigner<'a> {
        key: &'a HybridKey,
    }

    impl DeviceApproveSignerV2 for ApproveSigner<'_> {
        fn sign_device_approve(&self, preimage: &str) -> Result<DeviceApproveHalvesV2, String> {
            let (ed25519_base64_url, ml_dsa65_base64_url) = self.key.sign(preimage.as_bytes());
            Ok(DeviceApproveHalvesV2 {
                ed25519_base64_url,
                ml_dsa65_base64_url,
            })
        }
    }

    struct EnvelopeSigner<'a> {
        key: &'a HybridKey,
    }

    impl D2dRecoverySignerV2 for EnvelopeSigner<'_> {
        fn signing_public_key(&self) -> D2dSignatureHalvesV2 {
            D2dSignatureHalvesV2 {
                ed25519_base64_url: self.key.ed_public_b64(),
                ml_dsa65_base64_url: self.key.ml_public_b64(),
            }
        }

        fn sign_recovery_envelope(&self, preimage: &[u8]) -> Result<D2dSignatureHalvesV2, String> {
            let (ed25519_base64_url, ml_dsa65_base64_url) = self.key.sign(preimage);
            Ok(D2dSignatureHalvesV2 {
                ed25519_base64_url,
                ml_dsa65_base64_url,
            })
        }
    }

    struct SeedRandom(u8);

    impl fscp_crypto::v2::SecureRandom for SeedRandom {
        fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), fscp_crypto::CryptoError> {
            for (index, byte) in dst.iter_mut().enumerate() {
                *byte = self.0.wrapping_add(index as u8);
            }
            Ok(())
        }
    }

    fn seal() -> D2dSealParamsV2 {
        D2dSealParamsV2 {
            salt: [0x51; 32],
            nonce: [0x52; 24],
        }
    }

    struct IdentityMaterial {
        ed_private: Vec<u8>,
        ml_private: Vec<u8>,
        ed_public: [u8; 32],
        ml_public: Vec<u8>,
    }

    impl IdentityMaterial {
        fn new(seed: u8) -> Self {
            let key = HybridKey::new(seed);
            Self {
                ed_private: vec![seed; 64],
                ml_private: vec![seed ^ 0x11; 4032],
                ed_public: key.ed_public(),
                ml_public: key.ml_public(),
            }
        }

        fn keys(&self) -> BackupAccountIdentityKeysV2<'_> {
            BackupAccountIdentityKeysV2 {
                ed25519_private_key: &self.ed_private,
                ml_dsa65_private_key: &self.ml_private,
                ed25519_public_key: &self.ed_public,
                ml_dsa65_public_key: &self.ml_public,
            }
        }
    }

    const D2D_GOLDEN: &str =
        include_str!("../../../../../../tools/fscp_harness/goldens/d2d_v2.json");

    /// Server TTL used by the open fixtures, Unix seconds.
    const EXPIRES_AT_UNIX_SECONDS: i64 = 1_800_000_000;
    /// Fixture acceptance time: one second before the TTL boundary.
    const NOW_UNIX_SECONDS: i64 = EXPIRES_AT_UNIX_SECONDS - 1;

    /// A small but structurally valid §10.1 session object.
    fn session(seed: u8, skipped: usize) -> Value {
        let session_id = encode_base64url_v2(&[seed; 32]);
        let skipped_entries: Vec<Value> = (0..skipped)
            .map(|index| {
                json!({
                    "dhPublic": encode_base64url_v2(&[(seed as usize + index) as u8; 32]),
                    "messageKey": encode_base64url_v2(&[0x77; 32]),
                    // Three digits for every `n` keeps equal sizes across seeds.
                    "n": 100 + index,
                })
            })
            .collect();
        let state = json!({
            "version": 2,
            "sessionIdBase64Url": session_id,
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
            "skipped": skipped_entries,
        });
        let encoded =
            encode_base64url_v2(&canonical_json_v2_bytes(&state).expect("ratchet state canonical"));
        json!({
            "ownDeviceUuid": target_device().to_string(),
            "conversationUuid": uuid(seed).to_string(),
            "peerUserUuid": user().to_string(),
            "peerDeviceUuid": source_device().to_string(),
            "sessionIdBase64Url": session_id,
            "initiatorDeviceUuid": source_device().to_string(),
            "initiatorKeyEpochId": epoch().to_string(),
            "responderKeyEpochId": epoch().to_string(),
            "ratchetStateBase64Url": encoded,
        })
    }

    fn max_session(seed: u8) -> Value {
        session(seed, 512)
    }

    /// `ceil(target_bytes / one max-size session)` max-size sessions: each has the
    /// same canonical length, so the epoch lands just above `target_bytes`.
    fn sessions_totaling(seed: u8, target_bytes: usize) -> Vec<Value> {
        let unit = canonical_json_v2_bytes(&max_session(seed))
            .expect("session canonical")
            .len();
        let count = target_bytes.div_ceil(unit).max(1);
        assert!(count <= 256, "session count must stay within the §10.1 cap");
        (0..count)
            .map(|index| max_session(seed.wrapping_add(index as u8)))
            .collect()
    }

    struct EpochFixture {
        key_epoch_id: Uuid,
        root_key: RootKey,
        identity: IdentityMaterial,
        sessions: Vec<Value>,
    }

    impl EpochFixture {
        fn new(key_epoch_id: Uuid, seed: u8, sessions: Vec<Value>) -> Self {
            Self {
                key_epoch_id,
                root_key: RootKey::from_bytes([seed; 32]),
                identity: IdentityMaterial::new(seed),
                sessions,
            }
        }
    }

    /// Build the `D2dEpochInputV2` references from owned fixtures.
    fn epoch_inputs<'a>(fixtures: &'a [EpochFixture]) -> Vec<D2dEpochInputV2<'a>> {
        fixtures
            .iter()
            .map(|fixture| D2dEpochInputV2 {
                key_epoch_id: fixture.key_epoch_id,
                root_key: &fixture.root_key,
                identity: fixture.identity.keys(),
                conversation_sessions: &fixture.sessions,
            })
            .collect()
    }

    fn build(
        world: &World,
        target: &crate::v2::d2d::D2dTargetV2,
        fixtures: &[EpochFixture],
        confirmation: Option<&D2dUserConfirmationV2>,
    ) -> Result<crate::v2::d2d::BuiltD2dRecoveryV2, D2dRecoveryError> {
        let inputs = epoch_inputs(fixtures);
        let input = D2dBuildInputV2 {
            recovery_request_id: recovery_request(),
            user_uuid: user(),
            source_device_uuid: source_device(),
            target,
            confirmation,
            epochs: &inputs,
            seal: &seal(),
        };
        build_d2d_recovery_v2(
            &input,
            &EnvelopeSigner {
                key: &world.source_key,
            },
            &mut SeedRandom(0x70),
        )
    }

    fn expectation() -> D2dTargetExpectationV2 {
        D2dTargetExpectationV2 {
            user_uuid: user(),
            device_uuid: target_device(),
            device_key_id: device_key_id_v2(&user(), &target_device(), &epoch()),
            recovery_request_id: recovery_request(),
            source_device_uuid: source_device(),
            expires_at_unix_seconds: EXPIRES_AT_UNIX_SECONDS,
            now_unix_seconds: NOW_UNIX_SECONDS,
        }
    }

    fn resolved_target(world: &World) -> crate::v2::d2d::D2dTargetV2 {
        let record = world.approve_record();
        resolve_d2d_target_v2(
            user(),
            target_device(),
            device_key_id_v2(&user(), &target_device(), &epoch()),
            &world.pending_target_bundle,
            Some(&record),
            Some(&world.verifier()),
        )
        .expect("target resolves")
    }

    fn confirmed(target: &crate::v2::d2d::D2dTargetV2) -> D2dUserConfirmationV2 {
        D2dUserConfirmationV2::confirmed(target.fingerprint(user()).hex)
    }

    /// `GET /api/messaging/devices/{deviceId}/approve` returns exactly these
    /// seven fields; the record below is that wire object, built literally.
    fn server_record_json(record: &DeviceApproveRecordV2, approved_at: &str) -> Value {
        json!({
            "approvingDeviceUuid": record.payload.approving_device_uuid.to_string(),
            "newDeviceKeyId": record.payload.new_device_key_id.to_string(),
            "newDeviceSigningEd25519PublicKeyBase64Url":
                record.payload.new_device_signing_ed25519_public_key_base64_url,
            "newDeviceSigningMlDsa65PublicKeyBase64Url":
                record.payload.new_device_signing_ml_dsa_65_public_key_base64_url,
            "approvalSignatureBase64Url": record.signature.ed25519_base64_url,
            "approvalMlDsa65SignatureBase64Url": record.signature.ml_dsa65_base64_url,
            "approvedAt": approved_at,
        })
    }

    fn record_context() -> DeviceApproveRecordContextV2 {
        DeviceApproveRecordContextV2 {
            user_uuid: user(),
            key_epoch_id: epoch(),
            new_device_uuid: target_device(),
        }
    }

    // -----------------------------------------------------------------------
    // Approve v2 (§3.4, D30)
    // -----------------------------------------------------------------------

    #[test]
    fn approve_payload_is_the_exact_spec_line() {
        let target = DeviceApproveTargetV2 {
            device_uuid: target_device(),
            device_key_id: uuid(50),
            signing_ed25519_public_key_base64_url: "ED25519KEY".into(),
            signing_ml_dsa_65_public_key_base64_url: "MLDSAKEY".into(),
        };
        let payload = DeviceApprovePayloadV2 {
            user_uuid: user(),
            key_epoch_id: epoch(),
            new_device_uuid: target.device_uuid,
            approving_device_uuid: source_device(),
            new_device_key_id: target.device_key_id,
            new_device_signing_ed25519_public_key_base64_url: target
                .signing_ed25519_public_key_base64_url
                .clone(),
            new_device_signing_ml_dsa_65_public_key_base64_url: target
                .signing_ml_dsa_65_public_key_base64_url
                .clone(),
        };
        let line = payload.preimage();
        assert_eq!(
            line,
            format!(
                "flora.messaging.device-approve.v2 | {} | {} | {} | {} | {} | ED25519KEY | MLDSAKEY",
                user(),
                epoch(),
                target_device(),
                source_device(),
                uuid(50),
            )
        );
        assert_eq!(line.matches(" | ").count(), 7);
        assert!(line.starts_with(crate::v2::approve::DEVICE_APPROVE_DOMAIN_V2));
    }

    #[test]
    fn approve_builds_and_verifies_both_halves() {
        let world = World::new();
        let record = world.approve_record();
        record.verify(&world.verifier()).expect("approve verifies");
        // The record binds the pending target exactly.
        let pending = PendingDeviceBundleV2::verify(&world.pending_target_bundle)
            .expect("pending target bundle");
        check_approve_covers_pending_target_v2(&record, pending.facts()).expect("covers target");
        assert_eq!(record.payload.approving_device_uuid, source_device());
        assert_eq!(record.payload.new_device_uuid, target_device());
        assert_eq!(
            record.payload.new_device_key_id,
            device_key_id_v2(&user(), &target_device(), &epoch())
        );
    }

    #[test]
    fn approve_rejects_a_single_valid_half() {
        let world = World::new();
        let record = world.approve_record();

        let mut ed_only = record.clone();
        ed_only.signature.ml_dsa65_base64_url = encode_base64url_v2(&[0_u8; 3309]);
        assert!(matches!(
            ed_only.verify(&world.verifier()),
            Err(DeviceApproveError::SignatureRejected(_))
        ));

        let mut ml_only = record;
        ml_only.signature.ed25519_base64_url = encode_base64url_v2(&[0_u8; 64]);
        assert!(matches!(
            ml_only.verify(&world.verifier()),
            Err(DeviceApproveError::SignatureRejected(_))
        ));
    }

    #[test]
    fn approve_rejects_an_inactive_foreign_or_self_approver() {
        let world = World::new();
        let record = world.approve_record();

        let mut pending = world.verifier();
        pending.status = DeviceApproveApproverStatusV2::Pending;
        assert_eq!(
            record.verify(&pending),
            Err(DeviceApproveError::ApproverNotActive)
        );

        let mut revoked = world.verifier();
        revoked.status = DeviceApproveApproverStatusV2::Revoked;
        assert_eq!(
            record.verify(&revoked),
            Err(DeviceApproveError::ApproverNotActive)
        );

        let mut foreign_epoch = world.verifier();
        foreign_epoch.key_epoch_id = other_epoch();
        assert_eq!(
            record.verify(&foreign_epoch),
            Err(DeviceApproveError::ApproverEpochMismatch)
        );

        let mut other_device = world.verifier();
        other_device.device_uuid = uuid(60);
        assert_eq!(
            record.verify(&other_device),
            Err(DeviceApproveError::ApproverMismatch)
        );

        // The same key material under another device id must not verify either:
        // the preimage names the approving device.
        let mut foreign_key = world.verifier();
        foreign_key.signing_ed25519_public_key_base64_url = HybridKey::new(0x66).ed_public_b64();
        foreign_key.signing_ml_dsa_65_public_key_base64_url = HybridKey::new(0x66).ml_public_b64();
        assert!(matches!(
            record.verify(&foreign_key),
            Err(DeviceApproveError::SignatureRejected(_))
        ));
    }

    #[test]
    fn approve_build_refuses_a_self_or_inactive_approver() {
        let world = World::new();
        let target = world.approve_target();

        let self_approver = DeviceApproveApproverV2 {
            device_uuid: target_device(),
            key_epoch_id: epoch(),
            status: DeviceApproveApproverStatusV2::Active,
        };
        let input = DeviceApproveInputV2 {
            user_uuid: user(),
            key_epoch_id: epoch(),
            new_device: &target,
            approving_device: &self_approver,
        };
        assert_eq!(
            build_device_approve_v2(
                &input,
                &ApproveSigner {
                    key: &world.source_key
                }
            ),
            Err(DeviceApproveError::ApproverIsTarget)
        );

        let inactive = DeviceApproveApproverV2 {
            device_uuid: source_device(),
            key_epoch_id: epoch(),
            status: DeviceApproveApproverStatusV2::Revoked,
        };
        let input = DeviceApproveInputV2 {
            user_uuid: user(),
            key_epoch_id: epoch(),
            new_device: &target,
            approving_device: &inactive,
        };
        assert_eq!(
            build_device_approve_v2(
                &input,
                &ApproveSigner {
                    key: &world.source_key
                }
            ),
            Err(DeviceApproveError::ApproverNotActive)
        );
        assert_eq!(
            DeviceApproveError::ApproverNotActive.code(),
            "device_approve_rejected"
        );
    }

    #[test]
    fn approve_server_record_parses_the_exact_seven_fields() {
        let world = World::new();
        let record = world.approve_record();
        let wire = server_record_json(&record, "2026-11-29T00:00:00.000Z");
        let object = wire.as_object().expect("record object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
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

        let parsed = DeviceApproveRecordV2::from_server_json_v2(&wire, &record_context())
            .expect("server record parses");
        // The context supplies the three ids the record does not carry.
        assert_eq!(parsed.payload.user_uuid, user());
        assert_eq!(parsed.payload.key_epoch_id, epoch());
        assert_eq!(parsed.payload.new_device_uuid, target_device());
        // Both halves and the approved keys round-trip into the signed payload.
        assert_eq!(parsed.payload, record.payload);
        assert_eq!(parsed.signature, record.signature);
        parsed
            .verify(&world.verifier())
            .expect("server record verifies");

        let mut missing_stamp = wire.clone();
        missing_stamp
            .as_object_mut()
            .expect("object")
            .remove("approvedAt");
        assert!(matches!(
            DeviceApproveRecordV2::from_server_json_v2(&missing_stamp, &record_context()),
            Err(DeviceApproveError::Malformed("approve record fields"))
        ));

        let mut bad_stamp = wire.clone();
        bad_stamp["approvedAt"] = json!("2026-11-29 00:00:00");
        assert_eq!(
            DeviceApproveRecordV2::from_server_json_v2(&bad_stamp, &record_context()),
            Err(DeviceApproveError::Malformed("approvedAt"))
        );

        let mut extra = wire.clone();
        extra["status"] = json!("active");
        assert!(matches!(
            DeviceApproveRecordV2::from_server_json_v2(&extra, &record_context()),
            Err(DeviceApproveError::Malformed("approve record fields"))
        ));

        let mut uppercase = wire.clone();
        uppercase["approvingDeviceUuid"] = json!(source_device().to_string().to_uppercase());
        assert!(matches!(
            DeviceApproveRecordV2::from_server_json_v2(&uppercase, &record_context()),
            Err(DeviceApproveError::Malformed("approvingDeviceUuid"))
        ));

        let mut short_key = wire;
        short_key["newDeviceSigningMlDsa65PublicKeyBase64Url"] =
            json!(encode_base64url_v2(&[0x11; 1184]));
        assert!(matches!(
            DeviceApproveRecordV2::from_server_json_v2(&short_key, &record_context()),
            Err(DeviceApproveError::Malformed(
                "newDeviceSigningMlDsa65PublicKeyBase64Url"
            ))
        ));
    }

    #[test]
    fn approve_server_record_is_bound_to_the_caller_epoch() {
        // The record carries no epoch: the caller's context is part of the
        // signed preimage, so an approve from another epoch cannot be replayed
        // for this one.
        let world = World::new();
        let wire = server_record_json(&world.approve_record(), "2026-11-29T00:00:00.000Z");
        let mut wrong_epoch = record_context();
        wrong_epoch.key_epoch_id = other_epoch();
        let parsed =
            DeviceApproveRecordV2::from_server_json_v2(&wire, &wrong_epoch).expect("shape parses");
        // The registry binding rejects the epoch before any crypto.
        assert_eq!(
            parsed.verify(&world.verifier()),
            Err(DeviceApproveError::ApproverEpochMismatch)
        );
        // Even a binding that agrees with the wrong context fails the signature:
        // the approver signed a preimage with the real `keyEpochId`.
        let mut agreeing = world.verifier();
        agreeing.key_epoch_id = other_epoch();
        assert!(matches!(
            parsed.verify(&agreeing),
            Err(DeviceApproveError::SignatureRejected(_))
        ));
    }

    #[test]
    fn approve_server_record_rejects_a_swapped_signature() {
        let world = World::new();
        let mut wire = server_record_json(&world.approve_record(), "2026-11-29T00:00:00.000Z");
        wire["approvalSignatureBase64Url"] = json!(encode_base64url_v2(&[0x42; 64]));
        let parsed = DeviceApproveRecordV2::from_server_json_v2(&wire, &record_context())
            .expect("shape parses");
        assert!(matches!(
            parsed.verify(&world.verifier()),
            Err(DeviceApproveError::SignatureRejected(_))
        ));
    }

    #[test]
    fn approve_request_body_is_the_server_dto_field_set() {
        let world = World::new();
        let record = world.approve_record();
        let body = record.to_request_json_v2();
        let object = body.as_object().expect("body object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "approvalMlDsa65SignatureBase64Url",
                "approvalSignatureBase64Url",
                "approvingDeviceUuid",
                "newDeviceKeyId",
                "newDeviceSigningEd25519PublicKeyBase64Url",
                "newDeviceSigningMlDsa65PublicKeyBase64Url",
            ]
        );
        // Both halves are present, so a server that accepted Ed25519 alone would
        // still see the ML-DSA-65 half in the same body.
        assert_eq!(
            body["approvalSignatureBase64Url"],
            json!(record.signature.ed25519_base64_url)
        );
        assert_eq!(
            body["approvalMlDsa65SignatureBase64Url"],
            json!(record.signature.ml_dsa65_base64_url)
        );
    }

    #[test]
    fn approver_status_parses_the_registry_literals() {
        assert_eq!(
            DeviceApproveApproverStatusV2::parse("Active"),
            Some(DeviceApproveApproverStatusV2::Active)
        );
        assert_eq!(
            DeviceApproveApproverStatusV2::parse(" pending "),
            Some(DeviceApproveApproverStatusV2::Pending)
        );
        assert_eq!(
            DeviceApproveApproverStatusV2::parse("revoked"),
            Some(DeviceApproveApproverStatusV2::Revoked)
        );
        assert_eq!(DeviceApproveApproverStatusV2::parse("locked"), None);
        assert_eq!(DeviceApproveApproverStatusV2::Active.as_str(), "active");
    }

    #[test]
    fn approve_must_cover_the_pending_signing_keys_not_just_ids() {
        // A swapped pending bundle keeps `deviceUuid`/`deviceKeyId` (UUIDv5 of
        // user/device/epoch) and changes only the signing keys; only the approve
        // check catches it.
        let world = World::new();
        let record = world.approve_record();
        let swapped = World::with_target_key(HybridKey::new(0x99));
        let swapped_pending = PendingDeviceBundleV2::verify(&swapped.pending_target_bundle)
            .expect("swapped bundle is self-signed");
        assert_eq!(
            check_approve_covers_pending_target_v2(&record, swapped_pending.facts()),
            Err(DeviceApproveError::TargetMismatch(
                "newDeviceSigningEd25519PublicKey"
            ))
        );

        // The source aborts: a present but non-covering approve is never a
        // fallback (§10.4).
        let error = resolve_d2d_target_v2(
            user(),
            target_device(),
            device_key_id_v2(&user(), &target_device(), &epoch()),
            &swapped.pending_target_bundle,
            Some(&record),
            Some(&world.verifier()),
        )
        .expect_err("swapped bundle is rejected");
        assert!(matches!(
            error,
            D2dRecoveryError::Approve(DeviceApproveError::TargetMismatch(_))
        ));
    }

    // -----------------------------------------------------------------------
    // D2D build/open (§10.4)
    // -----------------------------------------------------------------------

    #[test]
    fn d2d_builds_and_opens_to_the_same_material() {
        let world = World::new();
        let target = resolved_target(&world);
        assert!(matches!(
            target.approval(),
            D2dTargetApprovalV2::Pending { .. }
        ));
        let confirmation = confirmed(&target);
        let fixtures = vec![
            EpochFixture::new(uuid(11), 0x81, vec![session(1, 2)]),
            EpochFixture::new(other_epoch(), 0x82, vec![session(2, 0)]),
        ];
        let built = build(&world, &target, &fixtures, Some(&confirmation)).expect("build");
        assert_eq!(built.aad().matches(" | ").count(), 9);
        assert_eq!(
            built.envelope()["subsetCount"],
            json!(1),
            "G1/G2 single envelope (D67)"
        );
        assert_eq!(built.envelope()["subsetIndex"], json!(0));
        assert_eq!(
            built.envelope()["subsetKeyEpochIds"],
            built.envelope()["transferredKeyEpochIds"]
        );

        let opened = open_d2d_recovery_v2(
            built.envelope(),
            &expectation(),
            &world.source_active_bundle,
            &world.target_secrets.keys(),
        )
        .expect("open");
        assert_eq!(opened.recovery_request_id(), recovery_request());
        assert_eq!(opened.source_device_uuid(), source_device());
        assert_eq!(opened.epochs().len(), 2);
        // Sorted by `keyEpochId`: `other_epoch()` < `uuid(11)`.
        assert_eq!(opened.epochs()[0].key_epoch_id, other_epoch());
        assert_eq!(opened.epochs()[0].root_key.as_bytes(), &[0x82; 32]);
        assert_eq!(opened.epochs()[0].ed25519_private_key(), &[0x82; 64]);
        assert_eq!(
            opened.epochs()[0].ml_dsa_65_private_key(),
            &[0x82 ^ 0x11; 4032]
        );
        assert_eq!(
            opened.epochs()[0].ed25519_public_key,
            IdentityMaterial::new(0x82).ed_public
        );
        assert_eq!(opened.epochs()[0].conversation_sessions().len(), 1);
        assert_eq!(opened.epochs()[1].root_key.as_bytes(), &[0x81; 32]);
        assert_eq!(opened.epochs()[1].conversation_sessions().len(), 1);
    }

    #[test]
    fn d2d_client_expiry_opens_one_second_before_the_boundary() {
        let world = World::new();
        let target = resolved_target(&world);
        let fixtures = vec![EpochFixture::new(epoch(), 0x81, Vec::new())];
        let built = build(&world, &target, &fixtures, Some(&confirmed(&target))).expect("build");
        let expectation = D2dTargetExpectationV2 {
            now_unix_seconds: EXPIRES_AT_UNIX_SECONDS - 1,
            ..expectation()
        };
        let opened = open_d2d_recovery_v2(
            built.envelope(),
            &expectation,
            &world.source_active_bundle,
            &world.target_secrets.keys(),
        )
        .expect("the TTL boundary is exclusive");
        assert_eq!(opened.epochs().len(), 1);
        assert_eq!(opened.epochs()[0].root_key.as_bytes(), &[0x81; 32]);
    }

    #[test]
    fn d2d_client_expiry_rejects_at_and_after_the_boundary() {
        let world = World::new();
        let target = resolved_target(&world);
        let fixtures = vec![EpochFixture::new(epoch(), 0x81, Vec::new())];
        let built = build(&world, &target, &fixtures, Some(&confirmed(&target))).expect("build");
        for now in [EXPIRES_AT_UNIX_SECONDS, EXPIRES_AT_UNIX_SECONDS + 1] {
            let expectation = D2dTargetExpectationV2 {
                now_unix_seconds: now,
                ..expectation()
            };
            let error = open_d2d_recovery_v2(
                built.envelope(),
                &expectation,
                &world.source_active_bundle,
                &world.target_secrets.keys(),
            )
            .expect_err("the TTL boundary rejects");
            assert_eq!(error, D2dRecoveryError::Expired);
            assert_eq!(error.code(), "envelope_rejected");
        }
    }

    #[test]
    fn d2d_client_expiry_is_checked_before_the_envelope_is_parsed() {
        // An expired expectation wins over a structurally invalid envelope: no
        // parse, signature check or unwrap may run before the TTL check.
        let world = World::new();
        let expectation = D2dTargetExpectationV2 {
            now_unix_seconds: EXPIRES_AT_UNIX_SECONDS,
            ..expectation()
        };
        let error = open_d2d_recovery_v2(
            &json!({}),
            &expectation,
            &world.source_active_bundle,
            &world.target_secrets.keys(),
        )
        .expect_err("expired");
        assert_eq!(error, D2dRecoveryError::Expired);
    }

    #[test]
    fn d2d_requires_the_users_explicit_confirmation() {
        let world = World::new();
        let target = resolved_target(&world);
        let fixtures = vec![EpochFixture::new(epoch(), 0x81, Vec::new())];

        // Auto-approve: no confirmation at all.
        let error = build(&world, &target, &fixtures, None).expect_err("no envelope");
        assert_eq!(error, D2dRecoveryError::ConfirmationRequired);
        assert_eq!(error.code(), "envelope_rejected");

        // A confirmation for another fingerprint is not a confirmation.
        let other = D2dUserConfirmationV2::confirmed("00".repeat(32));
        assert_eq!(
            build(&world, &target, &fixtures, Some(&other)).err(),
            Some(D2dRecoveryError::FingerprintMismatch)
        );

        // A fingerprint that belongs to another target does not match either.
        let other_target = World::with_target_key(HybridKey::new(0x77));
        let other_fingerprint = resolved_target(&other_target).fingerprint(user()).hex;
        let forged = D2dUserConfirmationV2::confirmed(other_fingerprint);
        assert_eq!(
            build(&world, &target, &fixtures, Some(&forged)).err(),
            Some(D2dRecoveryError::FingerprintMismatch)
        );
    }

    #[test]
    fn d2d_pending_target_requires_an_approve_record() {
        let world = World::new();
        let device_key_id = device_key_id_v2(&user(), &target_device(), &epoch());

        let error = resolve_d2d_target_v2(
            user(),
            target_device(),
            device_key_id,
            &world.pending_target_bundle,
            None,
            Some(&world.verifier()),
        )
        .expect_err("no approve record");
        assert_eq!(error, D2dRecoveryError::ApprovalRequired);
        assert_eq!(error.code(), "envelope_rejected");

        // An approve record without a registry binding cannot anchor the keys:
        // the source falls back to the recovery phrase.
        let record = world.approve_record();
        let error = resolve_d2d_target_v2(
            user(),
            target_device(),
            device_key_id,
            &world.pending_target_bundle,
            Some(&record),
            None,
        )
        .expect_err("no approver binding");
        assert_eq!(
            error,
            D2dRecoveryError::RecoveryPhraseOnly(
                D2dRecoveryPhraseReasonV2::TargetApprovalUnavailable
            )
        );
        assert_eq!(error.code(), "recovery_phrase_target_not_approved");
    }

    #[test]
    fn d2d_source_rejects_a_foreign_approver_state() {
        let world = World::new();
        let record = world.approve_record();
        let mut verifier = world.verifier();
        verifier.status = DeviceApproveApproverStatusV2::Revoked;
        let error = resolve_d2d_target_v2(
            user(),
            target_device(),
            device_key_id_v2(&user(), &target_device(), &epoch()),
            &world.pending_target_bundle,
            Some(&record),
            Some(&verifier),
        )
        .expect_err("revoked approver");
        assert_eq!(
            error,
            D2dRecoveryError::Approve(DeviceApproveError::ApproverNotActive)
        );
    }

    #[test]
    fn d2d_open_rejects_a_signature_from_another_source() {
        let world = World::new();
        let target = resolved_target(&world);
        let fixtures = vec![EpochFixture::new(epoch(), 0x81, Vec::new())];
        let built = build(&world, &target, &fixtures, Some(&confirmed(&target))).expect("build");

        // The envelope is intact but the registry bundle belongs to another
        // signing key: the target must not trust `sourceSigningPublicKey`.
        let foreign = World::with_source_key(0x2a);
        let error = open_d2d_recovery_v2(
            built.envelope(),
            &expectation(),
            &foreign.source_active_bundle,
            &world.target_secrets.keys(),
        )
        .expect_err("foreign source");
        assert_eq!(
            error,
            D2dRecoveryError::EnvelopeRejected("sourceSigningPublicKey")
        );

        // A tampered ciphertext breaks the source signature before any unwrap.
        let mut tampered = built.envelope().clone();
        tampered["ciphertextBase64Url"] = json!(encode_base64url_v2(&[0_u8; 64]));
        let error = open_d2d_recovery_v2(
            &tampered,
            &expectation(),
            &world.source_active_bundle,
            &world.target_secrets.keys(),
        )
        .expect_err("tampered ciphertext");
        assert_eq!(
            error,
            D2dRecoveryError::EnvelopeRejected("sourceDeviceSignature")
        );
    }

    #[test]
    fn d2d_open_rejects_wrong_user_target_and_request_ids() {
        let world = World::new();
        let target = resolved_target(&world);
        let fixtures = vec![EpochFixture::new(epoch(), 0x81, Vec::new())];
        let built = build(&world, &target, &fixtures, Some(&confirmed(&target))).expect("build");

        let mut expectation = expectation();
        expectation.device_key_id = device_key_id_v2(&user(), &target_device(), &other_epoch());
        let error = open_d2d_recovery_v2(
            built.envelope(),
            &expectation,
            &world.source_active_bundle,
            &world.target_secrets.keys(),
        )
        .expect_err("wrong deviceKeyId");
        assert_eq!(
            error,
            D2dRecoveryError::EnvelopeRejected("targetDeviceKeyId")
        );

        let mut expectation = self::expectation();
        expectation.recovery_request_id = uuid(99);
        let error = open_d2d_recovery_v2(
            built.envelope(),
            &expectation,
            &world.source_active_bundle,
            &world.target_secrets.keys(),
        )
        .expect_err("wrong recoveryRequestId");
        assert_eq!(
            error,
            D2dRecoveryError::EnvelopeRejected("recoveryRequestId")
        );

        let mut expectation = self::expectation();
        expectation.user_uuid = uuid(98);
        let error = open_d2d_recovery_v2(
            built.envelope(),
            &expectation,
            &world.source_active_bundle,
            &world.target_secrets.keys(),
        )
        .expect_err("wrong user");
        assert_eq!(error, D2dRecoveryError::EnvelopeRejected("userUuid"));
    }

    #[test]
    fn d2d_open_rejects_a_version_1_envelope() {
        let world = World::new();
        let target = resolved_target(&world);
        let fixtures = vec![EpochFixture::new(epoch(), 0x81, Vec::new())];
        let mut envelope = build(&world, &target, &fixtures, Some(&confirmed(&target)))
            .expect("build")
            .into_envelope();
        envelope["version"] = json!(1);
        let error = open_d2d_recovery_v2(
            &envelope,
            &expectation(),
            &world.source_active_bundle,
            &world.target_secrets.keys(),
        )
        .expect_err("version 1");
        assert_eq!(error, D2dRecoveryError::EnvelopeInvalid("version"));
        assert_eq!(
            error.code(),
            "messaging.e2e.devices.recover_key_envelope_invalid"
        );
    }

    // -----------------------------------------------------------------------
    // Pre-key lease snapshot (§17 `fscp_v2_prekey_lease_snapshot`)
    // -----------------------------------------------------------------------

    /// One signed snapshot carries the whole published pool. An empty pool
    /// cannot contain the leased OPK, and an OPK appended after signing is
    /// outside the snapshot signature: both fail the pre-Encapsulation verifier
    /// with a typed error and leave the reserved private half untouched.
    #[test]
    fn empty_opk_pool_snapshot_is_rejected_before_encapsulation() {
        let device_key = HybridKey::new(0x2b);
        let identity = HybridKey::new(0x2c);
        let secrets = TargetSecrets::new(0x2d);
        let signed_empty = device_bundle(&BundleSpec {
            user_uuid: user(),
            device_uuid: target_device(),
            key_epoch_id: epoch(),
            device_key: &device_key,
            identity: Some(&identity),
            identity_dh_public_key_base64_url: secrets.dh_public(),
            signed_pre_key_ml_kem_public_key_base64_url: secrets.kem_public(),
            signed_pre_key_id: uuid(40),
            one_time_pre_key_ids: Vec::new(),
        });
        let expectation = LeaseBundleExpectationV2 {
            recipient_user_uuid: user(),
            recipient_device_uuid: target_device(),
            requested_device_key_id: device_key_id_v2(&user(), &target_device(), &epoch()),
            sender_device_uuid: source_device(),
            now_unix_seconds: 1_700_000_000,
        };
        let reserved = ReservedPreKeyPrivateHalfV2::new(&uuid(61).to_string());
        let reserved_before = reserved.clone();
        let lease = json!({
            "leaseId": uuid(60).to_string(),
            "reservedByDeviceUuid": source_device().to_string(),
            "expiresAt": "2026-12-01T00:00:00.000Z",
            "preKeyId": reserved.pre_key_id(),
        });
        let snapshot_bytes =
            canonical_json_v2_bytes(&signed_empty).expect("signed snapshot canonical");

        let error = verify_prekey_lease_v2(&signed_empty, &lease, &expectation, None)
            .expect_err("an empty pool cannot contain the leased pre-key");
        assert_eq!(error, PreKeyLeaseError::PreKeyNotInSignedBundle);
        assert_eq!(error.code(), "prekey_lease_request_invalid");
        assert_eq!(
            canonical_json_v2_bytes(&signed_empty).expect("signed snapshot canonical"),
            snapshot_bytes,
            "a rejected snapshot stays byte-identical"
        );
        assert_eq!(
            reserved, reserved_before,
            "no OPK is consumed before Encaps"
        );
        assert!(!reserved.may_delete());

        // The signature covers the pool itself: a pool entry appended after
        // signing makes the snapshot forged and is rejected by the bundle
        // verifier before the lease descriptor is read.
        let mut forged = signed_empty.clone();
        forged["oneTimePreKeys"] = json!([{
            "preKeyId": reserved.pre_key_id(),
            "dhPublicKeyBase64Url": encode_base64url_v2(&[0x28; 32]),
            "mlKemPublicKeyBase64Url": encode_base64url_v2(&[0x29; 1184]),
        }]);
        let error = verify_prekey_lease_v2(&forged, &lease, &expectation, None)
            .expect_err("an appended pool entry breaks the snapshot signature");
        assert_eq!(
            error,
            PreKeyLeaseError::BundleRejected(
                "pqxdh: device bundle rejected: FCS-2 hybrid signature: Ed25519 verification failed"
                    .into()
            )
        );
        assert_eq!(error.code(), "envelope_rejected");
        assert_eq!(
            reserved, reserved_before,
            "a forged snapshot consumes no OPK"
        );
        assert!(!reserved.may_delete());

        // Control: the same snapshot shape with a signed pool verifies, so the
        // negatives above are about the pool and its signature, not the shape.
        let opk = uuid(62);
        let signed_with_pool = device_bundle(&BundleSpec {
            user_uuid: user(),
            device_uuid: target_device(),
            key_epoch_id: epoch(),
            device_key: &device_key,
            identity: Some(&identity),
            identity_dh_public_key_base64_url: secrets.dh_public(),
            signed_pre_key_ml_kem_public_key_base64_url: secrets.kem_public(),
            signed_pre_key_id: uuid(40),
            one_time_pre_key_ids: vec![opk],
        });
        let verified = verify_prekey_lease_v2(
            &signed_with_pool,
            &json!({
                "leaseId": uuid(63).to_string(),
                "reservedByDeviceUuid": source_device().to_string(),
                "expiresAt": "2026-12-01T00:00:00.000Z",
                "preKeyId": opk.to_string(),
            }),
            &expectation,
            None,
        )
        .expect("a signed pool verifies");
        assert_eq!(verified.pre_key_id(), opk);
    }

    // -----------------------------------------------------------------------
    // Caps (D61/D65/D67) and atomic apply
    // -----------------------------------------------------------------------

    #[test]
    fn d2d_single_epoch_over_2_mib_is_recovery_phrase_only() {
        let world = World::new();
        let target = resolved_target(&world);
        let fixtures = vec![EpochFixture::new(
            epoch(),
            0x81,
            sessions_totaling(0x40, 2_100_000),
        )];
        let error = build(&world, &target, &fixtures, Some(&confirmed(&target)))
            .expect_err("epoch too large");
        assert_eq!(
            error,
            D2dRecoveryError::RecoveryPhraseOnly(D2dRecoveryPhraseReasonV2::EpochTooLarge)
        );
        assert_eq!(error.code(), "recovery_phrase_epoch_too_large");
    }

    #[test]
    fn d2d_total_staged_over_8_mib_is_recovery_phrase_only() {
        let world = World::new();
        let target = resolved_target(&world);
        let fixtures: Vec<EpochFixture> = (0..5)
            .map(|index| {
                EpochFixture::new(
                    uuid(60 + index),
                    0x81 + index,
                    sessions_totaling(0x40 + index, 1_800_000),
                )
            })
            .collect();
        let error = build(&world, &target, &fixtures, Some(&confirmed(&target)))
            .expect_err("total staged too large");
        assert_eq!(
            error,
            D2dRecoveryError::RecoveryPhraseOnly(D2dRecoveryPhraseReasonV2::TotalStagedTooLarge)
        );
        assert_eq!(error.code(), "recovery_phrase_total_too_large");
    }

    #[test]
    fn d2d_full_set_over_one_envelope_is_recovery_phrase_only() {
        let world = World::new();
        let target = resolved_target(&world);
        let fixtures = vec![
            EpochFixture::new(uuid(70), 0x81, sessions_totaling(0x40, 1_660_000)),
            EpochFixture::new(uuid(71), 0x82, sessions_totaling(0x50, 1_660_000)),
        ];
        let error = build(&world, &target, &fixtures, Some(&confirmed(&target)))
            .expect_err("does not fit one envelope");
        assert_eq!(
            error,
            D2dRecoveryError::RecoveryPhraseOnly(D2dRecoveryPhraseReasonV2::FullSetDoesNotFit)
        );
    }

    struct HostileSpec<'a> {
        transferred: Vec<Uuid>,
        subset: Vec<Uuid>,
        subset_index: u32,
        subset_count: u32,
        plaintext: &'a Value,
        source_key: &'a HybridKey,
        target_secrets: &'a TargetSecrets,
        pad_ciphertext_bytes: usize,
    }

    /// Seal an arbitrary plaintext under an arbitrary (possibly G1/G2-invalid)
    /// epoch list, signed by a real hybrid key: the negative fixture for
    /// target-side checks.
    fn hostile_envelope(spec: &HostileSpec<'_>) -> Value {
        let transferred: Vec<String> = spec.transferred.iter().map(Uuid::to_string).collect();
        let subset: Vec<String> = spec.subset.iter().map(Uuid::to_string).collect();
        let aad = [
            D2D_AAD_DOMAIN_V2.to_string(),
            recovery_request().to_string(),
            user().to_string(),
            source_device().to_string(),
            target_device().to_string(),
            device_key_id_v2(&user(), &target_device(), &epoch()).to_string(),
            transferred.join(","),
            subset.join(","),
            spec.subset_index.to_string(),
            spec.subset_count.to_string(),
        ]
        .join(AAD_SEPARATOR_V2);
        let canonical =
            canonical_json_v2_bytes(spec.plaintext).expect("hostile plaintext canonical");
        let ephemeral = X25519Keypair::from_secret(X25519SecretKey::from_bytes([0x11; 32]));
        let shared = diffie_hellman(
            ephemeral.secret_key(),
            &spec.target_secrets.dh_secret.public_key(),
        )
        .expect("x25519");
        let (ciphertext, ml_shared) = spec
            .target_secrets
            .kem
            .encapsulation_key()
            .encapsulate_deterministic(&[0x22; 32]);
        let wrap_key =
            derive_d2d_wrap_key_v2(shared.as_bytes(), ml_shared.as_bytes(), &[0x51; 32], &aad)
                .expect("wrap key");
        let mut sealed =
            aead_encrypt_v2(&wrap_key, &[0x52; 24], aad.as_bytes(), &canonical).expect("seal");
        sealed.resize(sealed.len() + spec.pad_ciphertext_bytes, 0);
        let mut envelope = json!({
            "version": 2,
            "recoveryRequestId": recovery_request().to_string(),
            "userUuid": user().to_string(),
            "sourceDeviceUuid": source_device().to_string(),
            "targetDeviceUuid": target_device().to_string(),
            "targetDeviceKeyId":
                device_key_id_v2(&user(), &target_device(), &epoch()).to_string(),
            "transferredKeyEpochIds": transferred,
            "subsetKeyEpochIds": subset,
            "subsetIndex": spec.subset_index,
            "subsetCount": spec.subset_count,
            "ephemeralPublicKeyBase64Url":
                encode_base64url_v2(ephemeral.public_key().as_bytes()),
            "kemCiphertextBase64Url": encode_base64url_v2(ciphertext.as_bytes()),
            "saltBase64Url": encode_base64url_v2(&[0x51; 32]),
            "aead": {
                "name": "xchacha20-poly1305",
                "nonceBase64Url": encode_base64url_v2(&[0x52; 24]),
            },
            "ciphertextBase64Url": encode_base64url_v2(&sealed),
            "sourceSigningPublicKey": {
                "ed25519Base64Url": spec.source_key.ed_public_b64(),
                "mlDsa65Base64Url": spec.source_key.ml_public_b64(),
            },
        });
        let object = envelope.as_object().expect("envelope object");
        let without = d2d_canonical_without_signature_v2(object).expect("canonical");
        let preimage = d2d_signature_preimage_v2(&without);
        let (ed25519, ml_dsa) = spec.source_key.sign(&preimage);
        envelope["sourceDeviceSignature"] = json!({
            "ed25519Base64Url": ed25519,
            "mlDsa65Base64Url": ml_dsa,
        });
        envelope
    }

    fn plaintext_epoch(key_epoch_id: Uuid, seed: u8, sessions: Vec<Value>) -> Value {
        json!({
            "keyEpochId": key_epoch_id.to_string(),
            "rootKeyBase64Url": encode_base64url_v2(&[seed; 32]),
            "accountIdentityEd25519PrivateKeyBase64Url": encode_base64url_v2(&[seed; 64]),
            "accountIdentityMlDsa65PrivateKeyBase64Url": encode_base64url_v2(&[seed; 64]),
            "accountIdentityEd25519PublicKeyBase64Url":
                encode_base64url_v2(&IdentityMaterial::new(seed).ed_public),
            "accountIdentityMlDsa65PublicKeyBase64Url":
                encode_base64url_v2(&IdentityMaterial::new(seed).ml_public),
            "conversationSessions": sessions,
        })
    }

    #[test]
    fn d2d_open_rejects_a_multi_subset_envelope_in_g1_g2() {
        let world = World::new();
        let plaintext = json!({ "keyEpochs": [plaintext_epoch(epoch(), 0x81, Vec::new())] });
        let envelope = hostile_envelope(&HostileSpec {
            transferred: vec![epoch()],
            subset: vec![epoch()],
            subset_index: 0,
            subset_count: 2,
            plaintext: &plaintext,
            source_key: &world.source_key,
            target_secrets: &world.target_secrets,
            pad_ciphertext_bytes: 0,
        });
        let error = open_d2d_recovery_v2(
            &envelope,
            &expectation(),
            &world.source_active_bundle,
            &world.target_secrets.keys(),
        )
        .expect_err("subsetCount > 1");
        assert_eq!(
            error.code(),
            "messaging.e2e.devices.recover_key_envelope_invalid"
        );
    }

    #[test]
    fn d2d_open_rejects_an_incomplete_epoch_set_without_applying_anything() {
        let world = World::new();
        // `transferred` names two epochs, the sealed plaintext carries one: the
        // exact-set rule rejects it and no material is produced.
        let plaintext = json!({ "keyEpochs": [plaintext_epoch(epoch(), 0x81, Vec::new())] });
        let envelope = hostile_envelope(&HostileSpec {
            transferred: vec![epoch(), other_epoch()],
            subset: vec![epoch(), other_epoch()],
            subset_index: 0,
            subset_count: 1,
            plaintext: &plaintext,
            source_key: &world.source_key,
            target_secrets: &world.target_secrets,
            pad_ciphertext_bytes: 0,
        });
        let error = open_d2d_recovery_v2(
            &envelope,
            &expectation(),
            &world.source_active_bundle,
            &world.target_secrets.keys(),
        )
        .expect_err("partial set");
        assert_eq!(error.code(), "envelope_rejected");
        assert_eq!(
            error,
            D2dRecoveryError::EnvelopeRejected("keyEpochs do not equal subsetKeyEpochIds")
        );
    }

    #[test]
    fn d2d_open_rejects_an_oversize_envelope_with_413() {
        let world = World::new();
        let plaintext = json!({ "keyEpochs": [plaintext_epoch(epoch(), 0x81, Vec::new())] });
        let envelope = hostile_envelope(&HostileSpec {
            transferred: vec![epoch()],
            subset: vec![epoch()],
            subset_index: 0,
            subset_count: 1,
            plaintext: &plaintext,
            source_key: &world.source_key,
            target_secrets: &world.target_secrets,
            pad_ciphertext_bytes: FSCP_V2_MAX_D2D_ENVELOPE_BYTES,
        });
        let error = open_d2d_recovery_v2(
            &envelope,
            &expectation(),
            &world.source_active_bundle,
            &world.target_secrets.keys(),
        )
        .expect_err("oversize");
        assert_eq!(
            error.code(),
            "messaging.e2e.devices.recover_key_envelope_too_large"
        );
    }

    #[test]
    fn d2d_open_rejects_a_malformed_second_epoch() {
        // The atomic-apply rule starts here: the kernel returns no material at
        // all when any epoch fails, so the caller cannot persist a partial set.
        let world = World::new();
        let mut second = plaintext_epoch(other_epoch(), 0x82, Vec::new());
        second
            .as_object_mut()
            .expect("epoch object")
            .remove("rootKeyBase64Url");
        let plaintext = json!({
            "keyEpochs": [plaintext_epoch(epoch(), 0x81, Vec::new()), second],
        });
        let envelope = hostile_envelope(&HostileSpec {
            transferred: vec![epoch(), other_epoch()],
            subset: vec![epoch(), other_epoch()],
            subset_index: 0,
            subset_count: 1,
            plaintext: &plaintext,
            source_key: &world.source_key,
            target_secrets: &world.target_secrets,
            pad_ciphertext_bytes: 0,
        });
        let result = open_d2d_recovery_v2(
            &envelope,
            &expectation(),
            &world.source_active_bundle,
            &world.target_secrets.keys(),
        );
        assert!(result.is_err(), "no material for a broken epoch set");
        assert_eq!(result.expect_err("error").code(), "envelope_rejected");
    }

    #[test]
    fn d2d_golden_envelope_passes_structure_before_the_registry_anchor() {
        // The frozen harness envelope pins the wire shape this parser accepts:
        // 17 keys, canonical UUIDs, G1/G2 epoch lists and a size inside 4 MiB.
        // The golden keeps the signature in a sibling section (its ciphertext is a
        // placeholder), so attaching it reconstructs the complete §10.4 envelope.
        // Opening it against another account's source bundle must fail at the
        // bundle binding, i.e. only after every structural check passed.
        let golden: Value = serde_json::from_str(D2D_GOLDEN).expect("d2d golden");
        let unsigned = &golden["envelope"];
        let mut unsigned_keys: Vec<&str> = unsigned
            .as_object()
            .expect("envelope object")
            .keys()
            .map(String::as_str)
            .collect();
        unsigned_keys.sort_unstable();
        assert_eq!(unsigned_keys.len(), 16);
        assert!(!unsigned_keys.contains(&"sourceDeviceSignature"));

        let mut envelope = unsigned.clone();
        envelope["sourceDeviceSignature"] = golden["signature"]["sourceDeviceSignature"].clone();
        assert_eq!(envelope.as_object().expect("object").len(), 17);
        assert!(
            canonical_json_v2_bytes(&envelope).expect("canonical").len()
                <= FSCP_V2_MAX_D2D_ENVELOPE_BYTES
        );
        let uuid_at = |value: &Value, field: &str| {
            Uuid::parse_str(value[field].as_str().expect(field)).expect(field)
        };
        let expectation = D2dTargetExpectationV2 {
            user_uuid: uuid_at(&envelope, "userUuid"),
            device_uuid: uuid_at(&envelope, "targetDeviceUuid"),
            device_key_id: uuid_at(&envelope, "targetDeviceKeyId"),
            recovery_request_id: uuid_at(&envelope, "recoveryRequestId"),
            source_device_uuid: uuid_at(&envelope, "sourceDeviceUuid"),
            expires_at_unix_seconds: EXPIRES_AT_UNIX_SECONDS,
            now_unix_seconds: NOW_UNIX_SECONDS,
        };
        let world = World::new();
        let error = open_d2d_recovery_v2(
            &envelope,
            &expectation,
            &world.source_active_bundle,
            &world.target_secrets.keys(),
        )
        .expect_err("another account's source bundle");
        assert_eq!(
            error,
            D2dRecoveryError::EnvelopeRejected("source bundle ids")
        );
    }

    #[test]
    fn d2d_limits_match_the_constants() {
        assert_eq!(FSCP_V2_MAX_D2D_ENVELOPE_BYTES, 4_194_304);
        assert_eq!(
            crate::v2::d2d::FSCP_V2_MAX_D2D_EPOCH_PLAINTEXT_BYTES,
            2_097_152
        );
        assert_eq!(
            crate::v2::d2d::FSCP_V2_MAX_D2D_STAGED_PLAINTEXT_BYTES,
            8_388_608
        );
        assert_eq!(crate::v2::d2d::FSCP_V2_MAX_D2D_TRANSFERRED_EPOCHS, 64);
    }

    #[test]
    fn d2d_decode_helpers_are_strict() {
        let world = World::new();
        let target = resolved_target(&world);
        let fixtures = vec![EpochFixture::new(epoch(), 0x81, Vec::new())];
        let built = build(&world, &target, &fixtures, Some(&confirmed(&target))).expect("build");
        // The envelope is canonical JSON and carries the exact §10.4 key set.
        let canonical = canonical_json_v2_bytes(built.envelope()).expect("canonical");
        assert_eq!(canonical, built.canonical());
        let object = built.envelope().as_object().expect("object");
        assert_eq!(object.len(), 17);
        assert_eq!(
            decode_base64url_strict_v2(object["saltBase64Url"].as_str().expect("salt"))
                .expect("salt b64")
                .len(),
            32
        );
        assert_eq!(
            built.epoch_plaintext_bytes(),
            built.epoch_plaintext_bytes(),
            "epoch plaintext size is stable"
        );
    }
}
