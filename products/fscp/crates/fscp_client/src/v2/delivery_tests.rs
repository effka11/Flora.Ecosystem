//! FCS-2 delivery tests (`FCS2-3b-1`): pending/active device identity, account
//! identity binding, pre-key lease, retention, directed sessions and the
//! pre-unwrap replay gate, against the checked-in harness goldens.
//!
//! The body is wrapped in a `#[cfg(test)]` item so `tools/check_fscp_purity.mjs`
//! masks the golden reads: shipped code stays I/O-free.

#[cfg(test)]
mod delivery {
    use std::collections::BTreeSet;

    use fscp_core::v2::{
        EnvelopeErrorV2, decode_base64url_strict_v2, device_key_id_v2, encode_base64url_v2,
        encode_fscp2_wire_v2, parse_fscp2_wire_v2,
    };
    use fscp_crypto::v2::{MessageKey, RootKey, X25519Keypair, X25519PublicKey, X25519SecretKey};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::v2::bundle::ActiveDeviceBundleV2;
    use crate::v2::device::{
        DeviceIdentityError, FSCP_V2_MAX_ONE_TIME_PREKEYS, PendingDeviceBundleV2,
        check_active_device_activation_v2, device_approve_preimage_v2, plan_re_enrollment_v2,
        validate_pending_device_bundle_shape_v2,
    };
    use crate::v2::envelope::{
        OpenedDmEnvelopeV2, OwnEnvelopeRecipientV2, open_verified_dm_envelope_with_message_key_v2,
        recipient_entry_for_device_v2, verify_dm_envelope_v2,
    };
    use crate::v2::error::EnvelopeError;
    use crate::v2::identity::{
        AccountIdentityPublicV2, IdentityBindingVerdictV2, SenderBundleCheckV2, SenderBundleError,
        SenderBundleVerdictV2, check_sender_device_bundle_v2, classify_account_identity_binding_v2,
        identity_verdict_action_v2,
    };
    use crate::v2::outbound::{
        OutboundError, PersistedOutboundSendV2, SendAttemptOutcomeV2, SendRetryActionV2,
        retry_wire_v2, send_retry_action_v2,
    };
    use crate::v2::peer_sessions::FscpV2PeerSessions;
    use crate::v2::pqxdh::{PqxdhInitiatorInput, PqxdhSessionContext, derive_pqxdh_initiator};
    use crate::v2::prekeys::{
        LeaseBundleExpectationV2, LeaseFailureV2, LeaseRecoveryV2, PreKeyLeaseError,
        PreKeyLeaseRequestV2, VerifiedPreKeyLeaseV2, lease_failure_recovery_v2,
        verify_prekey_lease_v2,
    };
    use crate::v2::replay::{
        InboundRejectV2, InboundReplayRejectionV2, InboundReplayVerdictV2, SenderDeviceStatusV2,
        SenderInboundStateV2, classify_inbound_replay_v2, inbound_credential_checks_v2,
        inbound_gate_from_verdict_v2, inbound_replay_keys_v2, replay_emit_v2,
        stored_inbound_result_v2,
    };
    use crate::v2::retention::{
        ConsumedPreKeyRetentionV2, PreKeyRetentionError, ReservedPreKeyPrivateHalfV2,
        SignedPreKeyRetentionV2,
    };
    use crate::v2::safety_number::{
        SAFETY_NUMBER_ML_DSA_65_PUBLIC_KEY_BYTES, SafetyNumberIdentityV2, safety_number_v2,
    };
    use crate::v2::session::FscpV2SessionState;

    const BUNDLE_GOLDEN: &str =
        include_str!("../../../../../../tools/fscp_harness/goldens/device_bundle_v2.json");
    const ENVELOPE_GOLDEN: &str =
        include_str!("../../../../../../tools/fscp_harness/goldens/envelope_v2.json");

    fn bundle_golden() -> Value {
        serde_json::from_str(BUNDLE_GOLDEN).expect("device bundle golden")
    }

    fn envelope_golden() -> Value {
        serde_json::from_str(ENVELOPE_GOLDEN).expect("envelope golden")
    }

    fn uuid(value: &Value) -> Uuid {
        Uuid::parse_str(value.as_str().expect("uuid string")).expect("uuid")
    }

    fn published_bundle() -> Value {
        bundle_golden()["publishedActiveBundle"].clone()
    }

    fn sender_device_uuid() -> Uuid {
        Uuid::parse_str("77777777-7777-4777-8777-777777777777").expect("sender device")
    }

    /// A pending-shaped bundle: the golden active bundle without
    /// `accountIdentity`, with syntactically valid (all-zero) signatures.
    fn pending_shaped_bundle() -> Value {
        let mut bundle = published_bundle();
        let object = bundle.as_object_mut().expect("bundle object");
        object.remove("accountIdentity");
        object.insert(
            "deviceSignature".to_string(),
            json!({
                "ed25519Base64Url": encode_base64url_v2(&[0_u8; 64]),
                "mlDsa65Base64Url": encode_base64url_v2(&[0_u8; 3309]),
            }),
        );
        bundle
    }

    // -----------------------------------------------------------------------
    // Device identity (§3.2/§3.4, D30)
    // -----------------------------------------------------------------------

    #[test]
    fn pending_shape_rejects_v1_identity_and_account_identity() {
        let pending = pending_shaped_bundle();
        let facts =
            validate_pending_device_bundle_shape_v2(&pending).expect("pending shape is valid");
        assert_eq!(facts.bundle_revision, 1);
        assert_eq!(facts.device_key_id, uuid(&pending["deviceKeyId"]));
        assert_eq!(facts.one_time_pre_key_count, 1);
        assert!(!facts.preview_key_present);

        let mut v1 = pending.clone();
        v1["version"] = json!(1);
        assert_eq!(
            validate_pending_device_bundle_shape_v2(&v1),
            Err(DeviceIdentityError::V1IdentityNotReadable)
        );
        assert_eq!(
            DeviceIdentityError::V1IdentityNotReadable.code(),
            "v1_identity_not_readable"
        );

        let mut version3 = pending.clone();
        version3["version"] = json!(3);
        assert_eq!(
            validate_pending_device_bundle_shape_v2(&version3),
            Err(DeviceIdentityError::UnsupportedVersion(3))
        );

        let mut with_identity = pending.clone();
        with_identity["accountIdentity"] = Value::Null;
        assert_eq!(
            validate_pending_device_bundle_shape_v2(&with_identity),
            Err(DeviceIdentityError::PendingCarriesAccountIdentity)
        );

        let mut revision_two = pending.clone();
        revision_two["bundleRevision"] = json!(2);
        assert_eq!(
            validate_pending_device_bundle_shape_v2(&revision_two),
            Err(DeviceIdentityError::PendingRevisionNotOne)
        );

        let mut wrong_key_id = pending.clone();
        wrong_key_id["deviceKeyId"] = json!(Uuid::nil().to_string());
        assert_eq!(
            validate_pending_device_bundle_shape_v2(&wrong_key_id),
            Err(DeviceIdentityError::DeviceKeyIdDerivation)
        );

        let mut unknown_field = pending.clone();
        unknown_field["status"] = json!("active");
        assert_eq!(
            validate_pending_device_bundle_shape_v2(&unknown_field),
            Err(DeviceIdentityError::Malformed("unknown bundle field"))
        );
    }

    #[test]
    fn pending_shape_enforces_pre_key_pool_limits_and_key_lengths() {
        let pending = pending_shaped_bundle();
        assert_eq!(
            pending["oneTimePreKeys"]
                .as_array()
                .expect("OPK array")
                .len(),
            1
        );
        let template = pending["oneTimePreKeys"][0].clone();

        let mut too_many = pending.clone();
        let entries: Vec<Value> = (0..=FSCP_V2_MAX_ONE_TIME_PREKEYS)
            .map(|index| {
                let mut entry = template.clone();
                entry["preKeyId"] = json!(format!("{index:08x}-1111-4111-8111-111111111111"));
                entry
            })
            .collect();
        assert_eq!(entries.len(), FSCP_V2_MAX_ONE_TIME_PREKEYS + 1);
        too_many["oneTimePreKeys"] = Value::Array(entries);
        assert_eq!(
            validate_pending_device_bundle_shape_v2(&too_many),
            Err(DeviceIdentityError::Malformed("oneTimePreKeys"))
        );

        let mut short_dh = pending.clone();
        short_dh["oneTimePreKeys"][0]["dhPublicKeyBase64Url"] =
            json!(encode_base64url_v2(&[7_u8; 31]));
        assert_eq!(
            validate_pending_device_bundle_shape_v2(&short_dh),
            Err(DeviceIdentityError::Malformed(
                "oneTimePreKeys.dhPublicKeyBase64Url"
            ))
        );

        let mut short_ml_kem = pending.clone();
        short_ml_kem["oneTimePreKeys"][0]["mlKemPublicKeyBase64Url"] =
            json!(encode_base64url_v2(&[7_u8; 1183]));
        assert_eq!(
            validate_pending_device_bundle_shape_v2(&short_ml_kem),
            Err(DeviceIdentityError::Malformed(
                "oneTimePreKeys.mlKemPublicKeyBase64Url"
            ))
        );

        let mut unknown_entry_field = pending;
        unknown_entry_field["oneTimePreKeys"][0]["expiresAt"] = json!("2026-12-01T00:00:00.000Z");
        assert_eq!(
            validate_pending_device_bundle_shape_v2(&unknown_entry_field),
            Err(DeviceIdentityError::Malformed("oneTimePreKeys"))
        );
    }

    #[test]
    fn pending_shape_validates_the_preview_key_object() {
        let mut with_preview = pending_shaped_bundle();
        with_preview["previewKey"] = json!({
            "keyId": "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee",
            "dhPublicKeyBase64Url": encode_base64url_v2(&[3_u8; 32]),
            "mlKemPublicKeyBase64Url": encode_base64url_v2(&[4_u8; 1184]),
        });
        let facts = validate_pending_device_bundle_shape_v2(&with_preview)
            .expect("a well-formed preview key is accepted");
        assert!(facts.preview_key_present);

        let mut invalid_key_id = with_preview.clone();
        invalid_key_id["previewKey"]["keyId"] = json!("not-a-uuid");
        assert_eq!(
            validate_pending_device_bundle_shape_v2(&invalid_key_id),
            Err(DeviceIdentityError::Malformed("previewKey.keyId"))
        );

        let mut short_dh = with_preview.clone();
        short_dh["previewKey"]["dhPublicKeyBase64Url"] = json!(encode_base64url_v2(&[3_u8; 31]));
        assert_eq!(
            validate_pending_device_bundle_shape_v2(&short_dh),
            Err(DeviceIdentityError::Malformed(
                "previewKey.dhPublicKeyBase64Url"
            ))
        );

        let mut short_ml_kem = with_preview.clone();
        short_ml_kem["previewKey"]["mlKemPublicKeyBase64Url"] =
            json!(encode_base64url_v2(&[4_u8; 1183]));
        assert_eq!(
            validate_pending_device_bundle_shape_v2(&short_ml_kem),
            Err(DeviceIdentityError::Malformed(
                "previewKey.mlKemPublicKeyBase64Url"
            ))
        );

        let mut not_an_object = pending_shaped_bundle();
        not_an_object["previewKey"] = json!("present");
        assert_eq!(
            validate_pending_device_bundle_shape_v2(&not_an_object),
            Err(DeviceIdentityError::Malformed("previewKey"))
        );

        let mut extra_field = with_preview;
        extra_field["previewKey"]["rotation"] = json!(1);
        assert_eq!(
            validate_pending_device_bundle_shape_v2(&extra_field),
            Err(DeviceIdentityError::Malformed("previewKey"))
        );
    }

    #[test]
    fn pending_signature_is_bound_to_the_pending_preimage() {
        // The active bundle's device signature covers a preimage that reduces
        // `accountIdentity` to its public keys; it can never authorize the
        // pending form, whose preimage has no `accountIdentity` at all.
        let active = published_bundle();
        assert!(matches!(
            PendingDeviceBundleV2::verify(&active),
            Err(DeviceIdentityError::PendingCarriesAccountIdentity)
        ));

        let pending = pending_shaped_bundle();
        assert!(matches!(
            PendingDeviceBundleV2::verify(&pending),
            Err(DeviceIdentityError::SignatureRejected(_))
        ));
    }

    #[test]
    fn active_bundle_activates_only_its_own_pending_device() {
        let golden = bundle_golden();
        let pending = pending_shaped_bundle();
        let facts = validate_pending_device_bundle_shape_v2(&pending).expect("pending shape");

        let active = check_active_device_activation_v2(&facts, &golden["publishedActiveBundle"])
            .expect("the active bundle continues this pending device (revision 1, same keys)");
        assert_eq!(active.device_uuid(), uuid(&pending["deviceUuid"]));
        assert_eq!(active.bundle_revision(), 1);

        let mut other_device = facts.clone();
        other_device.device_uuid = Uuid::nil();
        assert_eq!(
            check_active_device_activation_v2(&other_device, &golden["publishedActiveBundle"])
                .err(),
            Some(DeviceIdentityError::PendingActiveMismatch)
        );

        let mut tampered = golden["publishedActiveBundle"].clone();
        tampered["signingEd25519PublicKeyBase64Url"] = json!(encode_base64url_v2(&[9_u8; 32]));
        // Changing a signed field invalidates the device signature before the
        // pending/active comparison can even run.
        assert!(matches!(
            check_active_device_activation_v2(&facts, &tampered),
            Err(DeviceIdentityError::SignatureRejected(_))
        ));
    }

    #[test]
    fn re_enrollment_requires_a_new_device_uuid() {
        let user = Uuid::parse_str("11111111-1111-4111-8111-111111111111").expect("user");
        let epoch = Uuid::parse_str("33333333-3333-4333-8333-333333333333").expect("epoch");
        let previous = Uuid::parse_str("22222222-2222-4222-8222-222222222222").expect("device");
        let next = Uuid::parse_str("99999999-9999-4999-8999-999999999999").expect("new device");

        assert_eq!(
            plan_re_enrollment_v2(user, epoch, previous, previous),
            Err(DeviceIdentityError::DeviceUuidReuse)
        );
        let plan = plan_re_enrollment_v2(user, epoch, previous, next).expect("re-enrollment");
        assert_eq!(plan.device_uuid, next);
        assert_eq!(plan.device_key_id, device_key_id_v2(&user, &next, &epoch));
        assert_ne!(
            plan.device_key_id,
            device_key_id_v2(&user, &previous, &epoch)
        );
    }

    #[test]
    fn approve_preimage_pins_the_v2_line() {
        let user = Uuid::parse_str("11111111-1111-4111-8111-111111111111").expect("user");
        let epoch = Uuid::parse_str("33333333-3333-4333-8333-333333333333").expect("epoch");
        let new_device = Uuid::parse_str("99999999-9999-4999-8999-999999999999").expect("device");
        let approver = Uuid::parse_str("22222222-2222-4222-8222-222222222222").expect("approver");
        let new_key = device_key_id_v2(&user, &new_device, &epoch);
        assert_eq!(
            device_approve_preimage_v2(user, epoch, new_device, approver, new_key, "ED", "MLDSA"),
            format!(
                "flora.messaging.device-approve.v2 | {user} | {epoch} | {new_device} | \
                 {approver} | {new_key} | ED | MLDSA"
            )
        );
    }

    // -----------------------------------------------------------------------
    // Account identity binding / rebind (D54)
    // -----------------------------------------------------------------------

    #[test]
    fn account_identity_binding_classifies_bound_first_contact_and_rebind() {
        let known = AccountIdentityPublicV2::from_active_bundle(&published_bundle())
            .expect("verified account identity");
        let other =
            AccountIdentityPublicV2::from_public_keys([9_u8; 32], vec![7_u8; 1952]).expect("other");

        assert_eq!(
            classify_account_identity_binding_v2(&known, None, None),
            IdentityBindingVerdictV2::FirstContact
        );
        let first = identity_verdict_action_v2(IdentityBindingVerdictV2::FirstContact);
        assert!(!first.reject);
        assert!(first.key_change_warning);
        assert!(!first.reset_safety_number);

        assert_eq!(
            classify_account_identity_binding_v2(&known, Some(&known), None),
            IdentityBindingVerdictV2::Bound
        );
        assert_eq!(
            classify_account_identity_binding_v2(&known, Some(&known), Some(&known)),
            IdentityBindingVerdictV2::Bound
        );
        let bound = identity_verdict_action_v2(IdentityBindingVerdictV2::Bound);
        assert!(!bound.reject && !bound.key_change_warning);

        for (cached, registry) in [
            (Some(&other), None),
            (None, Some(&other)),
            (Some(&known), Some(&other)),
        ] {
            assert_eq!(
                classify_account_identity_binding_v2(&known, cached, registry),
                IdentityBindingVerdictV2::Rebind
            );
        }
        let rebind = identity_verdict_action_v2(IdentityBindingVerdictV2::Rebind);
        assert!(rebind.reject);
        assert!(rebind.key_change_warning);
        assert!(rebind.reset_verified_state);
        assert!(rebind.reset_safety_number);
    }

    struct SenderFixture {
        bundle: Value,
        user: Uuid,
        device: Uuid,
        epoch: Uuid,
        signing_ed25519: [u8; 32],
        signing_ml_dsa: Vec<u8>,
    }

    impl SenderFixture {
        fn from_golden() -> Self {
            let golden = envelope_golden();
            let envelope = &golden["message"]["envelope"];
            let signed = &envelope["senderSigningPublicKey"];
            Self {
                bundle: envelope["senderDeviceKeyBundle"].clone(),
                user: uuid(&envelope["senderUserUuid"]),
                device: uuid(&envelope["senderDeviceUuid"]),
                epoch: uuid(&envelope["keyEpochId"]),
                signing_ed25519: decode_base64url_strict_v2(
                    signed["ed25519Base64Url"].as_str().expect("ed25519"),
                )
                .expect("ed25519 bytes")
                .try_into()
                .expect("ed25519 length"),
                signing_ml_dsa: decode_base64url_strict_v2(
                    signed["mlDsa65Base64Url"].as_str().expect("ml dsa"),
                )
                .expect("ml dsa bytes"),
            }
        }

        fn check(
            &self,
            cached: Option<&AccountIdentityPublicV2>,
            registry: Option<&AccountIdentityPublicV2>,
        ) -> Result<SenderBundleVerdictV2, SenderBundleError> {
            check_sender_device_bundle_v2(&SenderBundleCheckV2 {
                bundle: &self.bundle,
                sender_user_uuid: self.user,
                sender_device_uuid: self.device,
                key_epoch_id: self.epoch,
                signing_ed25519_public_key: &self.signing_ed25519,
                signing_ml_dsa_65_public_key: &self.signing_ml_dsa,
                cached_account_identity: cached,
                registry_account_identity: registry,
            })
        }
    }

    #[test]
    fn sender_bundle_identity_rebind_is_rejected() {
        let fixture = SenderFixture::from_golden();
        let known = AccountIdentityPublicV2::from_active_bundle(&published_bundle())
            .expect("verified account identity");

        let verdict = fixture
            .check(None, None)
            .expect("first contact is permitted with a warning");
        assert_eq!(verdict.identity, IdentityBindingVerdictV2::FirstContact);
        assert!(verdict.action.key_change_warning);

        let bound = fixture
            .check(Some(&known), Some(&known))
            .expect("known identity");
        assert_eq!(bound.identity, IdentityBindingVerdictV2::Bound);

        let other =
            AccountIdentityPublicV2::from_public_keys([9_u8; 32], vec![7_u8; 1952]).expect("other");
        assert_eq!(
            fixture.check(Some(&other), None),
            Err(SenderBundleError::IdentityRebind)
        );
        assert_eq!(SenderBundleError::IdentityRebind.code(), "identity_rebind");

        let mut wrong_signing = fixture;
        wrong_signing.signing_ed25519[0] ^= 1;
        assert!(matches!(
            wrong_signing.check(Some(&known), None),
            Err(SenderBundleError::Rejected(_))
        ));

        let mut wrong_user = SenderFixture::from_golden();
        wrong_user.user = Uuid::nil();
        assert!(matches!(
            wrong_user.check(Some(&known), None),
            Err(SenderBundleError::Rejected(_))
        ));
    }

    #[test]
    fn rebind_flow_rejects_the_envelope_and_resets_the_verified_safety_state() {
        let fixture = SenderFixture::from_golden();
        let conversation =
            Uuid::parse_str("44444444-4444-4444-8444-444444444444").expect("conversation");
        let own = SafetyNumberIdentityV2 {
            user_uuid: Uuid::parse_str("55555555-5555-4555-8555-555555555555").expect("own user"),
            key_epoch_id: Uuid::parse_str("66666666-6666-4666-8666-666666666666")
                .expect("own epoch"),
            ed25519_public_key: [1_u8; 32],
            ml_dsa_65_public_key: vec![2_u8; SAFETY_NUMBER_ML_DSA_65_PUBLIC_KEY_BYTES],
        };

        // The verified safety state: the sender identity the user confirmed
        // out of band, and the §9 number derived from it.
        let verified_identity =
            AccountIdentityPublicV2::from_public_keys([9_u8; 32], vec![7_u8; 1952])
                .expect("verified identity");
        let verified_sender = SafetyNumberIdentityV2 {
            user_uuid: fixture.user,
            key_epoch_id: fixture.epoch,
            ed25519_public_key: *verified_identity.ed25519_public_key(),
            ml_dsa_65_public_key: verified_identity.ml_dsa_65_public_key().to_vec(),
        };
        let verified_number =
            safety_number_v2(&conversation, &own, &verified_sender).expect("verified number");
        let mut safety_verified = true;
        let mut safety_key_changed = false;

        // The envelope's sender bundle carries another account identity for the
        // same (senderUserUuid, keyEpochId): a §6.5 identity rebind (D54).
        let bundle_identity = AccountIdentityPublicV2::from_active_bundle(&fixture.bundle)
            .expect("verified bundle identity");
        let verdict =
            classify_account_identity_binding_v2(&bundle_identity, Some(&verified_identity), None);
        assert_eq!(verdict, IdentityBindingVerdictV2::Rebind);
        assert_eq!(
            fixture.check(Some(&verified_identity), None),
            Err(SenderBundleError::IdentityRebind)
        );
        assert_eq!(SenderBundleError::IdentityRebind.code(), "identity_rebind");

        // The typed verdict drives the surface: reject, key-change warning and
        // a verified/safety reset.
        let action = identity_verdict_action_v2(verdict);
        assert!(action.reject);
        safety_key_changed |= action.key_change_warning;
        safety_verified &= !action.reset_verified_state;

        // The number the user verified no longer matches the bundle identity.
        let current_sender = SafetyNumberIdentityV2 {
            user_uuid: fixture.user,
            key_epoch_id: fixture.epoch,
            ed25519_public_key: *bundle_identity.ed25519_public_key(),
            ml_dsa_65_public_key: bundle_identity.ml_dsa_65_public_key().to_vec(),
        };
        let current_number =
            safety_number_v2(&conversation, &own, &current_sender).expect("current number");
        assert!(!verified_number.matches(current_number.as_str()));

        assert!(!safety_verified);
        assert!(safety_key_changed);
    }

    // -----------------------------------------------------------------------
    // Client verify order (§6.4/§6.5, FCS2-6-B)
    // -----------------------------------------------------------------------

    fn golden_envelope_value() -> Value {
        envelope_golden()["message"]["envelope"].clone()
    }

    fn golden_wire() -> String {
        envelope_golden()["message"]["wire"]
            .as_str()
            .expect("golden wire")
            .to_string()
    }

    /// The handshake-carrying recipient of the golden envelope: own entry,
    /// `sessionId` and the one-time pre-key the sender selected.
    fn golden_handshake_recipient() -> (OwnEnvelopeRecipientV2, String, String) {
        let golden = envelope_golden();
        let entry = &golden["message"]["envelope"]["recipients"][1];
        let own = OwnEnvelopeRecipientV2 {
            user_uuid: uuid(&entry["userUuid"]),
            device_uuid: uuid(&entry["deviceUuid"]),
            device_key_id: uuid(&entry["recipientDeviceKeyId"]),
        };
        let session_id = entry["ratchetHeader"]["sessionIdBase64Url"]
            .as_str()
            .expect("golden session id")
            .to_string();
        let one_time_pre_key_id = entry["handshake"]["recipientOneTimePreKeyId"]
            .as_str()
            .expect("golden one-time pre-key id")
            .to_string();
        (own, session_id, one_time_pre_key_id)
    }

    fn golden_handshake_message_key() -> MessageKey {
        let golden = envelope_golden();
        let message_key_hex = golden["message"]["recipients"][1]["messageKeyHex"]
            .as_str()
            .expect("golden message key");
        MessageKey::from_bytes(
            hex::decode(message_key_hex)
                .expect("message key hex")
                .try_into()
                .expect("message key length"),
        )
    }

    /// Test-local host that mirrors the documented client order with the live
    /// production entry points: the sender verify yields the only token the
    /// unwrap accepts, so a rejected wire cannot reach the responder KEM or the
    /// body unwrap. The counters live here because the crate exposes no host
    /// trait.
    #[derive(Default)]
    struct CountingInboundHost {
        unwrap_attempts: usize,
        decapsulation_attempts: usize,
        consumed_pre_keys: ConsumedPreKeyRetentionV2,
    }

    impl CountingInboundHost {
        fn new() -> Self {
            Self::default()
        }

        fn receive(
            &mut self,
            wire: &str,
            own: &OwnEnvelopeRecipientV2,
            message_key: &MessageKey,
        ) -> Result<OpenedDmEnvelopeV2, EnvelopeError> {
            let verified = verify_dm_envelope_v2(wire)?;
            let recipient = recipient_entry_for_device_v2(verified.envelope(), own)?.clone();
            if recipient.handshake.is_some() {
                self.decapsulation_attempts += 1;
            }
            self.unwrap_attempts += 1;
            let opened =
                open_verified_dm_envelope_with_message_key_v2(&verified, own, message_key)?;
            if let Some(handshake) = &recipient.handshake
                && let Some(pre_key_id) = handshake.recipient_one_time_pre_key_id
            {
                self.consumed_pre_keys
                    .note_referencing_message(
                        &pre_key_id.to_string(),
                        verified.envelope().sender_device_uuid,
                        &recipient.ratchet_header.session_id_base64_url,
                    )
                    .expect("first reference to a consumed one-time pre-key");
            }
            Ok(opened)
        }
    }

    #[test]
    fn invalid_sender_signature_is_rejected_before_unwrap_and_consumes_no_opk() {
        let (own, session_id, one_time_pre_key_id) = golden_handshake_recipient();
        let message_key = golden_handshake_message_key();
        let mut host = CountingInboundHost::new();

        // Both hybrid halves are covered: the Ed25519 half complements the
        // ML-DSA-65 tamper exercised by the envelope module tests.
        let envelope = golden_envelope_value();
        for field in ["ed25519Base64Url", "mlDsa65Base64Url"] {
            let mut tampered = envelope.clone();
            let signature = tampered["senderSignature"][field]
                .as_str()
                .expect("signature half")
                .to_string();
            let first = if signature.starts_with('A') { "B" } else { "A" };
            tampered["senderSignature"][field] = json!(format!("{first}{}", &signature[1..]));
            let wire = encode_fscp2_wire_v2(&tampered).expect("tampered wire");

            let error = host
                .receive(&wire, &own, &message_key)
                .expect_err("a tampered hybrid signature must be rejected");
            assert!(
                matches!(
                    &error,
                    EnvelopeError::Core(EnvelopeErrorV2::SignatureRejected(_))
                ),
                "{field}: expected SignatureRejected, got {error:?}"
            );
            assert_eq!(error.code(), "envelope_rejected", "{field}");
            assert_eq!(host.unwrap_attempts, 0, "{field}: no unwrap before verify");
            assert_eq!(
                host.decapsulation_attempts, 0,
                "{field}: no KEM decapsulation before verify"
            );
            assert!(
                host.consumed_pre_keys.retained_pre_key_ids().is_empty(),
                "{field}: a rejected wire consumes no one-time pre-key"
            );
            assert_eq!(
                host.consumed_pre_keys
                    .undecrypted_references(&one_time_pre_key_id),
                0,
                "{field}: the one-time pre-key counters stay unchanged"
            );
        }

        // Control: the same host opens the untampered golden wire, so the zero
        // counters above are not vacuous.
        host.receive(&golden_wire(), &own, &message_key)
            .expect("golden wire opens");
        assert_eq!(host.unwrap_attempts, 1);
        assert_eq!(host.decapsulation_attempts, 1);
        assert_eq!(
            host.consumed_pre_keys
                .undecrypted_references(&one_time_pre_key_id),
            1
        );
        assert_eq!(
            host.consumed_pre_keys
                .owning_handshake(&one_time_pre_key_id),
            Some((
                Uuid::parse_str("22222222-2222-4222-8222-222222222222").expect("sender device"),
                session_id.as_str(),
            ))
        );
    }

    #[test]
    fn bundle_identity_mismatch_is_rejected_before_unwrap() {
        let (own, _, one_time_pre_key_id) = golden_handshake_recipient();
        let message_key = golden_handshake_message_key();
        let mut host = CountingInboundHost::new();

        // The tampered field also breaks the signature preimage, yet the bundle
        // identity check reports first: a signature error here would mean the
        // §6.4 bundle-before-signature order was lost.
        for (field, foreign) in [
            ("senderUserUuid", "99999999-9999-4999-8999-999999999999"),
            ("senderDeviceUuid", "88888888-8888-4888-8888-888888888888"),
            ("keyEpochId", "cccccccc-cccc-4ccc-8ccc-cccccccccccc"),
        ] {
            let mut tampered = golden_envelope_value();
            tampered[field] = json!(foreign);
            let wire = encode_fscp2_wire_v2(&tampered).expect("tampered wire");

            let error = host
                .receive(&wire, &own, &message_key)
                .expect_err("a foreign sender identity must be rejected");
            assert_eq!(
                error,
                EnvelopeError::Core(EnvelopeErrorV2::Malformed(
                    "senderDeviceKeyBundle identity differs from the envelope"
                )),
                "{field}: the bundle identity check must run before the signature"
            );
            assert_eq!(host.unwrap_attempts, 0, "{field}: no unwrap");
            assert_eq!(
                host.decapsulation_attempts, 0,
                "{field}: no KEM decapsulation"
            );
            assert!(
                host.consumed_pre_keys.retained_pre_key_ids().is_empty(),
                "{field}: no one-time pre-key is consumed"
            );
            assert_eq!(
                host.consumed_pre_keys
                    .undecrypted_references(&one_time_pre_key_id),
                0
            );
        }
    }

    // -----------------------------------------------------------------------
    // Pre-key lease (§3.3, D43/D55/D63)
    // -----------------------------------------------------------------------

    fn lease_expectation() -> LeaseBundleExpectationV2 {
        let bundle = published_bundle();
        LeaseBundleExpectationV2 {
            recipient_user_uuid: uuid(&bundle["userUuid"]),
            recipient_device_uuid: uuid(&bundle["deviceUuid"]),
            requested_device_key_id: uuid(&bundle["deviceKeyId"]),
            sender_device_uuid: sender_device_uuid(),
            now_unix_seconds: 1_700_000_000,
        }
    }

    fn lease_descriptor(pre_key_id: &str, reserved_by: Uuid, expires_at: &str) -> Value {
        json!({
            "leaseId": "88888888-8888-4888-8888-888888888888",
            "reservedByDeviceUuid": reserved_by.to_string(),
            "expiresAt": expires_at,
            "preKeyId": pre_key_id,
        })
    }

    #[test]
    fn lease_bundle_and_opk_inclusion_verify() {
        let bundle = published_bundle();
        let known = AccountIdentityPublicV2::from_active_bundle(&bundle).expect("identity");
        let lease = lease_descriptor(
            "66666666-6666-4666-8666-666666666666",
            sender_device_uuid(),
            "2026-12-01T00:00:00.000Z",
        );
        let verified = verify_prekey_lease_v2(&bundle, &lease, &lease_expectation(), Some(&known))
            .expect("lease verifies");
        assert_eq!(
            verified.pre_key_id_string(),
            "66666666-6666-4666-8666-666666666666"
        );
        assert!(verified.expires_at_unix_millis() > 0);
        assert_eq!(
            verified.lease_id(),
            Uuid::parse_str("88888888-8888-4888-8888-888888888888").expect("lease id")
        );

        let other =
            AccountIdentityPublicV2::from_public_keys([9_u8; 32], vec![7_u8; 1952]).expect("other");
        assert_eq!(
            verify_prekey_lease_v2(&bundle, &lease, &lease_expectation(), Some(&other)).err(),
            Some(PreKeyLeaseError::IdentityRebind)
        );
    }

    #[test]
    fn lease_expiry_owner_and_inclusion_negatives() {
        let bundle = published_bundle();
        let expectation = lease_expectation();
        let pre_key_id = "66666666-6666-4666-8666-666666666666";

        let expired =
            lease_descriptor(pre_key_id, sender_device_uuid(), "2026-12-01T00:00:00.000Z");
        let mut past = expectation;
        past.now_unix_seconds = 1_900_000_000;
        assert_eq!(
            verify_prekey_lease_v2(&bundle, &expired, &past, None).err(),
            Some(PreKeyLeaseError::LeaseExpired)
        );
        assert_eq!(
            PreKeyLeaseError::LeaseExpired.code(),
            "prekey_lease_expired"
        );

        let wrong_owner = lease_descriptor(pre_key_id, Uuid::nil(), "2026-12-01T00:00:00.000Z");
        assert_eq!(
            verify_prekey_lease_v2(&bundle, &wrong_owner, &expectation, None).err(),
            Some(PreKeyLeaseError::LeaseOwnerMismatch)
        );

        let foreign_pre_key = lease_descriptor(
            "00000000-0000-4000-8000-000000000000",
            sender_device_uuid(),
            "2026-12-01T00:00:00.000Z",
        );
        assert_eq!(
            verify_prekey_lease_v2(&bundle, &foreign_pre_key, &expectation, None).err(),
            Some(PreKeyLeaseError::PreKeyNotInSignedBundle)
        );

        let valid = lease_descriptor(pre_key_id, sender_device_uuid(), "2026-12-01T00:00:00.000Z");
        let mut wrong_key_id = expectation;
        wrong_key_id.requested_device_key_id = Uuid::nil();
        assert_eq!(
            verify_prekey_lease_v2(&bundle, &valid, &wrong_key_id, None).err(),
            Some(PreKeyLeaseError::DeviceKeyIdMismatch)
        );
        let mut wrong_user = expectation;
        wrong_user.recipient_user_uuid = Uuid::nil();
        assert_eq!(
            verify_prekey_lease_v2(&bundle, &valid, &wrong_user, None).err(),
            Some(PreKeyLeaseError::UserMismatch)
        );
        let mut wrong_device = expectation;
        wrong_device.recipient_device_uuid = Uuid::nil();
        assert_eq!(
            verify_prekey_lease_v2(&bundle, &valid, &wrong_device, None).err(),
            Some(PreKeyLeaseError::DeviceMismatch)
        );

        let bad_date = lease_descriptor(pre_key_id, sender_device_uuid(), "2026-12-01T00:00:00Z");
        assert_eq!(
            verify_prekey_lease_v2(&bundle, &bad_date, &expectation, None).err(),
            Some(PreKeyLeaseError::Malformed("expiresAt"))
        );
    }

    /// Test-local sender that keeps the lease token as the only way to reach
    /// Encaps: the real PQXDH initiator derivation runs only after
    /// [`verify_prekey_lease_v2`] accepted the bundle, owner, expiry and the
    /// signed one-time pre-key.
    struct LeaseSenderFake {
        available_one_time_pre_keys: BTreeSet<String>,
        encapsulation_attempts: usize,
        consumed_one_time_pre_keys: Vec<String>,
    }

    impl LeaseSenderFake {
        fn new(one_time_pre_key_id: &str) -> Self {
            Self {
                available_one_time_pre_keys: BTreeSet::from([one_time_pre_key_id.to_string()]),
                encapsulation_attempts: 0,
                consumed_one_time_pre_keys: Vec::new(),
            }
        }

        fn send_with_lease(
            &mut self,
            bundle: &Value,
            lease: &Value,
            expectation: &LeaseBundleExpectationV2,
        ) -> Result<VerifiedPreKeyLeaseV2, PreKeyLeaseError> {
            let verified = verify_prekey_lease_v2(bundle, lease, expectation, None)?;
            let pre_key_id = verified.pre_key_id_string();
            assert!(
                self.available_one_time_pre_keys.contains(&pre_key_id),
                "encapsulation targets an available one-time pre-key"
            );
            self.encapsulation_attempts += 1;
            let material = verified
                .bundle()
                .pqxdh_public_material(Some(&pre_key_id))
                .expect("the leased pre-key is inside the signed bundle");
            derive_pqxdh_initiator(&PqxdhInitiatorInput {
                sender_user_uuid: Uuid::parse_str("99999999-9999-4999-8999-999999999999")
                    .expect("sender user"),
                sender_device_uuid: expectation.sender_device_uuid,
                sender_key_epoch_id: Uuid::parse_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa")
                    .expect("sender epoch"),
                recipient_user_uuid: expectation.recipient_user_uuid,
                recipient_device_uuid: expectation.recipient_device_uuid,
                recipient_key_epoch_id: verified.bundle().key_epoch_id(),
                initiator_identity_dh_secret_key: &X25519SecretKey::from_bytes([2_u8; 32]),
                initiator_ephemeral_dh_secret_key: &X25519SecretKey::from_bytes([3_u8; 32]),
                recipient: &material,
                ml_kem_encapsulation_random: [4_u8; 32],
            })
            .expect("encapsulation");
            assert!(
                self.available_one_time_pre_keys.remove(&pre_key_id),
                "a successful Encaps consumes the one-time pre-key"
            );
            self.consumed_one_time_pre_keys.push(pre_key_id);
            Ok(verified)
        }
    }

    #[test]
    fn foreign_lease_aborts_before_encapsulation_and_consumes_no_opk() {
        let bundle = published_bundle();
        let pre_key_id = "66666666-6666-4666-8666-666666666666";
        let lease = lease_descriptor(pre_key_id, sender_device_uuid(), "2026-12-01T00:00:00.000Z");
        let expectation = lease_expectation();

        // Control: the matching lease reaches the real Encaps and consumes the
        // leased one-time pre-key, so the zero counters below are not vacuous.
        let mut sender = LeaseSenderFake::new(pre_key_id);
        let verified = sender
            .send_with_lease(&bundle, &lease, &expectation)
            .expect("a matching lease encapsulates");
        assert_eq!(verified.pre_key_id_string(), pre_key_id);
        assert_eq!(sender.encapsulation_attempts, 1);
        assert_eq!(
            sender.consumed_one_time_pre_keys,
            vec![pre_key_id.to_string()]
        );
        assert!(sender.available_one_time_pre_keys.is_empty());

        let mut foreign_owner = lease.clone();
        foreign_owner["reservedByDeviceUuid"] = json!(Uuid::nil().to_string());
        let mut foreign_device = expectation;
        foreign_device.recipient_device_uuid = Uuid::nil();
        let mut foreign_user = expectation;
        foreign_user.recipient_user_uuid = Uuid::nil();
        let mut foreign_device_key = expectation;
        foreign_device_key.requested_device_key_id = Uuid::nil();

        for (case, expectation, lease, expected) in [
            (
                "lease reserved by a foreign device",
                expectation,
                foreign_owner,
                PreKeyLeaseError::LeaseOwnerMismatch,
            ),
            (
                "bundle of a foreign device",
                foreign_device,
                lease.clone(),
                PreKeyLeaseError::DeviceMismatch,
            ),
            (
                "bundle of a foreign user",
                foreign_user,
                lease.clone(),
                PreKeyLeaseError::UserMismatch,
            ),
            (
                "bundle with a foreign deviceKeyId",
                foreign_device_key,
                lease.clone(),
                PreKeyLeaseError::DeviceKeyIdMismatch,
            ),
        ] {
            let mut sender = LeaseSenderFake::new(pre_key_id);
            let error = sender
                .send_with_lease(&bundle, &lease, &expectation)
                .expect_err("a foreign lease must abort the send");
            assert_eq!(error, expected, "{case}");
            assert_eq!(sender.encapsulation_attempts, 0, "{case}: no Encaps");
            assert!(
                sender.consumed_one_time_pre_keys.is_empty(),
                "{case}: no one-time pre-key is consumed"
            );
            assert_eq!(
                sender.available_one_time_pre_keys,
                BTreeSet::from([pre_key_id.to_string()]),
                "{case}: the one-time pre-key stays available"
            );
        }
    }

    #[test]
    fn lease_request_json_uses_the_exact_field_names() {
        let request = PreKeyLeaseRequestV2 {
            recipient_user_uuid: Uuid::parse_str("11111111-1111-4111-8111-111111111111")
                .expect("user"),
            recipient_device_uuid: Uuid::parse_str("55555555-5555-4555-8555-555555555555")
                .expect("device"),
            recipient_device_key_id: Uuid::parse_str("b5b3fc4c-777e-524f-82cc-2af778a417a4")
                .expect("device key"),
            idempotency_key: Uuid::parse_str("88888888-8888-4888-8888-888888888888")
                .expect("idempotency"),
        };
        assert_eq!(
            request.to_json_value(),
            json!({
                "recipientUserUuid": "11111111-1111-4111-8111-111111111111",
                "recipientDeviceUuid": "55555555-5555-4555-8555-555555555555",
                "recipientDeviceKeyId": "b5b3fc4c-777e-524f-82cc-2af778a417a4",
                "idempotencyKey": "88888888-8888-4888-8888-888888888888",
            })
        );
    }

    #[test]
    fn lease_failure_releases_with_a_new_message_uuid_or_falls_back() {
        let fresh = Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-23456789abcd").expect("uuid");
        assert_eq!(
            lease_failure_recovery_v2(LeaseFailureV2::Expired, true, false, fresh),
            LeaseRecoveryV2::ReLease {
                message_uuid: fresh
            }
        );
        assert_eq!(
            lease_failure_recovery_v2(LeaseFailureV2::Expired, true, true, fresh),
            LeaseRecoveryV2::SignedPreKeyFallback {
                message_uuid: fresh,
                key_change_warning: true,
                residual_risk_recorded: true,
            }
        );
        assert_eq!(
            lease_failure_recovery_v2(LeaseFailureV2::NoPreKeyAvailable, false, false, fresh),
            LeaseRecoveryV2::SignedPreKeyFallback {
                message_uuid: fresh,
                key_change_warning: true,
                residual_risk_recorded: true,
            }
        );
        assert!(matches!(
            lease_failure_recovery_v2(LeaseFailureV2::RateLimited, true, true, fresh),
            LeaseRecoveryV2::SignedPreKeyFallback { .. }
        ));
    }

    // -----------------------------------------------------------------------
    // Private-half retention (§3.3)
    // -----------------------------------------------------------------------

    #[test]
    fn signed_pre_key_is_retained_for_the_whole_epoch() {
        let epoch = Uuid::parse_str("33333333-3333-4333-8333-333333333333").expect("epoch");
        let next_epoch = Uuid::parse_str("44444444-4444-4444-8444-444444444444").expect("epoch");
        let signed = Uuid::parse_str("55555555-5555-4555-8555-555555555555").expect("spk");
        let other = Uuid::parse_str("66666666-6666-4666-8666-666666666666").expect("spk");

        let mut retention = SignedPreKeyRetentionV2::new();
        retention.note_published(epoch, signed).expect("publish");
        retention.note_published(epoch, signed).expect("idempotent");
        assert_eq!(retention.signed_pre_key_id(epoch), Some(signed));
        assert!(!retention.may_delete_private_half(epoch, signed));
        assert_eq!(
            retention.note_published(epoch, other),
            Err(PreKeyRetentionError::SignedPreKeyChangedWithinEpoch)
        );

        retention.note_epoch_retired(epoch);
        assert!(retention.may_delete_private_half(epoch, signed));
        assert!(!retention.may_delete_private_half(epoch, other));
        assert!(!retention.may_delete_private_half(next_epoch, signed));
    }

    #[test]
    fn consumed_opk_allows_only_same_session_re_reference() {
        let device = sender_device_uuid();
        let session = "b3BzZXNzaW9uLWlkLXN0cmluZy0zMi1ieXRlcy0";
        let pre_key = "66666666-6666-4666-8666-666666666666";

        let mut retention = ConsumedPreKeyRetentionV2::new();
        // A consumed OPK with no stored referencing message is retained.
        assert!(!retention.may_delete_private_half(pre_key));

        retention
            .note_referencing_message(pre_key, device, session)
            .expect("first reference");
        retention
            .note_referencing_message(pre_key, device, session)
            .expect("duplicate handshake in the same session");
        assert_eq!(retention.undecrypted_references(pre_key), 2);
        assert_eq!(retention.owning_handshake(pre_key), Some((device, session)));
        assert_eq!(
            retention.note_referencing_message(pre_key, device, "b3RoZXItc2Vzc2lvbg"),
            Err(PreKeyRetentionError::ForeignSessionReuse)
        );
        assert_eq!(
            retention.note_referencing_message(pre_key, Uuid::nil(), session),
            Err(PreKeyRetentionError::ForeignSessionReuse)
        );

        retention.note_message_decrypted(pre_key);
        assert!(!retention.may_delete_private_half(pre_key));
        retention.note_message_decrypted(pre_key);
        assert!(retention.may_delete_private_half(pre_key));

        // A second OPK is released only by explicit user history deletion.
        let other = "77777777-7777-4777-8777-777777777777";
        retention
            .note_referencing_message(other, device, session)
            .expect("reference");
        assert!(!retention.may_delete_private_half(other));
        retention.release_for_user_history_delete(other);
        assert!(retention.may_delete_private_half(other));
        assert_eq!(retention.retained_pre_key_ids().len(), 2);
    }

    #[test]
    fn reserved_opk_needs_confirmed_discarded_before_deletion() {
        let pre_key = "66666666-6666-4666-8666-666666666666";
        let mut reserved = ReservedPreKeyPrivateHalfV2::new(pre_key);
        assert!(!reserved.may_delete());
        reserved.note_lease_expired();
        assert!(
            !reserved.may_delete(),
            "lease TTL expiry alone never authorizes deletion"
        );
        reserved.note_discarded_confirmed();
        assert!(reserved.may_delete());
        assert_eq!(reserved.pre_key_id(), pre_key);
    }

    // -----------------------------------------------------------------------
    // Directed sessions (D31/D36)
    // -----------------------------------------------------------------------

    fn initiator_session(session_id: &str) -> FscpV2SessionState {
        FscpV2SessionState::initiator(
            PqxdhSessionContext::new(
                session_id.to_string(),
                sender_device_uuid(),
                Uuid::parse_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").expect("epoch"),
                Uuid::parse_str("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb").expect("epoch"),
            ),
            RootKey::from_bytes([1_u8; 32]),
            X25519Keypair::from_secret(X25519SecretKey::from_bytes([2_u8; 32])),
            X25519PublicKey::from_bytes([3_u8; 32]),
        )
        .expect("initiator session")
    }

    fn responder_session(session_id: &str) -> FscpV2SessionState {
        FscpV2SessionState::responder(
            PqxdhSessionContext::new(
                session_id.to_string(),
                Uuid::parse_str("44444444-4444-4444-8444-444444444444").expect("peer device"),
                Uuid::parse_str("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb").expect("epoch"),
                Uuid::parse_str("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa").expect("epoch"),
            ),
            RootKey::from_bytes([4_u8; 32]),
            &X25519SecretKey::from_bytes([5_u8; 32]),
            X25519PublicKey::from_bytes([6_u8; 32]),
        )
        .expect("responder session")
    }

    #[test]
    fn peer_sessions_prefer_the_smallest_ready_session_id() {
        let low = "AAAA-first";
        let high = "BBBB-second";
        let mut sessions = FscpV2PeerSessions::new();
        assert!(sessions.is_empty());
        assert_eq!(sessions.preferred_outgoing_session_id(), None);

        assert!(sessions.insert(responder_session(high)));
        assert!(
            !sessions.insert(responder_session(high)),
            "duplicate handshake"
        );
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions.preferred_outgoing_session_id(), Some(high));

        assert!(sessions.insert(initiator_session(low)));
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions.preferred_outgoing_session_id(), Some(low));
        assert_eq!(sessions.own_initiated_session_id(), Some(low));
        assert_eq!(
            sessions.session_ids_by_initiator(sender_device_uuid()),
            vec![low]
        );

        for _ in 0..3 {
            sessions
                .get_mut(low)
                .expect("session")
                .note_key_mismatch_suspect();
        }
        assert!(!sessions.get(low).expect("session").can_send());
        assert_eq!(sessions.preferred_outgoing_session_id(), Some(high));

        sessions.remove(high);
        assert_eq!(sessions.preferred_outgoing_session_id(), None);
    }

    #[test]
    fn own_initiated_session_skips_a_compromised_smaller_session() {
        let compromised = "AAAA-compromised";
        let sendable = "CCCC-sendable";
        let mut sessions = FscpV2PeerSessions::new();
        assert!(sessions.insert(initiator_session(compromised)));
        assert!(sessions.insert(initiator_session(sendable)));
        assert_eq!(sessions.own_initiated_session_id(), Some(compromised));

        for _ in 0..3 {
            sessions
                .get_mut(compromised)
                .expect("session")
                .note_key_mismatch_suspect();
        }
        assert!(!sessions.get(compromised).expect("session").can_send());
        assert_eq!(sessions.own_initiated_session_id(), Some(sendable));
        assert_eq!(sessions.preferred_outgoing_session_id(), Some(sendable));

        for _ in 0..3 {
            sessions
                .get_mut(sendable)
                .expect("session")
                .note_key_mismatch_suspect();
        }
        assert_eq!(sessions.own_initiated_session_id(), None);
        assert_eq!(sessions.preferred_outgoing_session_id(), None);
    }

    // -----------------------------------------------------------------------
    // Replay gate (D37)
    // -----------------------------------------------------------------------

    fn golden_inbound() -> (
        String,
        OwnEnvelopeRecipientV2,
        crate::v2::replay::InboundReplayKeysV2,
        crate::v2::replay::StoredInboundResultV2,
    ) {
        let golden = envelope_golden();
        let wire = golden["message"]["wire"]
            .as_str()
            .expect("wire")
            .to_string();
        let entry = &golden["message"]["envelope"]["recipients"][0];
        let own = OwnEnvelopeRecipientV2 {
            user_uuid: uuid(&entry["userUuid"]),
            device_uuid: uuid(&entry["deviceUuid"]),
            device_key_id: uuid(&entry["recipientDeviceKeyId"]),
        };
        let envelope = parse_fscp2_wire_v2(&wire).expect("golden wire parses");
        let recipient = recipient_entry_for_device_v2(&envelope, &own)
            .expect("own recipient")
            .clone();
        let keys = inbound_replay_keys_v2(&wire, &own).expect("replay keys");
        let stored = stored_inbound_result_v2(
            &envelope,
            &recipient,
            "cGFkZGVk",
            r#"{"type":"blocks","version":2}"#,
            1_700_000_000,
        )
        .expect("stored result");
        (wire, own, keys, stored)
    }

    #[test]
    fn inbound_probe_reads_both_replay_keys() {
        let (wire, own, keys, stored) = golden_inbound();
        let envelope = parse_fscp2_wire_v2(&wire).expect("wire");
        let recipient = recipient_entry_for_device_v2(&envelope, &own).expect("recipient");
        assert_eq!(keys.message.sender_device_uuid, envelope.sender_device_uuid);
        assert_eq!(keys.message.message_uuid, envelope.message_uuid);
        assert_eq!(
            keys.position.session_id,
            recipient.ratchet_header.session_id_base64_url
        );
        assert_eq!(keys.position.n, recipient.ratchet_header.n);
        assert_eq!(stored.keys, keys);
    }

    #[test]
    fn stored_exact_replay_bypasses_every_sender_credential_check() {
        let (_, _, keys, stored) = golden_inbound();
        for status in [
            SenderDeviceStatusV2::Revoked,
            SenderDeviceStatusV2::Pending,
            SenderDeviceStatusV2::Unknown,
        ] {
            let verdict = classify_inbound_replay_v2(keys.clone(), Some(stored.clone()), true)
                .expect("exact replay");
            assert!(verdict.is_duplicate());
            assert!(matches!(
                verdict,
                InboundReplayVerdictV2::ExactStoredReplay { .. }
            ));

            let emit = replay_emit_v2(&verdict);
            assert!(emit.drop_before_unwrap);
            assert!(!emit.increment_key_mismatch_suspect);
            assert!(!emit.mark_compromised_local);
            assert!(!emit.key_change_warning);

            let checks = inbound_credential_checks_v2(&verdict);
            assert!(!checks.verify_sender_signature);
            assert!(!checks.check_sender_device_status);
            assert!(!checks.check_sender_epoch_current);
            assert!(!checks.check_retained_bundle_revision);
            assert!(!checks.check_created_at_freshness);

            let gated = inbound_gate_from_verdict_v2(
                verdict,
                &SenderInboundStateV2 {
                    status,
                    epoch_current: false,
                    bundle_revision_retained: false,
                },
            )
            .expect("stored replay survives revoked/pending device, rotation and eviction");
            match gated {
                InboundReplayVerdictV2::ExactStoredReplay { stored: got, .. } => {
                    assert_eq!(got, stored);
                }
                other => panic!("expected stored replay, got {other:?}"),
            }
        }
    }

    #[test]
    fn fscp_v2_replay_duplicate_no_compromise_survives_three_exact_replays() {
        let (wire, own, keys, stored) = golden_inbound();
        // The seam is pure classification: `classify_inbound_replay_v2` takes the
        // store snapshot by value and exposes no store or counter handle, so the
        // no-mutation check below is data-level: the stored result and both
        // replay keys must stay byte-equal to these pre-replay snapshots.
        let stored_bytes = serde_json::to_vec(&stored).expect("stored result serializes");
        let keys_bytes = serde_json::to_vec(&keys).expect("replay keys serialize");

        for replay_index in 1..=3 {
            let wire_keys = inbound_replay_keys_v2(&wire, &own).unwrap_or_else(|error| {
                panic!("replay {replay_index}: the stored wire must stay readable: {error:?}")
            });
            assert_eq!(
                wire_keys, keys,
                "replay {replay_index}: the wire must keep both replay keys"
            );

            let verdict = match classify_inbound_replay_v2(wire_keys, Some(stored.clone()), true) {
                Ok(verdict) => verdict,
                Err(error) => panic!(
                    "replay {replay_index}: expected the stored exact replay, \
                     got rejection {error:?}"
                ),
            };
            assert!(verdict.is_duplicate(), "replay {replay_index}: duplicate");
            let (got_keys, got_stored) = match &verdict {
                InboundReplayVerdictV2::ExactStoredReplay { keys, stored } => {
                    (keys.clone(), stored.clone())
                }
                other => panic!("replay {replay_index}: expected ExactStoredReplay, got {other:?}"),
            };

            // The stored payload is returned byte-identically, never re-derived.
            assert_eq!(got_stored, stored, "replay {replay_index}: stored result");
            assert_eq!(
                got_stored.padded_plaintext, stored.padded_plaintext,
                "replay {replay_index}: padded plaintext changed"
            );
            assert_eq!(
                got_stored.plaintext_json, stored.plaintext_json,
                "replay {replay_index}: plaintext JSON changed"
            );
            assert_eq!(
                got_stored.keys, stored.keys,
                "replay {replay_index}: stored keys changed"
            );
            assert_eq!(
                serde_json::to_vec(&got_stored).expect("verdict stored result serializes"),
                stored_bytes,
                "replay {replay_index}: the stored result is not byte-identical"
            );
            assert_eq!(
                got_keys, keys,
                "replay {replay_index}: the verdict keys changed"
            );
            assert_eq!(
                serde_json::to_vec(&got_keys).expect("verdict keys serialize"),
                keys_bytes,
                "replay {replay_index}: the verdict keys are not byte-identical"
            );

            let emit = replay_emit_v2(&verdict);
            assert!(
                emit.drop_before_unwrap,
                "replay {replay_index}: duplicates drop before unwrap"
            );
            assert!(
                !emit.increment_key_mismatch_suspect,
                "replay {replay_index}: a duplicate must not increment key_mismatch_suspect"
            );
            assert!(
                !emit.mark_compromised_local,
                "replay {replay_index}: a duplicate must not mark the session compromised"
            );
            assert!(
                !emit.key_change_warning,
                "replay {replay_index}: a duplicate must not raise a key-change warning"
            );
        }

        // Positive control: an unseen message UUID at an unseen ratchet position
        // classifies as Fresh even with the store snapshot present, so the three
        // stored replays above are store hits, not vacuous key-shape matches.
        let mut fresh_keys = keys.clone();
        fresh_keys.message.message_uuid =
            Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-000000000000").expect("fresh message uuid");
        fresh_keys.position.n += 1;
        assert_ne!(fresh_keys.message, keys.message);
        assert_ne!(fresh_keys.position, keys.position);
        let fresh =
            match classify_inbound_replay_v2(fresh_keys.clone(), Some(stored.clone()), false) {
                Ok(verdict) => verdict,
                Err(error) => panic!("fresh control: expected Fresh, got {error:?}"),
            };
        assert!(!fresh.is_duplicate(), "fresh control: not a duplicate");
        match &fresh {
            InboundReplayVerdictV2::Fresh {
                keys: fresh_verdict_keys,
            } => {
                assert_eq!(fresh_verdict_keys, &fresh_keys, "fresh control: keys");
            }
            other => panic!("fresh control: expected Fresh, got {other:?}"),
        }
        assert!(
            !replay_emit_v2(&fresh).drop_before_unwrap,
            "fresh control: a fresh wire proceeds to unwrap"
        );
    }

    #[test]
    fn message_uuid_conflict_and_position_only_duplicate() {
        let (_, _, keys, stored) = golden_inbound();

        let mut conflicting = stored.clone();
        conflicting.keys.position.n += 1;
        assert_eq!(
            classify_inbound_replay_v2(keys.clone(), Some(conflicting), false),
            Err(InboundReplayRejectionV2::MessageUuidConflict)
        );

        let duplicate =
            classify_inbound_replay_v2(keys.clone(), None, true).expect("position duplicate");
        assert!(matches!(
            duplicate,
            InboundReplayVerdictV2::DuplicateWithoutStoredResult { .. }
        ));
        assert!(replay_emit_v2(&duplicate).drop_before_unwrap);
        let gated = inbound_gate_from_verdict_v2(
            duplicate,
            &SenderInboundStateV2 {
                status: SenderDeviceStatusV2::Revoked,
                epoch_current: false,
                bundle_revision_retained: false,
            },
        )
        .expect("position duplicates are dropped without credential checks");
        assert!(gated.is_duplicate());
    }

    #[test]
    fn fresh_message_requires_an_active_current_sender() {
        let (_, _, keys, _) = golden_inbound();
        let active = SenderInboundStateV2 {
            status: SenderDeviceStatusV2::Active,
            epoch_current: true,
            bundle_revision_retained: true,
        };
        let fresh = classify_inbound_replay_v2(keys.clone(), None, false).expect("fresh");
        assert!(matches!(fresh, InboundReplayVerdictV2::Fresh { .. }));
        let checks = inbound_credential_checks_v2(&fresh);
        assert!(checks.verify_sender_signature);
        assert!(checks.check_sender_device_status);
        assert!(checks.check_sender_epoch_current);
        assert!(checks.check_retained_bundle_revision);
        assert!(checks.check_created_at_freshness);
        inbound_gate_from_verdict_v2(fresh, &active).expect("active sender");

        for (sender, expected) in [
            (
                SenderInboundStateV2 {
                    status: SenderDeviceStatusV2::Pending,
                    ..active
                },
                InboundRejectV2::SenderDeviceNotActive,
            ),
            (
                SenderInboundStateV2 {
                    status: SenderDeviceStatusV2::Revoked,
                    ..active
                },
                InboundRejectV2::SenderDeviceNotActive,
            ),
            (
                SenderInboundStateV2 {
                    epoch_current: false,
                    ..active
                },
                InboundRejectV2::SenderEpochRotated,
            ),
            (
                SenderInboundStateV2 {
                    bundle_revision_retained: false,
                    ..active
                },
                InboundRejectV2::BundleRevisionOutsideRetainedWindow,
            ),
        ] {
            let fresh = classify_inbound_replay_v2(keys.clone(), None, false).expect("fresh");
            assert_eq!(
                inbound_gate_from_verdict_v2(fresh, &sender).unwrap_err(),
                expected
            );
        }
        assert_eq!(
            InboundRejectV2::SenderDeviceNotActive.code(),
            "envelope_rejected"
        );
    }

    // -----------------------------------------------------------------------
    // Outbound retry (§7.16a, D59)
    // -----------------------------------------------------------------------

    fn persisted_send() -> PersistedOutboundSendV2 {
        PersistedOutboundSendV2 {
            message_uuid: Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-23456789abcd").expect("uuid"),
            wire: "fscp2:exact-wire-bytes-with-hedged-ml-dsa-signature".to_string(),
            created_at: "2026-11-27T12:34:56.789Z".to_string(),
            acknowledged: false,
        }
    }

    #[test]
    fn transport_retry_resends_the_persisted_wire_verbatim() {
        let persisted = persisted_send();
        let fresh = Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-000000000001").expect("uuid");
        let action =
            send_retry_action_v2(&persisted, SendAttemptOutcomeV2::TransportFailure, fresh)
                .expect("retry action");
        assert_eq!(
            action,
            SendRetryActionV2::RetryPersistedWire {
                message_uuid: persisted.message_uuid
            }
        );
        let first = retry_wire_v2(&persisted, &action)
            .expect("wire")
            .expect("persisted wire");
        let second = retry_wire_v2(&persisted, &action)
            .expect("wire")
            .expect("persisted wire");
        assert_eq!(first, persisted.wire);
        assert_eq!(first, second, "retries are byte-identical, no re-sign");
        assert_eq!(
            persisted.wire_for_retry().expect("wire"),
            persisted.wire.as_str()
        );
    }

    #[test]
    fn recipients_incomplete_rebuilds_under_a_new_message_uuid() {
        let persisted = persisted_send();
        let fresh = Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-000000000002").expect("uuid");
        let action = send_retry_action_v2(
            &persisted,
            SendAttemptOutcomeV2::RecipientsIncomplete,
            fresh,
        )
        .expect("rebuild");
        assert_eq!(
            action,
            SendRetryActionV2::Rebuild {
                new_message_uuid: fresh
            }
        );
        assert_eq!(retry_wire_v2(&persisted, &action).expect("wire"), None);
        assert_eq!(
            send_retry_action_v2(
                &persisted,
                SendAttemptOutcomeV2::RecipientsIncomplete,
                persisted.message_uuid,
            ),
            Err(OutboundError::MessageUuidNotRegenerated)
        );
    }

    #[test]
    fn ack_clears_and_conflict_fails_the_persisted_send() {
        let persisted = persisted_send();
        let fresh = Uuid::parse_str("0192f3a4-5b6c-7d8e-9f01-000000000003").expect("uuid");
        assert!(matches!(
            send_retry_action_v2(&persisted, SendAttemptOutcomeV2::Acked, fresh).expect("ack"),
            SendRetryActionV2::ClearStored { .. }
        ));
        assert!(matches!(
            send_retry_action_v2(&persisted, SendAttemptOutcomeV2::MessageUuidConflict, fresh)
                .expect("conflict"),
            SendRetryActionV2::Fail {
                code: "message_uuid_conflict",
                ..
            }
        ));

        let mut acknowledged = persisted;
        acknowledged.mark_acknowledged();
        assert_eq!(
            acknowledged.wire_for_retry(),
            Err(OutboundError::AlreadyAcknowledged)
        );
    }

    // Keep the active-bundle import of the golden meaningful for the identity
    // tests above (a compile-time usage guard, not an extra behaviour).
    #[test]
    fn golden_active_bundle_reverifies_for_the_identity_fixture() {
        let bundle = ActiveDeviceBundleV2::verify(&published_bundle()).expect("golden bundle");
        assert_eq!(bundle.bundle_revision(), 1);
    }
}
