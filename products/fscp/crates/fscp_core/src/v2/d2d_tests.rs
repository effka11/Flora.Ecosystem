//! §10.4 D2D recovery goldens from the independent Python harness.

#[cfg(test)]
mod d2d_golden {
    use serde_json::Value;
    use sha2::{Digest, Sha256};

    use crate::v2::d2d::{
        D2D_AAD_DOMAIN_V2, D2D_SIGNATURE_DOMAIN_V2, D2dAadInputV2, MAX_D2D_ENVELOPE_BYTES_V2,
        MAX_D2D_EPOCH_PLAINTEXT_BYTES_V2, MAX_D2D_STAGED_PLAINTEXT_BYTES_V2,
        MAX_D2D_TRANSFERRED_EPOCHS_V2, d2d_aad_v2, d2d_canonical_without_signature_v2,
        d2d_signature_preimage_v2, validate_d2d_envelope_limits_v2, validate_d2d_epoch_lists_v2,
        validate_d2d_plaintext_v2,
    };
    use crate::v2::hybrid_signature::verify_hybrid_signature_v2;
    use crate::v2::ids::{decode_base64url_strict_v2, encode_base64url_v2};

    const GOLDEN: &str = include_str!("../../../../../../tools/fscp_harness/goldens/d2d_v2.json");

    fn golden() -> Value {
        serde_json::from_str(GOLDEN).expect("d2d golden")
    }

    fn text<'a>(value: &'a Value, field: &str) -> &'a str {
        value[field].as_str().expect(field)
    }

    fn bytes(value: &Value, field: &str) -> Vec<u8> {
        decode_base64url_strict_v2(text(value, field)).expect(field)
    }

    fn epochs<'a>(envelope: &'a Value, field: &str) -> Vec<&'a str> {
        envelope[field]
            .as_array()
            .expect(field)
            .iter()
            .map(|value| value.as_str().expect(field))
            .collect()
    }

    #[test]
    fn aad_and_preimage_match_harness() {
        let golden = golden();
        let envelope = &golden["envelope"];
        let transferred = epochs(envelope, "transferredKeyEpochIds");
        let subset = epochs(envelope, "subsetKeyEpochIds");
        let input = D2dAadInputV2 {
            recovery_request_id: text(envelope, "recoveryRequestId"),
            user_uuid: text(envelope, "userUuid"),
            source_device_uuid: text(envelope, "sourceDeviceUuid"),
            target_device_uuid: text(envelope, "targetDeviceUuid"),
            target_device_key_id: text(envelope, "targetDeviceKeyId"),
            transferred_key_epoch_ids: &transferred,
            subset_key_epoch_ids: &subset,
            subset_index: u32::try_from(envelope["subsetIndex"].as_u64().expect("index"))
                .expect("u32"),
            subset_count: u32::try_from(envelope["subsetCount"].as_u64().expect("count"))
                .expect("u32"),
        };
        let aad = d2d_aad_v2(&input).expect("AAD");
        assert_eq!(aad, text(&golden, "aad"));
        assert!(aad.starts_with(D2D_AAD_DOMAIN_V2));
        assert_eq!(aad.matches(" | ").count(), 9);
        assert!(aad.contains(&format!("| {},{} |", transferred[0], transferred[1])));

        let canonical =
            d2d_canonical_without_signature_v2(envelope.as_object().expect("envelope object"))
                .expect("canonical");
        let preimage = d2d_signature_preimage_v2(&canonical);
        assert!(preimage.starts_with(D2D_SIGNATURE_DOMAIN_V2.as_bytes()));
        assert_eq!(
            encode_base64url_v2(&preimage),
            text(&golden["signature"], "preimageBase64Url")
        );

        let public = &golden["signature"]["sourceSigningPublicKey"];
        let ed25519: [u8; 32] = bytes(public, "ed25519Base64Url")
            .as_slice()
            .try_into()
            .expect("Ed25519 key");
        let ml_dsa = bytes(public, "mlDsa65Base64Url");
        let signature = &golden["signature"]["sourceDeviceSignature"];
        let ed_signature: [u8; 64] = bytes(signature, "ed25519Base64Url")
            .as_slice()
            .try_into()
            .expect("Ed25519 signature");
        let ml_signature = bytes(signature, "mlDsa65Base64Url");
        verify_hybrid_signature_v2(&ed25519, &ml_dsa, &preimage, &ed_signature, &ml_signature)
            .expect("D2D source signature verifies");
    }

    #[test]
    fn plaintext_epoch_set_matches_and_is_canonical() {
        let golden = golden();
        let plaintext = &golden["plaintext"]["object"];
        let envelope = &golden["envelope"];
        let subset = epochs(envelope, "subsetKeyEpochIds");
        validate_d2d_plaintext_v2(plaintext, &subset).expect("epoch set equals subset");
        let canonical =
            crate::v2::canonical::canonical_json_v2_bytes(plaintext).expect("canonical plaintext");
        assert_eq!(
            encode_base64url_v2(&canonical),
            text(&golden["plaintext"], "canonicalBase64Url")
        );
        assert_eq!(
            format!("{:x}", Sha256::digest(&canonical)),
            text(&golden["plaintext"], "canonicalSha256Hex")
        );

        let mut extra = plaintext.clone();
        let duplicate = extra["keyEpochs"][0].clone();
        extra["keyEpochs"]
            .as_array_mut()
            .expect("epochs")
            .push(duplicate);
        assert!(validate_d2d_plaintext_v2(&extra, &subset).is_err());
        let mut missing = plaintext.clone();
        missing["keyEpochs"].as_array_mut().expect("epochs").pop();
        assert!(validate_d2d_plaintext_v2(&missing, &subset).is_err());
        let mut unknown = plaintext.clone();
        unknown["extra"] = Value::from(1);
        assert!(validate_d2d_plaintext_v2(&unknown, &subset).is_err());
    }

    #[test]
    fn epoch_list_negatives_reject() {
        let golden = golden();
        let envelope = &golden["envelope"];
        let transferred = epochs(envelope, "transferredKeyEpochIds");
        let subset = epochs(envelope, "subsetKeyEpochIds");
        assert!(validate_d2d_epoch_lists_v2(&transferred, &subset, 0, 2).is_err());
        assert!(validate_d2d_epoch_lists_v2(&transferred, &subset, 1, 1).is_err());
        assert!(validate_d2d_epoch_lists_v2(&transferred, &subset[..1], 0, 1).is_err());
        let reversed = vec![subset[1], subset[0]];
        assert!(validate_d2d_epoch_lists_v2(&transferred, &reversed, 0, 1).is_err());
        let duplicate = vec![subset[0], subset[0]];
        assert!(validate_d2d_epoch_lists_v2(&transferred, &duplicate, 0, 1).is_err());
        assert!(validate_d2d_epoch_lists_v2(&transferred, &[], 0, 1).is_err());
        assert!(validate_d2d_epoch_lists_v2(&[], &[], 0, 1).is_err());

        let many: Vec<String> = (0..=MAX_D2D_TRANSFERRED_EPOCHS_V2)
            .map(|index| format!("00000000-0000-4000-8000-{index:012}"))
            .collect();
        let many_refs: Vec<&str> = many.iter().map(String::as_str).collect();
        assert!(validate_d2d_epoch_lists_v2(&many_refs, &many_refs[..1], 0, 1).is_err());
    }

    #[test]
    fn envelope_limits_match_harness() {
        let golden = golden();
        let envelope = &golden["envelope"];
        let transferred = epochs(envelope, "transferredKeyEpochIds");
        let canonical =
            crate::v2::canonical::canonical_json_v2_bytes(envelope).expect("canonical envelope");
        validate_d2d_envelope_limits_v2(&canonical, &transferred).expect("within limits");
        assert!(
            validate_d2d_envelope_limits_v2(
                &vec![b'x'; MAX_D2D_ENVELOPE_BYTES_V2 + 1],
                &transferred
            )
            .is_err()
        );
        assert_eq!(MAX_D2D_ENVELOPE_BYTES_V2, 4_194_304);
        assert_eq!(MAX_D2D_EPOCH_PLAINTEXT_BYTES_V2, 2_097_152);
        assert_eq!(MAX_D2D_STAGED_PLAINTEXT_BYTES_V2, 8 * 1024 * 1024);
        assert_eq!(MAX_D2D_TRANSFERRED_EPOCHS_V2, 64);
    }
}
