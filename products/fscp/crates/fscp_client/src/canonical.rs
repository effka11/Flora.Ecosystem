//! Canonical-JSON helpers — byte parity with `products/fscp/ts/src/canonical_json.ts`.
//!
//! `fscp_core::canonical_json` is the byte-exact implementation (recursive key
//! sort, arrays in source order, `JSON.stringify` string escaping); this module
//! only adds the code-unit comparator that the TS SoT uses to sort keys and the
//! frozen v1 wire key list, which `canonical_json.test.ts` pins as a compatibility
//! guarantee.

use std::cmp::Ordering;

/// `compareCodeUnits`: compare two strings by UTF-16 code units.
///
/// The TS SoT sorts object keys this way (`a < b ? -1 : a > b ? 1 : 0`) so the
/// order is deterministic across ICU environments. For the ASCII keys of the v1
/// wire this equals the byte order `fscp_core::canonical_json` applies, so wire
/// bytes and signatures stay unchanged.
#[must_use]
pub fn compare_code_units(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// The complete FSCP v1 wire field names, in canonical code-unit order.
///
/// Mirrors `V1_WIRE_KEYS` from `canonical_json.test.ts`: the list is a frozen
/// compatibility guarantee that code-unit sorting did not change v1 wire bytes
/// versus the legacy `localeCompare` order. It is a documentation constant, not
/// data this crate reads from.
pub const V1_WIRE_KEYS: [&str; 23] = [
    "aead",
    "algorithm",
    "ciphertextBase64Url",
    "conversationUuid",
    "createdAt",
    "deviceUuid",
    "ephemeralPublicKeyBase64Url",
    "keyEpochId",
    "messageKeyId",
    "messageUuid",
    "name",
    "nonceBase64Url",
    "preKeyId",
    "recipientAgreementPublicKeyId",
    "recipientKeyEnvelope",
    "recipients",
    "saltBase64Url",
    "senderDeviceUuid",
    "senderSignatureBase64Url",
    "senderSigningPublicKeyBase64Url",
    "senderUserUuid",
    "userUuid",
    "version",
];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn code_unit_order_places_uppercase_before_lowercase() {
        assert_eq!(compare_code_units("B", "a"), Ordering::Less);
        assert_eq!(compare_code_units("a", "b"), Ordering::Less);
        assert_eq!(compare_code_units("a", "a"), Ordering::Equal);
    }

    #[test]
    fn v1_wire_keys_are_already_in_canonical_order() {
        let mut sorted: Vec<&str> = V1_WIRE_KEYS.to_vec();
        sorted.sort_by(|a, b| compare_code_units(a, b));
        assert_eq!(sorted.as_slice(), V1_WIRE_KEYS.as_slice());
    }

    fn canonical(value: &Value) -> String {
        fscp_core::canonical_json(value)
    }

    #[test]
    fn sorts_object_keys_by_code_unit() {
        assert_eq!(
            canonical(&json!({ "b": 1, "a": 2, "B": 3 })),
            r#"{"B":3,"a":2,"b":1}"#
        );
    }

    #[test]
    fn produces_a_stable_golden_string_for_a_nested_envelope_like_object() {
        let sample = json!({
            "version": 1,
            "recipients": [
                { "userUuid": "AAAA", "recipientKeyEnvelope": { "preKeyId": null, "version": 1 } },
                { "userUuid": "bbbb", "recipientKeyEnvelope": { "preKeyId": null, "version": 1 } },
            ],
            "aead": { "nonceBase64Url": "n0", "name": "xchacha20-poly1305" },
            "createdAt": "2026-01-01T00:00:00.000Z",
        });
        assert_eq!(
            canonical(&sample),
            r#"{"aead":{"name":"xchacha20-poly1305","nonceBase64Url":"n0"},"createdAt":"2026-01-01T00:00:00.000Z","recipients":[{"recipientKeyEnvelope":{"preKeyId":null,"version":1},"userUuid":"AAAA"},{"recipientKeyEnvelope":{"preKeyId":null,"version":1},"userUuid":"bbbb"}],"version":1}"#
        );
    }

    #[test]
    fn does_not_reorder_arrays_and_escapes_strings_like_json_stringify() {
        assert_eq!(canonical(&json!([3, 1, 2])), "[3,1,2]");
        assert_eq!(
            canonical(&json!({ "s": "кириллица \"q\" \n" })),
            "{\"s\":\"кириллица \\\"q\\\" \\n\"}"
        );
    }
}
