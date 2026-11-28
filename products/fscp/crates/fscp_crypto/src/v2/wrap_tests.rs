//! §10.4/§14 wrap-key goldens (HKDF-SHA-256, classical ‖ PQ, info = AAD).

#[cfg(test)]
mod wrap_golden {
    use std::path::PathBuf;

    use fscp_core::v2::ids::decode_base64url_strict_v2;
    use serde_json::Value;

    use crate::v2::d2d::derive_d2d_wrap_key_v2;
    use crate::v2::preview::derive_preview_wrap_key_v2;

    fn harness_root() -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("../../../../tools/fscp_harness");
        path
    }

    fn read(name: &str) -> Value {
        let path = harness_root().join("goldens").join(name);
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

    fn shared(value: &Value) -> ([u8; 32], [u8; 32], [u8; 32]) {
        let wrap = &value["wrap"];
        let x25519: [u8; 32] = decode_base64url_strict_v2(text(wrap, "x25519SharedBase64Url"))
            .expect("x25519 shared")
            .as_slice()
            .try_into()
            .expect("32 bytes");
        let ml_kem: [u8; 32] = decode_base64url_strict_v2(text(wrap, "mlKemSharedBase64Url"))
            .expect("ml-kem shared")
            .as_slice()
            .try_into()
            .expect("32 bytes");
        let salt: [u8; 32] = decode_base64url_strict_v2(text(wrap, "saltBase64Url"))
            .expect("salt")
            .as_slice()
            .try_into()
            .expect("32 bytes");
        (x25519, ml_kem, salt)
    }

    #[test]
    fn preview_wrap_key_matches_harness() {
        let golden = read("preview_v2.json");
        let (x25519, ml_kem, salt) = shared(&golden);
        let aad = text(&golden, "aad");
        let key = derive_preview_wrap_key_v2(&x25519, &ml_kem, &salt, aad).expect("wrap key");
        assert_eq!(hex(&key[..]), text(&golden["wrap"], "wrapKeyHex"));
        let swapped = derive_preview_wrap_key_v2(&ml_kem, &x25519, &salt, aad).expect("swapped");
        assert_ne!(swapped[..], key[..], "IKM order is classical then PQ");
    }

    #[test]
    fn d2d_wrap_key_matches_harness() {
        let golden = read("d2d_v2.json");
        let (x25519, ml_kem, salt) = shared(&golden);
        let aad = text(&golden, "aad");
        let key = derive_d2d_wrap_key_v2(&x25519, &ml_kem, &salt, aad).expect("wrap key");
        assert_eq!(hex(&key[..]), text(&golden["wrap"], "wrapKeyHex"));
        let swapped = derive_d2d_wrap_key_v2(&ml_kem, &x25519, &salt, aad).expect("swapped");
        assert_ne!(swapped[..], key[..], "IKM order is classical then PQ");
        let _ = bytes(&golden["target"], "identityDhPublicKeyBase64Url");
    }
}
