//! Normal v2 epoch rotation tests (`FCS2-3a-3`), pinned to the spec-derived
//! harness golden `tools/fscp_harness/goldens/normal_epoch_rotation_v2.json`.
//!
//! The body is wrapped in a `#[cfg(test)]` item so `tools/check_fscp_purity.mjs`
//! masks the golden reads: shipped code stays I/O-free.

#[cfg(test)]
mod rotation {
    use fscp_core::v2::canonical_json_v2_bytes;
    use fscp_core::v2::ids::device_key_id_v2;
    use fscp_crypto::ed25519::Ed25519Keypair;
    use fscp_crypto::v2::{MlKem768DecapsulationKey, X25519SecretKey};
    use ml_dsa::Keypair as _;
    use serde_json::Value;
    use uuid::Uuid;

    use crate::v2::backup::{
        BackupAccountIdentityKeysV2, BackupRecordV2, epoch_set_hash_for_plaintext_v2,
    };
    use crate::v2::epoch_rotation::{
        EpochRotationSignerV2, RotationBackupInputV2, RotationDevicePublicKeysV2,
        RotationOneTimePreKeyV2, RotationPlanV2, RotationSignatureHalvesV2,
        build_rotation_backup_plaintext_v2, build_rotation_device_bundle_v2,
        build_rotation_request_v2, classify_epoch_rotation_code_v2, rotation_reset_plan_v2,
        validate_rotation_plan_v2,
    };
    use crate::v2::error::{EpochRotationErrorV2, EpochRotationRejectV2};

    const GOLDEN: &str =
        include_str!("../../../../../../tools/fscp_harness/goldens/normal_epoch_rotation_v2.json");

    fn golden() -> Value {
        serde_json::from_str(GOLDEN).expect("rotation golden")
    }

    fn uuid(value: &Value, pointer: &str) -> Uuid {
        value
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("golden {pointer}"))
            .parse()
            .expect("uuid")
    }

    fn hex32(value: &str) -> [u8; 32] {
        hex::decode(value)
            .expect("hex")
            .try_into()
            .expect("32 bytes")
    }

    fn hex64(value: &str) -> [u8; 64] {
        hex::decode(value)
            .expect("hex")
            .try_into()
            .expect("64 bytes")
    }

    fn ml_key(seed: &[u8; 32]) -> ml_dsa::SigningKey<ml_dsa::MlDsa65> {
        ml_dsa::SigningKey::from_seed(&ml_dsa::Seed::from(*seed))
    }

    fn ml_public(seed: &[u8; 32]) -> Vec<u8> {
        ml_key(seed).verifying_key().encode().as_slice().to_vec()
    }

    fn ml_sign(seed: &[u8; 32], message: &[u8]) -> String {
        let signature = ml_dsa::Signer::try_sign(&ml_key(seed), message).expect("ml-dsa sign");
        fscp_core::v2::encode_base64url_v2(signature.encode().as_slice())
    }

    fn ed_public(seed: &[u8; 32]) -> [u8; 32] {
        *Ed25519Keypair::from_seed(seed).public_key().as_bytes()
    }

    /// The two hybrid signatures of the golden bundle, rebuilt from the golden
    /// seeds through the production `ml-dsa`/`ed25519` implementations.
    struct GoldenSigner {
        device_ed: [u8; 32],
        device_ml: [u8; 32],
        identity_ed: [u8; 32],
        identity_ml: [u8; 32],
    }

    impl GoldenSigner {
        fn from_golden(golden: &Value) -> Self {
            let seeds = &golden["bundleSeeds"];
            Self {
                device_ed: hex32(seeds["deviceSigningEd25519SeedHex"].as_str().expect("seed")),
                device_ml: hex32(seeds["deviceSigningMlDsaSeedHex"].as_str().expect("seed")),
                identity_ed: hex32(
                    seeds["accountIdentityEd25519SeedHex"]
                        .as_str()
                        .expect("seed"),
                ),
                identity_ml: hex32(seeds["accountIdentityMlDsaSeedHex"].as_str().expect("seed")),
            }
        }

        fn halves(ed: &[u8; 32], ml: &[u8; 32], message: &[u8]) -> RotationSignatureHalvesV2 {
            let signature = Ed25519Keypair::from_seed(ed).sign_detached(message);
            RotationSignatureHalvesV2 {
                ed25519_base64_url: fscp_core::v2::encode_base64url_v2(signature.as_bytes()),
                ml_dsa65_base64_url: ml_sign(ml, message),
            }
        }
    }

    impl EpochRotationSignerV2 for GoldenSigner {
        fn sign_device_bundle(&self, preimage: &[u8]) -> Result<RotationSignatureHalvesV2, String> {
            Ok(Self::halves(&self.device_ed, &self.device_ml, preimage))
        }

        fn sign_account_binding(
            &self,
            preimage: &[u8],
        ) -> Result<RotationSignatureHalvesV2, String> {
            Ok(Self::halves(&self.identity_ed, &self.identity_ml, preimage))
        }
    }

    /// The golden plan inputs, rebuilt with the production bundle builder.
    struct Fixture<'a> {
        golden: &'a Value,
        device_key_bundle: Value,
        identity_ed25519_public_key: [u8; 32],
        identity_ml_dsa_65_public_key: Vec<u8>,
        root_key: fscp_crypto::v2::RootKey,
    }

    impl<'a> Fixture<'a> {
        fn new(golden: &'a Value) -> Self {
            let seeds = &golden["bundleSeeds"];
            let identity_ed_seed = hex32(
                seeds["accountIdentityEd25519SeedHex"]
                    .as_str()
                    .expect("seed"),
            );
            let identity_ml_seed =
                hex32(seeds["accountIdentityMlDsaSeedHex"].as_str().expect("seed"));
            let identity_ed25519_public_key = ed_public(&identity_ed_seed);
            let identity_ml_dsa_65_public_key = ml_public(&identity_ml_seed);

            let device_ed_seed =
                hex32(seeds["deviceSigningEd25519SeedHex"].as_str().expect("seed"));
            let device_ml_seed = hex32(seeds["deviceSigningMlDsaSeedHex"].as_str().expect("seed"));
            let device_ed25519_public_key = ed_public(&device_ed_seed);
            let device_ml_dsa_65_public_key = ml_public(&device_ml_seed);
            let identity_dh_seed = hex32(seeds["identityDhSeedHex"].as_str().expect("seed"));
            let identity_dh_public_key = *X25519SecretKey::from_bytes(identity_dh_seed)
                .public_key()
                .as_bytes();
            let signed_pre_key_dh_seed =
                hex32(seeds["signedPreKeyDhSeedHex"].as_str().expect("seed"));
            let signed_pre_key_dh_public_key = *X25519SecretKey::from_bytes(signed_pre_key_dh_seed)
                .public_key()
                .as_bytes();
            let signed_pre_key_ml_kem_seed =
                hex64(seeds["signedPreKeyMlKemSeedHex"].as_str().expect("seed"));
            let signed_pre_key_ml_kem_public_key =
                MlKem768DecapsulationKey::from_seed(&signed_pre_key_ml_kem_seed)
                    .encapsulation_key()
                    .to_bytes()
                    .to_vec();

            let mut opk_ids = Vec::new();
            let mut opk_dh = Vec::new();
            let mut opk_ml = Vec::new();
            for item in seeds["oneTimePreKeys"].as_array().expect("opks") {
                opk_ids.push(
                    item["preKeyId"]
                        .as_str()
                        .expect("preKeyId")
                        .parse::<Uuid>()
                        .expect("uuid"),
                );
                opk_dh.push(
                    *X25519SecretKey::from_bytes(hex32(
                        item["dhSeedHex"].as_str().expect("dh seed"),
                    ))
                    .public_key()
                    .as_bytes(),
                );
                opk_ml.push(
                    MlKem768DecapsulationKey::from_seed(&hex64(
                        item["mlKemSeedHex"].as_str().expect("ml seed"),
                    ))
                    .encapsulation_key()
                    .to_bytes()
                    .to_vec(),
                );
            }
            let one_time_pre_keys: Vec<RotationOneTimePreKeyV2<'_>> = opk_ids
                .iter()
                .zip(opk_dh.iter())
                .zip(opk_ml.iter())
                .map(|((pre_key_id, dh), ml)| RotationOneTimePreKeyV2 {
                    pre_key_id: *pre_key_id,
                    dh_public_key: dh,
                    ml_kem_public_key: ml,
                })
                .collect();

            let device = RotationDevicePublicKeysV2 {
                device_uuid: uuid(golden, "/inputs/newDeviceUuid"),
                identity_dh_public_key: &identity_dh_public_key,
                signing_ed25519_public_key: &device_ed25519_public_key,
                signing_ml_dsa_65_public_key: &device_ml_dsa_65_public_key,
                signed_pre_key_id: uuid(golden, "/inputs/newSignedPreKeyId"),
                signed_pre_key_dh_public_key: &signed_pre_key_dh_public_key,
                signed_pre_key_ml_kem_public_key: &signed_pre_key_ml_kem_public_key,
                one_time_pre_keys: &one_time_pre_keys,
                preview_key: None,
            };
            let device_key_bundle = build_rotation_device_bundle_v2(
                uuid(golden, "/inputs/userUuid"),
                uuid(golden, "/inputs/newKeyEpochId"),
                &identity_ed25519_public_key,
                &identity_ml_dsa_65_public_key,
                &device,
                &GoldenSigner::from_golden(golden),
            )
            .expect("rebuilt rotation bundle");
            let root_key_raw = fscp_core::v2::decode_base64url_strict_v2(
                golden_plaintext(golden)["keyEpochs"][0]["rootKeyBase64Url"]
                    .as_str()
                    .expect("rootKeyBase64Url"),
            )
            .expect("root key b64");
            let root_key = fscp_crypto::v2::RootKey::from_bytes(
                root_key_raw
                    .as_slice()
                    .try_into()
                    .expect("32-byte root key"),
            );
            Self {
                golden,
                device_key_bundle,
                identity_ed25519_public_key,
                identity_ml_dsa_65_public_key,
                root_key,
            }
        }

        fn plan(&self) -> RotationPlanV2<'_> {
            RotationPlanV2 {
                user_uuid: uuid(self.golden, "/inputs/userUuid"),
                previous_primary_key_epoch_id: uuid(
                    self.golden,
                    "/inputs/previousPrimaryKeyEpochId",
                ),
                idempotency_key: uuid(self.golden, "/inputs/idempotencyKey"),
                ux_confirmation_id: uuid(self.golden, "/inputs/uxConfirmationId"),
                account_recovery_session_id: uuid(self.golden, "/inputs/accountRecoverySessionId"),
                new_key_epoch_id: uuid(self.golden, "/inputs/newKeyEpochId"),
                new_device_key_id: uuid(self.golden, "/inputs/newDeviceKeyId"),
                root_key: &self.root_key,
                identity_ed25519_public_key: &self.identity_ed25519_public_key,
                identity_ml_dsa_65_public_key: &self.identity_ml_dsa_65_public_key,
                new_device_key_bundle: &self.device_key_bundle,
                key_backup: &self.golden["keyBackup"]["record"],
                key_backup_plaintext: &self.golden["keyBackup"]["plaintext"],
            }
        }
    }

    fn golden_record(golden: &Value) -> &Value {
        &golden["keyBackup"]["record"]
    }

    fn golden_plaintext(golden: &Value) -> &Value {
        &golden["keyBackup"]["plaintext"]
    }

    // -----------------------------------------------------------------------
    // Golden: bundle, request, commitment
    // -----------------------------------------------------------------------

    #[test]
    fn golden_bundle_is_reproduced_byte_for_byte_from_the_vector_seeds() {
        let golden = golden();
        let fixture = Fixture::new(&golden);
        assert_eq!(
            canonical_json_v2_bytes(&fixture.device_key_bundle).expect("rebuilt canonical"),
            canonical_json_v2_bytes(&golden["newDeviceKeyBundle"]).expect("golden canonical"),
            "the §3.2 bundle builder reproduces the independent harness bytes"
        );
        assert_ne!(
            golden["bundlePreimages"]["deviceSignaturePreimageBase64Url"],
            golden["bundlePreimages"]["accountBindingPreimageBase64Url"],
            "device and account-identity preimages carry different domains"
        );
    }

    #[test]
    fn golden_request_is_reproduced_exactly() {
        let golden = golden();
        let fixture = Fixture::new(&golden);
        let request = build_rotation_request_v2(&fixture.plan()).expect("rotation request");
        assert_eq!(
            canonical_json_v2_bytes(&request).expect("request canonical"),
            fscp_core::v2::decode_base64url_strict_v2(
                golden["request"]["canonicalBase64Url"]
                    .as_str()
                    .expect("canonical")
            )
            .expect("canonical b64"),
            "the §3.7 body matches the independent harness bytes"
        );
        let fields: Vec<&str> = request
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect();
        assert!(!fields.contains(&"stepUpToken"));
        assert!(
            !fields
                .iter()
                .any(|field| field.starts_with("newDeviceSigning")
                    || field.starts_with("newDeviceAgreement"))
        );
    }

    #[test]
    fn golden_bundle_is_the_new_epoch_genesis_device() {
        let golden = golden();
        let fixture = Fixture::new(&golden);
        let verified = validate_rotation_plan_v2(&fixture.plan()).expect("verified plan");
        assert_eq!(
            verified.new_device_key_id,
            golden["newDeviceKeyBundle"]["deviceKeyId"]
                .as_str()
                .expect("deviceKeyId")
                .parse::<Uuid>()
                .expect("uuid")
        );
        assert_eq!(
            verified.new_device_key_id,
            device_key_id_v2(
                &uuid(&golden, "/inputs/userUuid"),
                &verified.new_device_uuid,
                &uuid(&golden, "/inputs/newKeyEpochId"),
            )
        );
    }

    #[test]
    fn golden_epoch_set_hash_is_the_plaintext_commitment() {
        let golden = golden();
        assert_eq!(
            golden_record(&golden)["epochSetHashBase64Url"]
                .as_str()
                .expect("hash"),
            epoch_set_hash_for_plaintext_v2(golden_plaintext(&golden)).expect("commitment")
        );
        let record = BackupRecordV2::from_json_v2(golden_record(&golden)).expect("record");
        assert_eq!(record.backup_revision, 1);
        assert_eq!(record.epoch_set_revision, 1);
        assert_eq!(
            record.primary_key_epoch_id,
            uuid(&golden, "/inputs/newKeyEpochId")
        );
    }

    // -----------------------------------------------------------------------
    // Plan negatives
    // -----------------------------------------------------------------------

    #[test]
    fn a_locked_rotation_requires_the_recovery_session() {
        let golden = golden();
        let fixture = Fixture::new(&golden);
        let mut plan = fixture.plan();
        plan.account_recovery_session_id = Uuid::nil();
        assert_eq!(
            validate_rotation_plan_v2(&plan),
            Err(EpochRotationErrorV2::RecoverySessionRequired)
        );
    }

    #[test]
    fn the_planned_root_key_must_be_the_one_sealed_in_the_plaintext() {
        let golden = golden();
        let fixture = Fixture::new(&golden);
        let other_root = fscp_crypto::v2::RootKey::from_bytes([0x43; 32]);
        let plan = RotationPlanV2 {
            root_key: &other_root,
            ..fixture.plan()
        };
        assert_eq!(
            validate_rotation_plan_v2(&plan),
            Err(EpochRotationErrorV2::Binding("plaintext.rootKeyBase64Url"))
        );
    }

    #[test]
    fn the_previous_epoch_cannot_appear_in_the_new_backup() {
        let golden = golden();
        let fixture = Fixture::new(&golden);
        let mut plaintext = golden_plaintext(&golden).clone();
        let mut previous = plaintext["keyEpochs"][0].clone();
        previous["keyEpochId"] =
            Value::String(uuid(&golden, "/inputs/previousPrimaryKeyEpochId").to_string());
        plaintext["keyEpochs"] = Value::Array(vec![plaintext["keyEpochs"][0].clone(), previous]);
        let mut plan = fixture.plan();
        plan.key_backup_plaintext = &plaintext;
        assert!(matches!(
            validate_rotation_plan_v2(&plan),
            Err(EpochRotationErrorV2::PreviousEpochInBackup(epoch))
                if epoch == uuid(&golden, "/inputs/previousPrimaryKeyEpochId")
        ));
    }

    #[test]
    fn a_new_epoch_backup_must_start_at_revision_one() {
        let golden = golden();
        let fixture = Fixture::new(&golden);
        let mut record = golden_record(&golden).clone();
        record["backupRevision"] = Value::from(2);
        let mut plan = fixture.plan();
        plan.key_backup = &record;
        assert_eq!(
            validate_rotation_plan_v2(&plan),
            Err(EpochRotationErrorV2::BackupRevisionNotInitial(2))
        );

        let mut record = golden_record(&golden).clone();
        record["epochSetRevision"] = Value::from(2);
        let mut plan = fixture.plan();
        plan.key_backup = &record;
        assert_eq!(
            validate_rotation_plan_v2(&plan),
            Err(EpochRotationErrorV2::EpochSetRevisionNotInitial(2))
        );
    }

    #[test]
    fn the_epoch_set_hash_must_match_the_plaintext() {
        let golden = golden();
        let fixture = Fixture::new(&golden);
        let mut record = golden_record(&golden).clone();
        record["epochSetHashBase64Url"] =
            Value::String(fscp_core::v2::encode_base64url_v2(&[0u8; 32]));
        let mut plan = fixture.plan();
        plan.key_backup = &record;
        assert_eq!(
            validate_rotation_plan_v2(&plan),
            Err(EpochRotationErrorV2::EpochSetHashMismatch)
        );
    }

    #[test]
    fn the_bundle_must_carry_the_requested_epoch_identity_and_device() {
        let golden = golden();
        let fixture = Fixture::new(&golden);

        let mut plan = fixture.plan();
        plan.new_key_epoch_id = Uuid::from_u128(0xEE01);
        assert_eq!(
            validate_rotation_plan_v2(&plan),
            Err(EpochRotationErrorV2::Binding(
                "newDeviceKeyBundle.keyEpochId"
            ))
        );

        let other_identity = [7u8; 32];
        let mut plan = fixture.plan();
        plan.identity_ed25519_public_key = &other_identity;
        assert_eq!(
            validate_rotation_plan_v2(&plan),
            Err(EpochRotationErrorV2::Binding("newEpochAccountIdentity"))
        );

        let mut plan = fixture.plan();
        plan.new_device_key_id = Uuid::from_u128(0x1234);
        assert_eq!(
            validate_rotation_plan_v2(&plan),
            Err(EpochRotationErrorV2::Binding("newDeviceKeyId"))
        );
    }

    #[test]
    fn a_plaintext_identity_must_be_the_new_epoch_identity() {
        let golden = golden();
        let fixture = Fixture::new(&golden);
        let mut plaintext = golden_plaintext(&golden).clone();
        plaintext["keyEpochs"][0]["accountIdentityEd25519PublicKeyBase64Url"] =
            Value::String(fscp_core::v2::encode_base64url_v2(&[9u8; 32]));
        let mut plan = fixture.plan();
        plan.key_backup_plaintext = &plaintext;
        assert_eq!(
            validate_rotation_plan_v2(&plan),
            Err(EpochRotationErrorV2::Binding("plaintext.accountIdentity"))
        );
    }

    // -----------------------------------------------------------------------
    // Reset plan and refusal classification
    // -----------------------------------------------------------------------

    #[test]
    fn the_reset_plan_drops_the_previous_epoch_and_restarts_revisions() {
        let previous = Uuid::from_u128(0xAA01);
        let new = Uuid::from_u128(0xAA02);
        let reset = rotation_reset_plan_v2(previous, new).expect("reset plan");
        assert_eq!(reset.previous_primary_key_epoch_id, previous);
        assert_eq!(reset.new_key_epoch_id, new);
        assert_eq!(reset.backup_watermark.primary_key_epoch_id, new);
        assert_eq!(reset.backup_watermark.last_backup_revision, 0);
        assert_eq!(reset.backup_watermark.last_recovery_revision, 0);
        assert_eq!(reset.revision_pin.primary_key_epoch_id, new);
        assert_eq!(reset.revision_pin.backup_revision, 1);
        assert_eq!(reset.revision_pin.recovery_revision, 0);
        assert_eq!(reset.revision_pin.epoch_set_revision, 1);
        assert_eq!(
            rotation_reset_plan_v2(previous, previous),
            Err(EpochRotationErrorV2::Malformed("newKeyEpochId"))
        );
    }

    #[test]
    fn server_refusals_classify_to_the_rotation_vocabulary() {
        assert_eq!(
            classify_epoch_rotation_code_v2(
                "messaging.e2e.epochs.not_allowed_in_current_account_state"
            ),
            Some(EpochRotationRejectV2::NotAllowed)
        );
        assert_eq!(
            classify_epoch_rotation_code_v2("messaging.e2e.epochs.step_up_required"),
            Some(EpochRotationRejectV2::StepUpRequired)
        );
        assert_eq!(
            classify_epoch_rotation_code_v2("messaging.e2e.key_backup.epoch_mismatch"),
            Some(EpochRotationRejectV2::EpochMismatch)
        );
        assert_eq!(
            classify_epoch_rotation_code_v2("messaging.e2e.key_backup.revision_conflict"),
            Some(EpochRotationRejectV2::RevisionConflict)
        );
        assert_eq!(
            classify_epoch_rotation_code_v2("messaging.e2e.key_backup.identity_conflict"),
            Some(EpochRotationRejectV2::IdentityConflict)
        );
        assert_eq!(
            classify_epoch_rotation_code_v2("messaging.e2e.key_backup.kdf_not_allowed"),
            Some(EpochRotationRejectV2::KdfNotAllowed)
        );
        assert_eq!(
            classify_epoch_rotation_code_v2("messaging.e2e.wire.malformed_envelope"),
            None
        );
        assert!(EpochRotationRejectV2::NotAllowed.is_terminal());
        assert!(!EpochRotationRejectV2::RevisionConflict.is_terminal());
    }

    // -----------------------------------------------------------------------
    // Plaintext builder
    // -----------------------------------------------------------------------

    #[test]
    fn the_new_backup_plaintext_carries_one_epoch_without_sessions() {
        let golden = golden();
        let identity_ed_seed = hex32(
            golden["bundleSeeds"]["accountIdentityEd25519SeedHex"]
                .as_str()
                .expect("seed"),
        );
        let identity_ml_seed = hex32(
            golden["bundleSeeds"]["accountIdentityMlDsaSeedHex"]
                .as_str()
                .expect("seed"),
        );
        let identity_ml_private = identity_ml_seed;
        let root_key = fscp_crypto::v2::RootKey::from_bytes([0x42; 32]);
        let ed_public_key = ed_public(&identity_ed_seed);
        let ml_public_key = ml_public(&identity_ml_seed);
        let plaintext = build_rotation_backup_plaintext_v2(&RotationBackupInputV2 {
            new_key_epoch_id: uuid(&golden, "/inputs/newKeyEpochId"),
            previous_primary_key_epoch_id: uuid(&golden, "/inputs/previousPrimaryKeyEpochId"),
            root_key: &root_key,
            identity: BackupAccountIdentityKeysV2 {
                ed25519_private_key: &identity_ed_seed,
                ml_dsa65_private_key: &identity_ml_private,
                ed25519_public_key: &ed_public_key,
                ml_dsa65_public_key: &ml_public_key,
            },
        })
        .expect("rotation plaintext");
        let epoch = &plaintext["keyEpochs"][0];
        assert_eq!(
            epoch["keyEpochId"],
            Value::String(uuid(&golden, "/inputs/newKeyEpochId").to_string())
        );
        assert_eq!(epoch["status"], "active");
        assert_eq!(epoch["conversationSessions"], Value::Array(Vec::new()));
        assert_eq!(
            plaintext["primaryKeyEpochId"],
            Value::String(uuid(&golden, "/inputs/newKeyEpochId").to_string())
        );
        let hash = epoch_set_hash_for_plaintext_v2(&plaintext).expect("commitment");
        assert_eq!(
            fscp_core::v2::decode_base64url_strict_v2(&hash)
                .expect("b64")
                .len(),
            32
        );
    }
}
