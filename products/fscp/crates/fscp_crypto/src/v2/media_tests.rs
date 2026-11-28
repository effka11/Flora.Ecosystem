//! §11 media STREAM goldens: chunk AEAD bytes must match libsodium.

#[cfg(test)]
mod media_golden {
    use std::path::PathBuf;

    use fscp_core::v2::ids::decode_base64url_strict_v2;
    use fscp_core::v2::media::{media_chunk_lengths_v2, media_stream_length_v2};
    use serde_json::Value;
    use sha2::{Digest, Sha256};

    use crate::v2::media::{decrypt_media_stream_v2, encrypt_media_stream_v2};
    use crate::v2::secretstream::{
        SECRETSTREAM_ABYTES, SECRETSTREAM_HEADER_BYTES, SECRETSTREAM_TAG_MESSAGE,
        SecretstreamStateV2,
    };

    const GOLDEN: &str = "goldens/media_v2.json";

    fn harness_root() -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("../../../../tools/fscp_harness");
        path
    }

    fn golden() -> Value {
        let path = harness_root().join(GOLDEN);
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("invalid {}: {error}", path.display()))
    }

    fn text<'a>(value: &'a Value, field: &str) -> &'a str {
        value[field].as_str().expect(field)
    }

    fn bytes(value: &Value, field: &str) -> Vec<u8> {
        decode_base64url_strict_v2(text(value, field)).expect(field)
    }

    fn hex(value: &[u8]) -> String {
        value.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn pattern(length: usize) -> Vec<u8> {
        (0..length)
            .map(|index| ((index * 37 + 11) % 256) as u8)
            .collect()
    }

    fn key_header(golden: &Value) -> ([u8; 32], [u8; 24]) {
        let key: [u8; 32] = bytes(golden, "keyBytesBase64Url")
            .as_slice()
            .try_into()
            .expect("32-byte key");
        let header: [u8; 24] = bytes(golden, "headerBase64Url")
            .as_slice()
            .try_into()
            .expect("24-byte header");
        (key, header)
    }

    #[test]
    fn tiny_stream_matches_libsodium_bytes() {
        let golden = golden();
        let (key, header) = key_header(&golden);
        let plaintext = bytes(&golden["tiny"], "plaintextBase64Url");
        let stream = encrypt_media_stream_v2(&key, &header, &plaintext).expect("encrypt");
        assert_eq!(
            stream,
            bytes(&golden["tiny"], "streamBase64Url"),
            "tiny stream must equal the harness bytes"
        );
        assert_eq!(
            stream.len(),
            usize::try_from(golden["tiny"]["streamLength"].as_u64().expect("length"))
                .expect("usize")
        );
        assert_eq!(
            decrypt_media_stream_v2(&key, &stream, plaintext.len()).expect("decrypt"),
            plaintext
        );
    }

    #[test]
    fn multi_chunk_stream_matches_digests() {
        let golden = golden();
        let (key, header) = key_header(&golden);
        let length = usize::try_from(
            golden["multiChunk"]["plaintextLength"]
                .as_u64()
                .expect("plaintextLength"),
        )
        .expect("usize");
        let plaintext = pattern(length);
        let stream = encrypt_media_stream_v2(&key, &header, &plaintext).expect("encrypt");
        assert_eq!(
            stream.len(),
            usize::try_from(
                golden["multiChunk"]["streamLength"]
                    .as_u64()
                    .expect("streamLength")
            )
            .expect("usize")
        );
        assert_eq!(
            stream.len(),
            media_stream_length_v2(length).expect("formula")
        );
        assert_eq!(
            hex(&Sha256::digest(&stream)),
            text(&golden["multiChunk"], "streamSha256Hex")
        );
        let lengths = media_chunk_lengths_v2(length);
        let mut offset = SECRETSTREAM_HEADER_BYTES;
        for (chunk, expected) in lengths
            .iter()
            .zip(golden["multiChunk"]["chunks"].as_array().expect("chunks"))
        {
            let end = offset + chunk + SECRETSTREAM_ABYTES;
            assert_eq!(
                hex(&Sha256::digest(&stream[offset..end])),
                text(expected, "sha256Hex")
            );
            offset = end;
        }
        assert_eq!(offset, stream.len());
        assert_eq!(
            decrypt_media_stream_v2(&key, &stream, length).expect("decrypt"),
            plaintext
        );
    }

    #[test]
    fn media_negative_cases_reject() {
        let golden = golden();
        let (key, header) = key_header(&golden);
        let plaintext = pattern(65_569);
        let stream = encrypt_media_stream_v2(&key, &header, &plaintext).expect("encrypt");

        let mut tampered = stream.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        assert!(decrypt_media_stream_v2(&key, &tampered, plaintext.len()).is_err());
        assert!(
            decrypt_media_stream_v2(&key, &stream[..stream.len() - 1], plaintext.len()).is_err()
        );
        assert!(decrypt_media_stream_v2(&key, &stream, plaintext.len() + 1).is_err());

        let lengths = media_chunk_lengths_v2(plaintext.len());
        let mut state = SecretstreamStateV2::init(&key, &header);
        let mut no_final = header.to_vec();
        let mut offset = 0;
        for chunk in &lengths {
            let encrypted = state
                .push_chunk(
                    &plaintext[offset..offset + chunk],
                    SECRETSTREAM_TAG_MESSAGE,
                    b"",
                )
                .expect("chunk");
            no_final.extend_from_slice(&encrypted);
            offset += chunk;
        }
        assert!(
            decrypt_media_stream_v2(&key, &no_final, plaintext.len()).is_err(),
            "a stream without TAG_FINAL must be rejected"
        );
    }
}
