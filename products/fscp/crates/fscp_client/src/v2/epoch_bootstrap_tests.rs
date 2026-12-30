//! Cutover / new-account v2 epoch bootstrap tests (`FCS2-5a`), built from the
//! spec-derived harness seeds of `tools/fscp_harness/goldens/normal_epoch_rotation_v2.json`.
//!
//! The body is wrapped in a `#[cfg(test)]` item so `tools/check_fscp_purity.mjs`
//! masks the golden reads: shipped code stays I/O-free.

#[cfg(test)]
mod bootstrap {
    use fscp_core::v2::bundle::{ACCOUNT_DEVICE_BINDING_DOMAIN, DEVICE_KEY_BUNDLE_DOMAIN};
    use fscp_core::v2::canonical_json_v2_bytes;
    use fscp_core::v2::ids::device_key_id_v2;
    use fscp_crypto::ed25519::Ed25519Keypair;
    use fscp_crypto::v2::{MlKem768DecapsulationKey, RootKey, X25519SecretKey};
    use ml_dsa::Keypair as _;
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::v2::backup::{BackupAccountIdentityKeysV2, epoch_set_hash_for_plaintext_v2};
    use crate::v2::epoch_bootstrap::{
        BootstrapBackupInputV2, BootstrapPlanV2, build_bootstrap_backup_plaintext_v2,
        build_bootstrap_request_v2, validate_bootstrap_plan_v2,
    };
    use crate::v2::epoch_rotation::{
        EpochRotationSignerV2, RotationDevicePublicKeysV2, RotationOneTimePreKeyV2,
        RotationSignatureHalvesV2, build_rotation_device_bundle_v2,
    };
    use crate::v2::error::EpochRotationErrorV2;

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

    /// The golden's hybrid signing halves, rebuilt through the production
    /// `ed25519`/`ml-dsa` implementations.
    struct BootstrapSigner {
        device_ed: [u8; 32],
        device_ml: [u8; 32],
        identity_ed: [u8; 32],
        identity_ml: [u8; 32],
    }

    impl BootstrapSigner {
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

    impl EpochRotationSignerV2 for BootstrapSigner {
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

    fn signature_preimage(domain: &str, canonical: &[u8]) -> Vec<u8> {
        let mut preimage = Vec::with_capacity(domain.len() + 3 + canonical.len());
        preimage.extend_from_slice(domain.as_bytes());
        preimage.extend_from_slice(b" | ");
        preimage.extend_from_slice(canonical);
        preimage
    }

    /// Change a signed bundle and sign the result again, so the §3.2 verifier
    /// accepts it and the plan validator is the one under test.
    fn resign(
        mut bundle: Value,
        signer: &BootstrapSigner,
        mutate: impl FnOnce(&mut Value),
    ) -> Value {
        mutate(&mut bundle);
        {
            let object = bundle.as_object_mut().expect("bundle object");
            object.remove("deviceSignature");
            object
                .get_mut("accountIdentity")
                .and_then(Value::as_object_mut)
                .expect("accountIdentity")
                .remove("signature");
        }
        let canonical = canonical_json_v2_bytes(&bundle).expect("unsigned canonical");
        let device = signer
            .sign_device_bundle(&signature_preimage(DEVICE_KEY_BUNDLE_DOMAIN, &canonical))
            .expect("device signature");
        let account = signer
            .sign_account_binding(&signature_preimage(
                ACCOUNT_DEVICE_BINDING_DOMAIN,
                &canonical,
            ))
            .expect("account signature");
        let object = bundle.as_object_mut().expect("bundle object");
        object.insert(
            "deviceSignature".to_owned(),
            json!({
                "ed25519Base64Url": device.ed25519_base64_url,
                "mlDsa65Base64Url": device.ml_dsa65_base64_url,
            }),
        );
        object
            .get_mut("accountIdentity")
            .and_then(Value::as_object_mut)
            .expect("accountIdentity")
            .insert(
                "signature".to_owned(),
                json!({
                    "ed25519Base64Url": account.ed25519_base64_url,
                    "mlDsa65Base64Url": account.ml_dsa65_base64_url,
                }),
            );
        bundle
    }

    /// Bootstrap inputs rebuilt from the golden seeds; the golden backup record
    /// and plaintext already describe one active epoch without sessions.
    struct Fixture {
        golden: Value,
        signer: BootstrapSigner,
        bundle: Value,
        identity_ed25519_public_key: [u8; 32],
        identity_ml_dsa_65_public_key: Vec<u8>,
        identity_ed_seed: [u8; 32],
        identity_ml_seed: [u8; 32],
        root_key: RootKey,
        user_uuid: Uuid,
        new_key_epoch_id: Uuid,
        new_device_key_id: Uuid,
        new_device_uuid: Uuid,
        idempotency_key: Uuid,
        ux_confirmation_id: Uuid,
        account_recovery_session_id: Uuid,
    }

    impl Fixture {
        fn new(golden: Value) -> Self {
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
            let identity_dh_public_key = *X25519SecretKey::from_bytes(hex32(
                seeds["identityDhSeedHex"].as_str().expect("seed"),
            ))
            .public_key()
            .as_bytes();
            let signed_pre_key_dh_public_key = *X25519SecretKey::from_bytes(hex32(
                seeds["signedPreKeyDhSeedHex"].as_str().expect("seed"),
            ))
            .public_key()
            .as_bytes();
            let signed_pre_key_ml_kem_public_key = MlKem768DecapsulationKey::from_seed(&hex64(
                seeds["signedPreKeyMlKemSeedHex"].as_str().expect("seed"),
            ))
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

            let signer = BootstrapSigner::from_golden(&golden);
            let device = RotationDevicePublicKeysV2 {
                device_uuid: uuid(&golden, "/inputs/newDeviceUuid"),
                identity_dh_public_key: &identity_dh_public_key,
                signing_ed25519_public_key: &device_ed25519_public_key,
                signing_ml_dsa_65_public_key: &device_ml_dsa_65_public_key,
                signed_pre_key_id: uuid(&golden, "/inputs/newSignedPreKeyId"),
                signed_pre_key_dh_public_key: &signed_pre_key_dh_public_key,
                signed_pre_key_ml_kem_public_key: &signed_pre_key_ml_kem_public_key,
                one_time_pre_keys: &one_time_pre_keys,
                preview_key: None,
            };
            let bundle = build_rotation_device_bundle_v2(
                uuid(&golden, "/inputs/userUuid"),
                uuid(&golden, "/inputs/newKeyEpochId"),
                &identity_ed25519_public_key,
                &identity_ml_dsa_65_public_key,
                &device,
                &signer,
            )
            .expect("rebuilt bootstrap bundle");
            let root_key_raw = fscp_core::v2::decode_base64url_strict_v2(
                golden["keyBackup"]["plaintext"]["keyEpochs"][0]["rootKeyBase64Url"]
                    .as_str()
                    .expect("rootKeyBase64Url"),
            )
            .expect("root key b64");
            let root_key = RootKey::from_bytes(
                root_key_raw
                    .as_slice()
                    .try_into()
                    .expect("32-byte root key"),
            );
            Self {
                user_uuid: uuid(&golden, "/inputs/userUuid"),
                new_key_epoch_id: uuid(&golden, "/inputs/newKeyEpochId"),
                new_device_key_id: uuid(&golden, "/inputs/newDeviceKeyId"),
                new_device_uuid: uuid(&golden, "/inputs/newDeviceUuid"),
                idempotency_key: uuid(&golden, "/inputs/idempotencyKey"),
                ux_confirmation_id: uuid(&golden, "/inputs/uxConfirmationId"),
                account_recovery_session_id: uuid(&golden, "/inputs/accountRecoverySessionId"),
                identity_ed25519_public_key,
                identity_ml_dsa_65_public_key,
                identity_ed_seed,
                identity_ml_seed,
                root_key,
                signer,
                bundle,
                golden,
            }
        }

        fn plaintext(&self) -> &Value {
            &self.golden["keyBackup"]["plaintext"]
        }

        fn record(&self) -> &Value {
            &self.golden["keyBackup"]["record"]
        }

        /// A `locked`/`active` bootstrap: recovery session and step-up present.
        fn plan(&self) -> BootstrapPlanV2<'_> {
            BootstrapPlanV2 {
                user_uuid: self.user_uuid,
                idempotency_key: self.idempotency_key,
                ux_confirmation_id: self.ux_confirmation_id,
                account_recovery_session_id: Some(self.account_recovery_session_id),
                step_up_token: Some("step-up-token-4f1c"),
                new_key_epoch_id: self.new_key_epoch_id,
                new_device_key_id: self.new_device_key_id,
                root_key: &self.root_key,
                identity_ed25519_public_key: &self.identity_ed25519_public_key,
                identity_ml_dsa_65_public_key: &self.identity_ml_dsa_65_public_key,
                new_device_key_bundle: &self.bundle,
                key_backup: self.record(),
                key_backup_plaintext: self.plaintext(),
            }
        }
    }

    fn fixture() -> Fixture {
        Fixture::new(golden())
    }

    const BOOTSTRAP_FIELDS: [&str; 8] = [
        "idempotencyKey",
        "keyBackup",
        "newDeviceKeyBundle",
        "newDeviceKeyId",
        "newEpochAccountIdentityMlDsa65PublicKeyBase64Url",
        "newEpochAccountIdentityPublicKeyBase64Url",
        "newKeyEpochId",
        "uxConfirmationId",
    ];

    fn fields(request: &Value) -> Vec<String> {
        request
            .as_object()
            .expect("request object")
            .keys()
            .cloned()
            .collect()
    }

    // -----------------------------------------------------------------------
    // Request body: optional field presence
    // -----------------------------------------------------------------------

    #[test]
    fn a_not_initialized_bootstrap_sends_only_the_first_epoch_fields() {
        let fixture = fixture();
        let mut plan = fixture.plan();
        plan.account_recovery_session_id = None;
        plan.step_up_token = None;
        let request = build_bootstrap_request_v2(&plan).expect("bootstrap request");

        let mut fields = fields(&request);
        fields.sort_unstable();
        assert_eq!(fields, BOOTSTRAP_FIELDS, "the §3.5/§3.6 field set is fixed");
        assert_eq!(
            request["idempotencyKey"].as_str(),
            Some(fixture.idempotency_key.to_string().as_str())
        );
        assert_eq!(
            request["newKeyEpochId"].as_str(),
            Some(fixture.new_key_epoch_id.to_string().as_str())
        );
        assert_eq!(
            request["newDeviceKeyId"].as_str(),
            Some(fixture.new_device_key_id.to_string().as_str())
        );
        for absent in [
            "accountRecoverySessionId",
            "stepUpToken",
            "newDeviceSigningPublicKeyBase64Url",
            "newDeviceAgreementPublicKeyBase64Url",
        ] {
            assert!(
                !request.as_object().expect("object").contains_key(absent),
                "{absent} must be absent, not null"
            );
        }
        let identity_ed = Value::String(fscp_core::v2::encode_base64url_v2(
            &fixture.identity_ed25519_public_key,
        ));
        let identity_ml = Value::String(fscp_core::v2::encode_base64url_v2(
            &fixture.identity_ml_dsa_65_public_key,
        ));
        assert_eq!(
            request["newEpochAccountIdentityPublicKeyBase64Url"],
            identity_ed
        );
        assert_eq!(
            request["newEpochAccountIdentityMlDsa65PublicKeyBase64Url"],
            identity_ml
        );
        assert_eq!(request["newDeviceKeyBundle"], fixture.bundle);
        assert_eq!(request["keyBackup"], *fixture.record());
    }

    #[test]
    fn a_locked_bootstrap_sends_the_recovery_session_but_no_step_up() {
        let fixture = fixture();
        let mut plan = fixture.plan();
        plan.step_up_token = None;
        let request = build_bootstrap_request_v2(&plan).expect("bootstrap request");
        assert_eq!(
            request["accountRecoverySessionId"].as_str(),
            Some(fixture.account_recovery_session_id.to_string().as_str())
        );
        assert!(
            !request
                .as_object()
                .expect("object")
                .contains_key("stepUpToken")
        );
        assert_eq!(fields(&request).len(), BOOTSTRAP_FIELDS.len() + 1);
    }

    #[test]
    fn an_active_step_up_sends_the_token_verbatim() {
        let fixture = fixture();
        let mut plan = fixture.plan();
        plan.account_recovery_session_id = None;
        plan.step_up_token = Some("eyJhbGciOi.step-up.token");
        let request = build_bootstrap_request_v2(&plan).expect("bootstrap request");
        assert_eq!(
            request["stepUpToken"].as_str(),
            Some("eyJhbGciOi.step-up.token"),
            "the step-up token is forwarded byte-for-byte"
        );
        assert!(
            !request
                .as_object()
                .expect("object")
                .contains_key("accountRecoverySessionId")
        );
        assert_eq!(fields(&request).len(), BOOTSTRAP_FIELDS.len() + 1);
    }

    #[test]
    fn both_optional_fields_are_sent_together_from_the_plan() {
        let fixture = fixture();
        let request = build_bootstrap_request_v2(&fixture.plan()).expect("bootstrap request");
        assert_eq!(
            request["accountRecoverySessionId"].as_str(),
            Some(fixture.account_recovery_session_id.to_string().as_str())
        );
        assert_eq!(request["stepUpToken"].as_str(), Some("step-up-token-4f1c"));
        assert_eq!(fields(&request).len(), BOOTSTRAP_FIELDS.len() + 2);
    }

    // -----------------------------------------------------------------------
    // Verified plan
    // -----------------------------------------------------------------------

    #[test]
    fn a_verified_bootstrap_returns_the_derived_device_ids() {
        let fixture = fixture();
        let verified = validate_bootstrap_plan_v2(&fixture.plan()).expect("verified bootstrap");
        assert_eq!(verified.new_device_uuid, fixture.new_device_uuid);
        assert_eq!(verified.new_device_key_id, fixture.new_device_key_id);
        assert_eq!(
            verified.new_device_key_id,
            device_key_id_v2(
                &fixture.user_uuid,
                &verified.new_device_uuid,
                &fixture.new_key_epoch_id,
            ),
            "the verified id is the UUIDv5 derivation, not a request field"
        );
        assert_eq!(
            fixture.bundle["deviceKeyId"].as_str(),
            Some(verified.new_device_key_id.to_string().as_str())
        );
    }

    // -----------------------------------------------------------------------
    // Required ids
    // -----------------------------------------------------------------------

    #[test]
    fn nil_required_bootstrap_ids_are_rejected() {
        let fixture = fixture();

        let mut plan = fixture.plan();
        plan.idempotency_key = Uuid::nil();
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::Malformed("ids"))
        );

        let mut plan = fixture.plan();
        plan.ux_confirmation_id = Uuid::nil();
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::Malformed("ids"))
        );

        let mut plan = fixture.plan();
        plan.new_key_epoch_id = Uuid::nil();
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::Malformed("ids"))
        );

        let mut plan = fixture.plan();
        plan.new_device_key_id = Uuid::nil();
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::Malformed("ids"))
        );
    }

    #[test]
    fn a_nil_recovery_session_or_empty_step_up_token_is_rejected() {
        let fixture = fixture();
        let mut plan = fixture.plan();
        plan.account_recovery_session_id = Some(Uuid::nil());
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::Malformed("accountRecoverySessionId"))
        );

        let mut plan = fixture.plan();
        plan.step_up_token = Some("");
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::Malformed("stepUpToken"))
        );
    }

    // -----------------------------------------------------------------------
    // Bundle bindings
    // -----------------------------------------------------------------------

    #[test]
    fn the_bootstrap_bundle_must_bind_the_planned_user_and_epoch() {
        let fixture = fixture();
        let mut plan = fixture.plan();
        plan.user_uuid = Uuid::from_u128(0x1234);
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::Binding("newDeviceKeyBundle.userUuid"))
        );

        let mut plan = fixture.plan();
        plan.new_key_epoch_id = Uuid::from_u128(0xEE01);
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::Binding(
                "newDeviceKeyBundle.keyEpochId"
            ))
        );
    }

    #[test]
    fn the_bootstrap_device_key_id_matches_the_bundle_and_its_derivation() {
        let fixture = fixture();

        let mut plan = fixture.plan();
        plan.new_device_key_id = Uuid::from_u128(0x1234);
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::Binding("newDeviceKeyId"))
        );

        // Another device with its own correctly derived id no longer matches the
        // planned device, even though the bundle itself verifies.
        let other_device = Uuid::from_u128(0xDD01);
        let other_bundle = resign(fixture.bundle.clone(), &fixture.signer, |bundle| {
            bundle["deviceUuid"] = json!(other_device.to_string());
            bundle["deviceKeyId"] = json!(
                device_key_id_v2(&fixture.user_uuid, &other_device, &fixture.new_key_epoch_id,)
                    .to_string()
            );
        });
        let mut plan = fixture.plan();
        plan.new_device_key_bundle = &other_bundle;
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::Binding("newDeviceKeyId"))
        );

        // A declared id that is not the UUIDv5 derivation is caught by §3.2.
        let mut tampered = fixture.bundle.clone();
        tampered["deviceKeyId"] = json!(Uuid::from_u128(0xBAD).to_string());
        let mut plan = fixture.plan();
        plan.new_device_key_bundle = &tampered;
        assert!(matches!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::BundleRejected(message))
                if message.contains("UUIDv5 derivation")
        ));
    }

    #[test]
    fn a_bootstrap_bundle_must_start_at_the_first_revision() {
        let fixture = fixture();
        let revision_two = resign(fixture.bundle.clone(), &fixture.signer, |bundle| {
            bundle["bundleRevision"] = json!(2);
        });
        let mut plan = fixture.plan();
        plan.new_device_key_bundle = &revision_two;
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::Binding(
                "newDeviceKeyBundle.bundleRevision"
            ))
        );

        let revision_zero = resign(fixture.bundle.clone(), &fixture.signer, |bundle| {
            bundle["bundleRevision"] = json!(0);
        });
        let mut plan = fixture.plan();
        plan.new_device_key_bundle = &revision_zero;
        assert!(matches!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::BundleRejected(_))
        ));
    }

    // -----------------------------------------------------------------------
    // Backup record
    // -----------------------------------------------------------------------

    #[test]
    fn the_bootstrap_backup_must_belong_to_the_planned_user_and_epoch() {
        let fixture = fixture();

        let mut record = fixture.record().clone();
        record["userUuid"] = json!(Uuid::from_u128(0xAB01).to_string());
        let mut plan = fixture.plan();
        plan.key_backup = &record;
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::Binding("keyBackup.userUuid"))
        );

        let mut record = fixture.record().clone();
        record["primaryKeyEpochId"] = json!(Uuid::from_u128(0xAB02).to_string());
        let mut plan = fixture.plan();
        plan.key_backup = &record;
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::Binding("keyBackup.primaryKeyEpochId"))
        );
    }

    #[test]
    fn a_bootstrap_backup_must_start_at_revision_one() {
        let fixture = fixture();

        let mut record = fixture.record().clone();
        record["backupRevision"] = json!(2);
        let mut plan = fixture.plan();
        plan.key_backup = &record;
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::BackupRevisionNotInitial(2))
        );

        let mut record = fixture.record().clone();
        record["epochSetRevision"] = json!(2);
        let mut plan = fixture.plan();
        plan.key_backup = &record;
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::EpochSetRevisionNotInitial(2))
        );
    }

    #[test]
    fn the_bootstrap_epoch_set_hash_must_match_the_plaintext() {
        let fixture = fixture();
        let mut record = fixture.record().clone();
        record["epochSetHashBase64Url"] = json!(fscp_core::v2::encode_base64url_v2(&[0u8; 32]));
        let mut plan = fixture.plan();
        plan.key_backup = &record;
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::EpochSetHashMismatch)
        );
    }

    // -----------------------------------------------------------------------
    // Plaintext epoch set
    // -----------------------------------------------------------------------

    /// One structurally valid §10.1 session entry (the plan must nevertheless
    /// reject any session in a bootstrap epoch).
    fn session_value(epoch: Uuid, own_device: Uuid) -> Value {
        let key = |tag: u8| fscp_core::v2::encode_base64url_v2(&[tag; 32]);
        let state = json!({
            "version": 2,
            "sessionIdBase64Url": key(0x51),
            "initiatorDeviceUuid": own_device.to_string(),
            "initiatorKeyEpochId": epoch.to_string(),
            "responderKeyEpochId": epoch.to_string(),
            "rootKey": key(0x52),
            "dhSelfPrivate": key(0x53),
            "dhSelfPublic": key(0x53),
            "dhPeerPublic": key(0x54),
            "sendChainKey": key(0x55),
            "recvChainKey": key(0x56),
            "sendN": 0,
            "recvN": 0,
            "pn": 0,
            "skipped": [],
        });
        let canonical = canonical_json_v2_bytes(&state).expect("state canonical");
        json!({
            "ownDeviceUuid": own_device.to_string(),
            "conversationUuid": Uuid::from_u128(0xC0FFEE).to_string(),
            "peerUserUuid": Uuid::from_u128(0xBEEF).to_string(),
            "peerDeviceUuid": Uuid::from_u128(0xBEEF01).to_string(),
            "sessionIdBase64Url": key(0x51),
            "initiatorDeviceUuid": own_device.to_string(),
            "initiatorKeyEpochId": epoch.to_string(),
            "responderKeyEpochId": epoch.to_string(),
            "ratchetStateBase64Url": fscp_core::v2::encode_base64url_v2(&canonical),
        })
    }

    #[test]
    fn a_bootstrap_plaintext_carries_exactly_one_active_epoch() {
        let fixture = fixture();

        let mut plaintext = fixture.plaintext().clone();
        plaintext["keyEpochs"] = json!([]);
        let mut plan = fixture.plan();
        plan.key_backup_plaintext = &plaintext;
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::BackupEpochSet)
        );

        let mut plaintext = fixture.plaintext().clone();
        let epoch = plaintext["keyEpochs"][0].clone();
        plaintext["keyEpochs"] = json!([epoch.clone(), epoch]);
        let mut plan = fixture.plan();
        plan.key_backup_plaintext = &plaintext;
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::BackupEpochSet)
        );

        let mut plaintext = fixture.plaintext().clone();
        plaintext["keyEpochs"][0]["keyEpochId"] = json!(Uuid::from_u128(0xAB03).to_string());
        let mut plan = fixture.plan();
        plan.key_backup_plaintext = &plaintext;
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::BackupEpochSet)
        );

        let mut plaintext = fixture.plaintext().clone();
        plaintext["primaryKeyEpochId"] = json!(Uuid::from_u128(0xAB04).to_string());
        let mut plan = fixture.plan();
        plan.key_backup_plaintext = &plaintext;
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::Binding("plaintext.primaryKeyEpochId"))
        );
    }

    #[test]
    fn a_bootstrap_epoch_must_be_active_and_carry_no_sessions() {
        let fixture = fixture();

        let mut plaintext = fixture.plaintext().clone();
        plaintext["keyEpochs"][0]["status"] = json!("locked");
        let mut plan = fixture.plan();
        plan.key_backup_plaintext = &plaintext;
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::BackupEpochSet)
        );

        let mut plaintext = fixture.plaintext().clone();
        plaintext["keyEpochs"][0]["conversationSessions"] = json!([session_value(
            fixture.new_key_epoch_id,
            fixture.new_device_uuid,
        )]);
        let mut plan = fixture.plan();
        plan.key_backup_plaintext = &plaintext;
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::BackupEpochSet)
        );
    }

    #[test]
    fn the_bootstrap_plaintext_must_carry_the_planned_identity_and_root_key() {
        let fixture = fixture();

        let mut plaintext = fixture.plaintext().clone();
        plaintext["keyEpochs"][0]["accountIdentityEd25519PublicKeyBase64Url"] =
            json!(fscp_core::v2::encode_base64url_v2(&[9u8; 32]));
        let mut plan = fixture.plan();
        plan.key_backup_plaintext = &plaintext;
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::Binding("plaintext.accountIdentity"))
        );

        let mut plaintext = fixture.plaintext().clone();
        plaintext["keyEpochs"][0]["accountIdentityMlDsa65PublicKeyBase64Url"] =
            json!(fscp_core::v2::encode_base64url_v2(&[9u8; 1952]));
        let mut plan = fixture.plan();
        plan.key_backup_plaintext = &plaintext;
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::Binding("plaintext.accountIdentity"))
        );

        let other_root = RootKey::from_bytes([0x43; 32]);
        let plan = BootstrapPlanV2 {
            root_key: &other_root,
            ..fixture.plan()
        };
        assert_eq!(
            validate_bootstrap_plan_v2(&plan),
            Err(EpochRotationErrorV2::Binding("plaintext.rootKeyBase64Url"))
        );
    }

    // -----------------------------------------------------------------------
    // Plaintext builder
    // -----------------------------------------------------------------------

    #[test]
    fn the_bootstrap_plaintext_builder_carries_one_active_epoch_without_sessions() {
        let fixture = fixture();
        let input = |new_key_epoch_id: Uuid| BootstrapBackupInputV2 {
            new_key_epoch_id,
            root_key: &fixture.root_key,
            identity: BackupAccountIdentityKeysV2 {
                ed25519_private_key: &fixture.identity_ed_seed,
                ml_dsa65_private_key: &fixture.identity_ml_seed,
                ed25519_public_key: &fixture.identity_ed25519_public_key,
                ml_dsa65_public_key: &fixture.identity_ml_dsa_65_public_key,
            },
        };

        let plaintext = build_bootstrap_backup_plaintext_v2(&input(fixture.new_key_epoch_id))
            .expect("bootstrap plaintext");
        assert_eq!(
            plaintext["primaryKeyEpochId"],
            json!(fixture.new_key_epoch_id.to_string())
        );
        let epochs = plaintext["keyEpochs"].as_array().expect("epochs");
        assert_eq!(epochs.len(), 1);
        assert_eq!(
            epochs[0]["keyEpochId"],
            json!(fixture.new_key_epoch_id.to_string())
        );
        assert_eq!(epochs[0]["status"], json!("active"));
        assert_eq!(epochs[0]["conversationSessions"], json!([]));
        let hash = epoch_set_hash_for_plaintext_v2(&plaintext).expect("commitment");
        assert_eq!(
            fscp_core::v2::decode_base64url_strict_v2(&hash)
                .expect("b64")
                .len(),
            32
        );

        assert_eq!(
            build_bootstrap_backup_plaintext_v2(&input(Uuid::nil())),
            Err(EpochRotationErrorV2::Malformed("newKeyEpochId"))
        );
    }
}
