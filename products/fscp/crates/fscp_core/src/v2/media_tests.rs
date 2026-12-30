//! §11 media framing goldens from the independent Python harness.

#[cfg(test)]
mod media_golden {
    use serde_json::Value;

    use crate::v2::media::{
        FSCP_V2_MEDIA_CHUNK_OVERHEAD, FSCP_V2_MEDIA_CHUNK_SIZE, FSCP_V2_MEDIA_HEADER_BYTES,
        FSCP_V2_MEDIA_MAX_IMAGE_BYTES, FSCP_V2_MEDIA_MAX_VIDEO_BYTES,
        FSCP_V2_MEDIA_MAX_VOICE_BYTES, MediaKindV2, media_chunk_count_v2, media_chunk_lengths_v2,
        media_max_plaintext_size_v2, media_stream_length_v2, validate_media_encryption_block_v2,
    };

    const GOLDEN: &str = include_str!("../../../../../../tools/fscp_harness/goldens/media_v2.json");

    fn golden() -> Value {
        serde_json::from_str(GOLDEN).expect("media golden")
    }

    fn number(value: &Value, field: &str) -> usize {
        usize::try_from(value[field].as_u64().expect(field)).expect(field)
    }

    #[test]
    fn constants_and_sizes_match_harness() {
        let golden = golden();
        assert_eq!(
            number(&golden["constants"], "chunkSize"),
            FSCP_V2_MEDIA_CHUNK_SIZE
        );
        assert_eq!(
            number(&golden["constants"], "headerBytes"),
            FSCP_V2_MEDIA_HEADER_BYTES
        );
        assert_eq!(
            number(&golden["constants"], "chunkOverheadBytes"),
            FSCP_V2_MEDIA_CHUNK_OVERHEAD
        );
        assert_eq!(FSCP_V2_MEDIA_MAX_IMAGE_BYTES, 5 * 1024 * 1024);
        assert_eq!(FSCP_V2_MEDIA_MAX_VOICE_BYTES, 14 * 1024 * 1024);
        assert_eq!(FSCP_V2_MEDIA_MAX_VIDEO_BYTES, 36 * 1024 * 1024);
        for case in golden["sizes"].as_array().expect("sizes") {
            let size = number(case, "size");
            assert_eq!(
                media_chunk_count_v2(size),
                number(case, "chunks"),
                "chunk count for {size}"
            );
            assert_eq!(
                media_stream_length_v2(size).expect("stream length"),
                number(case, "streamLength"),
                "stream length for {size}"
            );
        }
        assert_eq!(media_stream_length_v2(0).expect("empty"), 41);
        assert_eq!(
            media_chunk_lengths_v2(FSCP_V2_MEDIA_CHUNK_SIZE + 33),
            vec![FSCP_V2_MEDIA_CHUNK_SIZE, 33]
        );
        assert_eq!(media_chunk_lengths_v2(0), vec![0]);
    }

    #[test]
    fn per_kind_caps_and_max_sizes_match_harness() {
        let golden = golden();
        for (kind, name) in [
            (MediaKindV2::Image, "image"),
            (MediaKindV2::Voice, "voice"),
            (MediaKindV2::Video, "video"),
        ] {
            let limits = &golden["kindLimits"][name];
            assert_eq!(kind.cap(), number(limits, "cap"));
            let maximum = media_max_plaintext_size_v2(kind.cap()).expect("max size");
            assert_eq!(maximum, number(limits, "maxSize"));
            assert!(media_stream_length_v2(maximum).expect("fits") <= kind.cap());
            assert!(media_stream_length_v2(maximum + 1).expect("over") > kind.cap());
        }
    }

    #[test]
    fn encryption_block_matches_and_negatives_reject() {
        let golden = golden();
        let block = &golden["encryptionBlock"]["block"];
        assert_eq!(block["chunkSize"].as_u64(), Some(65_536));
        assert_eq!(
            validate_media_encryption_block_v2(block, MediaKindV2::Image).expect("valid"),
            123_456
        );
        let canonical = crate::v2::canonical::canonical_json_v2_bytes(block).expect("canonical");
        assert_eq!(
            crate::v2::ids::encode_base64url_v2(&canonical),
            golden["encryptionBlock"]["canonicalBase64Url"]
                .as_str()
                .expect("canonical")
        );

        for wrong in [0_u64, 65_535, 65_537] {
            let mut mutated = block.clone();
            mutated["chunkSize"] = Value::from(wrong);
            assert!(
                validate_media_encryption_block_v2(&mutated, MediaKindV2::Image).is_err(),
                "chunkSize {wrong} must be rejected"
            );
        }
        for (field, value) in [
            ("version", Value::from(1)),
            ("algorithm", Value::from("aes-gcm")),
        ] {
            let mut mutated = block.clone();
            mutated[field] = value;
            assert!(
                validate_media_encryption_block_v2(&mutated, MediaKindV2::Image).is_err(),
                "{field} downgrade must be rejected"
            );
        }
        let mut oversized = block.clone();
        oversized["size"] = Value::from(
            u64::try_from(media_max_plaintext_size_v2(MediaKindV2::Image.cap()).expect("max") + 1)
                .expect("size"),
        );
        assert!(validate_media_encryption_block_v2(&oversized, MediaKindV2::Image).is_err());
        let mut unknown = block.clone();
        unknown["extra"] = Value::from(1);
        assert!(validate_media_encryption_block_v2(&unknown, MediaKindV2::Image).is_err());
    }

    #[test]
    fn stream_length_negatives_match_harness() {
        let golden = golden();
        for case in golden["streamLengthNegatives"].as_array().expect("cases") {
            let size = number(case, "size");
            let declared = number(case, "streamLength");
            assert_ne!(
                media_stream_length_v2(size).expect("length"),
                declared,
                "{} must not match the formula",
                case["label"].as_str().expect("label")
            );
        }
    }
}
