//! §14 preview goldens from the independent Python harness.

#[cfg(test)]
mod preview_golden {
    use serde_json::Value;

    use crate::v2::canonical::canonical_json_v2_bytes;
    use crate::v2::hybrid_signature::verify_hybrid_signature_v2;
    use crate::v2::ids::{decode_base64url_strict_v2, encode_base64url_v2};
    use crate::v2::preview::{
        PREVIEW_AAD_DOMAIN_V2, PREVIEW_PAD_BUCKETS_V2, PREVIEW_SIGNATURE_DOMAIN_V2,
        PreviewAadInputV2, preview_aad_v2, preview_canonical_without_signature_v2,
        preview_padding_v2, preview_signature_preimage_v2, preview_wire_sha256_v2,
        validate_padded_preview_v2,
    };

    const GOLDEN: &str =
        include_str!("../../../../../../tools/fscp_harness/goldens/preview_v2.json");

    fn golden() -> Value {
        serde_json::from_str(GOLDEN).expect("preview golden")
    }

    fn text<'a>(value: &'a Value, field: &str) -> &'a str {
        value[field].as_str().expect(field)
    }

    fn bytes(value: &Value, field: &str) -> Vec<u8> {
        decode_base64url_strict_v2(text(value, field)).expect(field)
    }

    #[test]
    fn pad_buckets_match_harness() {
        let golden = golden();
        assert_eq!(
            PREVIEW_PAD_BUCKETS_V2.to_vec(),
            golden["padBuckets"]
                .as_array()
                .expect("buckets")
                .iter()
                .map(|value| usize::try_from(value.as_u64().expect("bucket")).expect("usize"))
                .collect::<Vec<_>>()
        );
        let mut seen = Vec::new();
        for case in golden["bucketCases"].as_array().expect("cases") {
            let preview = text(case, "preview");
            let kind = text(case, "kind");
            let padding = preview_padding_v2(preview, kind).expect("padding");
            assert_eq!(
                padding.utf8_bytes,
                usize::try_from(case["utf8Length"].as_u64().expect("utf8Length")).expect("usize")
            );
            assert_eq!(
                padding.with_overhead,
                usize::try_from(case["withOverhead"].as_u64().expect("withOverhead"))
                    .expect("usize")
            );
            assert_eq!(
                padding.bucket,
                usize::try_from(case["bucket"].as_u64().expect("bucket")).expect("usize")
            );
            assert_eq!(
                padding.pad_length,
                usize::try_from(case["padLength"].as_u64().expect("padLength")).expect("usize")
            );
            assert_eq!(
                encode_base64url_v2(padding.padded.as_bytes()),
                text(case, "paddedBase64Url")
            );
            assert_eq!(
                encode_base64url_v2(
                    crate::v2::canonical::canonical_json_v2(
                        &serde_json::json!({"kind": kind, "preview": preview})
                    )
                    .expect("canonical")
                    .as_bytes()
                ),
                text(case, "canonicalWithoutPadBase64Url")
            );
            validate_padded_preview_v2(&padding.padded, preview, kind).expect("valid pad");
            seen.push(padding.bucket);
        }
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen, PREVIEW_PAD_BUCKETS_V2.to_vec());
    }

    #[test]
    fn aad_digest_preimage_and_signature_match_harness() {
        let golden = golden();
        let envelope = &golden["envelope"];
        let input = PreviewAadInputV2 {
            preview_id: text(envelope, "previewId"),
            wire_message_uuid: text(envelope, "wireMessageUuid"),
            wire_sha256_base64_url: text(envelope, "wireSha256Base64Url"),
            conversation_uuid: text(envelope, "conversationUuid"),
            sender_user_uuid: text(envelope, "senderUserUuid"),
            recipient_user_uuid: text(envelope, "recipientUserUuid"),
            recipient_installation_uuid: text(envelope, "recipientInstallationUuid"),
            recipient_preview_key_id: text(envelope, "recipientPreviewKeyId"),
            issued_at: text(envelope, "issuedAt"),
            expires_at: text(envelope, "expiresAt"),
        };
        let aad = preview_aad_v2(&input).expect("AAD");
        assert_eq!(aad, text(&golden, "aad"));
        assert!(aad.starts_with(PREVIEW_AAD_DOMAIN_V2));
        assert_eq!(aad.matches(" | ").count(), 10);

        let wire = text(&golden["wire"], "referencedWire");
        assert_eq!(
            preview_wire_sha256_v2(wire).expect("digest"),
            text(&golden["wire"], "sha256Base64Url")
        );
        assert!(preview_wire_sha256_v2("fscp1:legacy").is_err());

        let canonical =
            preview_canonical_without_signature_v2(envelope.as_object().expect("envelope object"))
                .expect("canonical");
        let preimage = preview_signature_preimage_v2(&canonical);
        assert!(preimage.starts_with(PREVIEW_SIGNATURE_DOMAIN_V2.as_bytes()));
        assert_eq!(
            encode_base64url_v2(&preimage),
            text(&golden["signature"], "preimageBase64Url")
        );
        let public = &golden["signature"]["senderSigningPublicKey"];
        let ed25519: [u8; 32] = bytes(public, "ed25519Base64Url")
            .as_slice()
            .try_into()
            .expect("Ed25519 key");
        let ml_dsa = bytes(public, "mlDsa65Base64Url");
        let signature = &golden["signature"]["senderSignature"];
        let ed_signature: [u8; 64] = bytes(signature, "ed25519Base64Url")
            .as_slice()
            .try_into()
            .expect("Ed25519 signature");
        let ml_signature = bytes(signature, "mlDsa65Base64Url");
        verify_hybrid_signature_v2(&ed25519, &ml_dsa, &preimage, &ed_signature, &ml_signature)
            .expect("preview both halves verify");
    }

    #[test]
    fn preview_negatives_reject() {
        assert!(preview_padding_v2(&"a".repeat(121), "text").is_err());
        assert!(preview_padding_v2(&"\u{1f600}".repeat(121), "text").is_err());
        assert!(preview_padding_v2("ok", "sticker").is_err());
        let padding = preview_padding_v2("hello preview", "text").expect("padding");
        let tampered = padding.padded.replacen("\"pad\":\"0", "\"pad\":\"1", 1);
        assert!(validate_padded_preview_v2(&tampered, "hello preview", "text").is_err());
        let missing = padding.padded.replace(",\"pad\":\"", ",\"padx\":\"");
        assert!(validate_padded_preview_v2(&missing, "hello preview", "text").is_err());
    }

    #[test]
    fn canonical_without_signature_removes_only_the_signature() {
        let envelope = serde_json::json!({
            "version": 2,
            "senderSignature": {"ed25519Base64Url": "x"},
        });
        let canonical =
            preview_canonical_without_signature_v2(envelope.as_object().expect("object"))
                .expect("canonical");
        assert_eq!(
            canonical,
            canonical_json_v2_bytes(&serde_json::json!({"version": 2})).expect("expected")
        );
    }
}
