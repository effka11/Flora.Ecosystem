//! FCS-2 identifier derivation (spec §3.2, §4, §7.6, §8).

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// `deviceKeyId = UUIDv5(FLORA_NAMESPACE_DNS_SCOPE, "flora.fscp.v2.device-key|...")`.
pub fn device_key_id_v2(user_uuid: &Uuid, device_uuid: &Uuid, key_epoch_id: &Uuid) -> Uuid {
    crate::uuid_v5_name(&format!(
        "flora.fscp.v2.device-key|{user_uuid}|{device_uuid}|{key_epoch_id}"
    ))
}

/// DM `conversationUuid = UUIDv5(namespace, "<minUuid>|<maxUuid>|fscp-dm-v1")`.
pub fn conversation_uuid_dm_v2(user_uuid_a: &Uuid, user_uuid_b: &Uuid) -> Uuid {
    let first = user_uuid_a.to_string();
    let second = user_uuid_b.to_string();
    let (low, high) = if first <= second {
        (first, second)
    } else {
        (second, first)
    };
    crate::uuid_v5_name(&format!("{low}|{high}|fscp-dm-v1"))
}

/// `sessionId = base64url(SHA-256("flora.fscp.v2.session-id" || transcript))`.
pub fn session_id_v2(transcript: &[u8]) -> Result<String, String> {
    if transcript.len() != 32 {
        return Err("FCS-2 sessionId: transcript must be 32 bytes".into());
    }
    let mut digest = Sha256::new();
    digest.update(b"flora.fscp.v2.session-id");
    digest.update(transcript);
    Ok(encode_base64url_v2(&digest.finalize()))
}

/// Strict base64url without padding.
pub fn encode_base64url_v2(value: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(value)
}

/// Strict base64url decoder: padding and non-canonical alphabets are rejected.
pub fn decode_base64url_strict_v2(value: &str) -> Result<Vec<u8>, String> {
    if value.contains('=') {
        return Err("FCS-2 base64url: padding is not allowed".into());
    }
    URL_SAFE_NO_PAD
        .decode(value)
        .map_err(|_| "FCS-2 base64url: invalid encoding".to_string())
}
