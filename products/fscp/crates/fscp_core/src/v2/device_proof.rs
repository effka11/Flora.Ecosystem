//! FCS-2 v2 device request proof (`fscp_v2.md` §3.4).
//!
//! Per-request proof that the caller holds the active v2 device signing keys.
//! The proof signs a canonical preimage binding the HTTP method, the exact
//! path and query string, the Unix timestamp and a fresh nonce. The server
//! reconstructs the preimage from the received request and verifies the hybrid
//! Ed25519 + ML-DSA-65 signature against the active device bundle stored in the
//! current primary epoch.

use super::ids::{decode_base64url_strict_v2, encode_base64url_v2};

/// Domain separator of the canonical device request proof preimage.
pub const DEVICE_REQUEST_PROOF_DOMAIN_V2: &str = "flora.fscp.v2.device-request-proof.v1";
/// Nonce length in decoded bytes.
pub const DEVICE_REQUEST_PROOF_NONCE_BYTES_V2: usize = 16;
/// Maximum accepted clock skew between the proof timestamp and server time.
pub const DEVICE_REQUEST_PROOF_MAX_SKEW_SECONDS_V2: i64 = 300;
/// Maximum accepted `pathAndQuery` length in bytes.
pub const DEVICE_REQUEST_PROOF_MAX_PATH_CHARS_V2: usize = 4096;
/// Maximum accepted HTTP method length in bytes.
const DEVICE_REQUEST_PROOF_MAX_METHOD_CHARS_V2: usize = 16;

/// Inputs of the device request proof preimage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceRequestProofFieldsV2<'a> {
    /// Uppercase HTTP method (`GET`, `POST`, ...).
    pub method: &'a str,
    /// Exact request path and query string as sent on the wire.
    pub path_and_query: &'a str,
    /// Client UTC Unix timestamp in seconds.
    pub timestamp_unix_seconds: i64,
    /// Base64url (no padding) encoding of the 16-byte nonce.
    pub nonce_base64_url: &'a str,
}

/// Why a device request proof preimage was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceRequestProofErrorV2 {
    /// One of the proof fields is not in its closed canonical shape.
    Malformed(&'static str),
}

impl core::fmt::Display for DeviceRequestProofErrorV2 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Malformed(field) => {
                write!(f, "FCS-2 device request proof: malformed `{field}`")
            }
        }
    }
}

impl std::error::Error for DeviceRequestProofErrorV2 {}

/// Closed JSON object of the `X-Flora-Device-Proof` request header.
///
/// The host signs the canonical preimage with the stored active device keys and sends the
/// public proof in this exact shape; the server re-derives the preimage from the received
/// request and verifies both signature halves against the registered device bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceRequestProofHeaderV2 {
    /// Device that produced the proof.
    pub device_uuid: String,
    /// UTC Unix timestamp in seconds covered by the signature.
    pub timestamp_unix_seconds: i64,
    /// Base64url (no padding) of the 16-byte nonce.
    pub nonce_base64_url: String,
    /// Ed25519 half of the hybrid signature (base64url).
    pub ed25519_signature_base64_url: String,
    /// ML-DSA-65 half of the hybrid signature (base64url).
    pub ml_dsa65_signature_base64_url: String,
}

impl DeviceRequestProofHeaderV2 {
    /// Serialize to the closed JSON object carried by the request header.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::json!({
            "deviceUuid": self.device_uuid,
            "timestampUnixSeconds": self.timestamp_unix_seconds,
            "nonceBase64Url": self.nonce_base64_url,
            "ed25519SignatureBase64Url": self.ed25519_signature_base64_url,
            "mlDsa65SignatureBase64Url": self.ml_dsa65_signature_base64_url,
        })
        .to_string()
    }
}

const DEVICE_REQUEST_PROOF_HEADER_KEYS_V2: [&str; 5] = [
    "deviceUuid",
    "timestampUnixSeconds",
    "nonceBase64Url",
    "ed25519SignatureBase64Url",
    "mlDsa65SignatureBase64Url",
];

/// Parse the closed JSON object carried by the device proof header.
///
/// Every field is required, unknown fields are refused and the nonce must decode to the exact
/// 16 bytes the signer covers, so two spellings of one proof never validate.
pub fn parse_device_request_proof_header_v2(
    raw: &str,
) -> Result<DeviceRequestProofHeaderV2, DeviceRequestProofErrorV2> {
    let value: serde_json::Value = serde_json::from_str(raw)
        .map_err(|_| DeviceRequestProofErrorV2::Malformed("deviceProof"))?;
    let object = value
        .as_object()
        .ok_or(DeviceRequestProofErrorV2::Malformed("deviceProof"))?;
    if object.len() != DEVICE_REQUEST_PROOF_HEADER_KEYS_V2.len()
        || !object
            .keys()
            .all(|key| DEVICE_REQUEST_PROOF_HEADER_KEYS_V2.contains(&key.as_str()))
    {
        return Err(DeviceRequestProofErrorV2::Malformed("deviceProof"));
    }
    let string_field = |name: &'static str| -> Result<&str, DeviceRequestProofErrorV2> {
        object
            .get(name)
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or(DeviceRequestProofErrorV2::Malformed(name))
    };
    let device_uuid = string_field("deviceUuid")?;
    let timestamp_unix_seconds = object
        .get("timestampUnixSeconds")
        .and_then(serde_json::Value::as_i64)
        .ok_or(DeviceRequestProofErrorV2::Malformed("timestampUnixSeconds"))?;
    let nonce_base64_url = string_field("nonceBase64Url")?;
    let nonce = decode_base64url_strict_v2(nonce_base64_url)
        .map_err(|_| DeviceRequestProofErrorV2::Malformed("nonceBase64Url"))?;
    if nonce.len() != DEVICE_REQUEST_PROOF_NONCE_BYTES_V2 {
        return Err(DeviceRequestProofErrorV2::Malformed("nonceBase64Url"));
    }
    let ed25519_signature_base64_url = string_field("ed25519SignatureBase64Url")?;
    let ml_dsa65_signature_base64_url = string_field("mlDsa65SignatureBase64Url")?;
    Ok(DeviceRequestProofHeaderV2 {
        device_uuid: device_uuid.to_owned(),
        timestamp_unix_seconds,
        nonce_base64_url: nonce_base64_url.to_owned(),
        ed25519_signature_base64_url: ed25519_signature_base64_url.to_owned(),
        ml_dsa65_signature_base64_url: ml_dsa65_signature_base64_url.to_owned(),
    })
}

/// Build the exact preimage both sides sign and verify.
///
/// Layout: `<domain>\n<METHOD>\n<pathAndQuery>\n<timestamp>\n<canonicalNonce>`.
/// The nonce is canonicalized through its strict base64url decoding, so a
/// non-canonical spelling cannot produce a second valid preimage.
pub fn device_request_proof_preimage_v2(
    fields: &DeviceRequestProofFieldsV2<'_>,
) -> Result<String, DeviceRequestProofErrorV2> {
    validate_method_v2(fields.method)?;
    validate_path_and_query_v2(fields.path_and_query)?;
    let nonce = decode_base64url_strict_v2(fields.nonce_base64_url)
        .map_err(|_| DeviceRequestProofErrorV2::Malformed("nonceBase64Url"))?;
    if nonce.len() != DEVICE_REQUEST_PROOF_NONCE_BYTES_V2 {
        return Err(DeviceRequestProofErrorV2::Malformed("nonceBase64Url"));
    }
    let nonce_canonical = encode_base64url_v2(&nonce);
    Ok(format!(
        "{DEVICE_REQUEST_PROOF_DOMAIN_V2}\n{}\n{}\n{}\n{}",
        fields.method, fields.path_and_query, fields.timestamp_unix_seconds, nonce_canonical
    ))
}

fn validate_method_v2(method: &str) -> Result<(), DeviceRequestProofErrorV2> {
    if method.is_empty()
        || method.len() > DEVICE_REQUEST_PROOF_MAX_METHOD_CHARS_V2
        || !method
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte == b'-')
    {
        return Err(DeviceRequestProofErrorV2::Malformed("method"));
    }
    Ok(())
}

fn validate_path_and_query_v2(path_and_query: &str) -> Result<(), DeviceRequestProofErrorV2> {
    if path_and_query.is_empty()
        || path_and_query.len() > DEVICE_REQUEST_PROOF_MAX_PATH_CHARS_V2
        || !path_and_query.starts_with('/')
        || !path_and_query
            .bytes()
            .all(|byte| (0x21..=0x7e).contains(&byte))
    {
        return Err(DeviceRequestProofErrorV2::Malformed("pathAndQuery"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preimage_is_domain_separated_and_line_delimited() {
        let nonce = encode_base64url_v2(&[0xAB; DEVICE_REQUEST_PROOF_NONCE_BYTES_V2]);
        let preimage = device_request_proof_preimage_v2(&DeviceRequestProofFieldsV2 {
            method: "POST",
            path_and_query: "/api/messaging/e2e/history-backup?deviceUuid=abc",
            timestamp_unix_seconds: 1_800_000_000,
            nonce_base64_url: &nonce,
        })
        .expect("valid preimage");
        assert_eq!(
            preimage,
            format!(
                "flora.fscp.v2.device-request-proof.v1\nPOST\n/api/messaging/e2e/history-backup?deviceUuid=abc\n1800000000\n{nonce}"
            )
        );
    }

    #[test]
    fn malformed_fields_are_rejected() {
        let nonce = encode_base64url_v2(&[1; DEVICE_REQUEST_PROOF_NONCE_BYTES_V2]);
        let valid = DeviceRequestProofFieldsV2 {
            method: "GET",
            path_and_query: "/api/messaging/unread-count",
            timestamp_unix_seconds: 1,
            nonce_base64_url: &nonce,
        };
        assert!(device_request_proof_preimage_v2(&valid).is_ok());

        for fields in [
            DeviceRequestProofFieldsV2 {
                method: "get",
                ..valid
            },
            DeviceRequestProofFieldsV2 {
                method: "",
                ..valid
            },
            DeviceRequestProofFieldsV2 {
                path_and_query: "api/messaging/unread-count",
                ..valid
            },
            DeviceRequestProofFieldsV2 {
                path_and_query: "/api/messaging/unread-count\nx",
                ..valid
            },
            DeviceRequestProofFieldsV2 {
                path_and_query: "/api/messaging/unread count",
                ..valid
            },
            DeviceRequestProofFieldsV2 {
                nonce_base64_url: "AAAA",
                ..valid
            },
            DeviceRequestProofFieldsV2 {
                nonce_base64_url: "AAAAAAAAAAAAAAAAAAAAAA==",
                ..valid
            },
        ] {
            assert!(device_request_proof_preimage_v2(&fields).is_err());
        }
    }

    #[test]
    fn header_round_trips_and_refuses_open_shapes() {
        let nonce = encode_base64url_v2(&[0xAB; DEVICE_REQUEST_PROOF_NONCE_BYTES_V2]);
        let header = DeviceRequestProofHeaderV2 {
            device_uuid: "7f6f0c6a-6d7e-4d6a-9a51-2f6e6d3f0a10".to_owned(),
            timestamp_unix_seconds: 1_800_000_000,
            nonce_base64_url: nonce.clone(),
            ed25519_signature_base64_url: "ed-signature".to_owned(),
            ml_dsa65_signature_base64_url: "ml-signature".to_owned(),
        };
        let raw = header.to_json();
        assert_eq!(parse_device_request_proof_header_v2(&raw), Ok(header));

        let mut open = serde_json::from_str::<serde_json::Value>(&raw).expect("json");
        open.as_object_mut()
            .expect("object")
            .insert("extra".to_owned(), serde_json::Value::Bool(true));
        assert!(parse_device_request_proof_header_v2(&open.to_string()).is_err());

        let mut missing = serde_json::from_str::<serde_json::Value>(&raw).expect("json");
        missing
            .as_object_mut()
            .expect("object")
            .remove("ed25519SignatureBase64Url");
        assert!(parse_device_request_proof_header_v2(&missing.to_string()).is_err());

        let mut short_nonce = serde_json::from_str::<serde_json::Value>(&raw).expect("json");
        short_nonce["nonceBase64Url"] = serde_json::Value::String("AAAA".to_owned());
        assert!(parse_device_request_proof_header_v2(&short_nonce.to_string()).is_err());
        let mut string_timestamp = serde_json::from_str::<serde_json::Value>(&raw).expect("json");
        string_timestamp["timestampUnixSeconds"] = serde_json::Value::String("1".to_owned());
        assert!(parse_device_request_proof_header_v2(&string_timestamp.to_string()).is_err());
        let mut empty_signature = serde_json::from_str::<serde_json::Value>(&raw).expect("json");
        empty_signature["mlDsa65SignatureBase64Url"] = serde_json::Value::String(String::new());
        assert!(parse_device_request_proof_header_v2(&empty_signature.to_string()).is_err());
    }
}
