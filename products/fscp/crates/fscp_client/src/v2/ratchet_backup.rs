//! Ratchet-state JSON shape for key backup v2 (`fscp_v2.md` §10.1).
//!
//! Shape only: this module serializes and restores the §10.1 `ratchetState`
//! object and enforces its size limit. Backup envelopes, CAS/merge, pruning and
//! the epoch/key-epoch set are `FCS2-3b-2`; persistence is the caller's.
//!
//! `dhPeerPublic` is serialized as a value because the Double Ratchet state
//! always has a remote key after PQXDH. Restoring a `null` peer key is rejected
//! until a state representation without a peer exists.

use fscp_core::v2::{canonical_json_v2_bytes, decode_base64url_strict_v2, encode_base64url_v2};
use fscp_crypto::v2::{ChainKey, MessageKey, RootKey, X25519PublicKey, X25519SecretKey};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::v2::error::StateBackupError;
use crate::v2::ratchet::RatchetStatePartsV2;
use crate::v2::session::{FscpV2SessionRole, FscpV2SessionState};

/// Maximum encoded `ratchetStateBase64Url` bytes (§10.1/§18).
pub const FSCP_V2_MAX_SESSION_STATE_BYTES: usize = 98_304;

const STATE_OBJECT_KEYS: &[&str] = &[
    "dhPeerPublic",
    "dhSelfPrivate",
    "dhSelfPublic",
    "initiatorDeviceUuid",
    "initiatorKeyEpochId",
    "pn",
    "recvChainKey",
    "recvN",
    "responderKeyEpochId",
    "rootKey",
    "sendChainKey",
    "sendN",
    "sessionIdBase64Url",
    "skipped",
    "version",
];
const SKIPPED_KEYS: &[&str] = &["dhPublic", "messageKey", "n"];

impl FscpV2SessionState {
    /// §10.1 `state` object (without the backup record around it).
    ///
    /// # Errors
    ///
    /// [`StateBackupError::Malformed`] when the state cannot be canonicalized.
    pub fn ratchet_state_json_v2(&self) -> Result<Value, StateBackupError> {
        let parts = self.ratchet().export_parts_v2();
        let local_public = parts.local_secret_key.public_key();
        let mut skipped = parts.skipped;
        skipped.sort_by_key(|(dh_public, n, _)| (*dh_public, *n));
        let skipped: Vec<Value> = skipped
            .iter()
            .map(|(dh_public, n, key)| {
                json!({
                    "dhPublic": encode_base64url_v2(dh_public),
                    "n": n,
                    "messageKey": encode_base64url_v2(key.as_bytes()),
                })
            })
            .collect();
        let state = json!({
            "version": 2,
            "sessionIdBase64Url": self.session_id(),
            "initiatorDeviceUuid": self.initiator_device_uuid().to_string(),
            "initiatorKeyEpochId": self.key_epoch_id_for(FscpV2SessionRole::Initiator).to_string(),
            "responderKeyEpochId": self.key_epoch_id_for(FscpV2SessionRole::Responder).to_string(),
            "rootKey": encode_base64url_v2(parts.root_key.as_bytes()),
            "dhSelfPrivate": encode_base64url_v2(parts.local_secret_key.as_bytes()),
            "dhSelfPublic": encode_base64url_v2(local_public.as_bytes()),
            "dhPeerPublic": encode_base64url_v2(parts.remote_public.as_bytes()),
            "sendChainKey": parts
                .sending_chain_key
                .as_ref()
                .map(|key| encode_base64url_v2(key.as_bytes())),
            "recvChainKey": parts
                .receiving_chain_key
                .as_ref()
                .map(|key| encode_base64url_v2(key.as_bytes())),
            "sendN": parts.send_n,
            "recvN": parts.recv_n,
            "pn": parts.previous_send_n,
            "skipped": skipped,
        });
        canonical_json_v2_bytes(&state)
            .map_err(|_| StateBackupError::Malformed("state has no canonical JSON form"))?;
        Ok(state)
    }

    /// `ratchetStateBase64Url = b64u(canonicalJson(state))`, bounded by §10.1.
    ///
    /// # Errors
    ///
    /// [`StateBackupError::TooLarge`] above 96 KiB encoded.
    pub fn ratchet_state_base64url_v2(&self) -> Result<String, StateBackupError> {
        let state = self.ratchet_state_json_v2()?;
        let canonical = canonical_json_v2_bytes(&state)
            .map_err(|_| StateBackupError::Malformed("state has no canonical JSON form"))?;
        let encoded = encode_base64url_v2(&canonical);
        if encoded.len() > FSCP_V2_MAX_SESSION_STATE_BYTES {
            return Err(StateBackupError::TooLarge);
        }
        Ok(encoded)
    }
}

/// Parsed fields of one §10.1 `state` object before a direction is chosen.
struct ParsedRatchetStateV2 {
    session_id: String,
    initiator_device_uuid: Uuid,
    initiator_key_epoch_id: Uuid,
    responder_key_epoch_id: Uuid,
    parts: RatchetStatePartsV2,
}

impl ParsedRatchetStateV2 {
    fn parse(state: &Value) -> Result<Self, StateBackupError> {
        let object = state
            .as_object()
            .ok_or(StateBackupError::Malformed("state must be an object"))?;
        require_exact_keys(object, STATE_OBJECT_KEYS)?;

        if integer(object, "version")? != 2 {
            return Err(StateBackupError::Malformed("version must be 2"));
        }
        let session_id = string(object, "sessionIdBase64Url")?.to_string();
        if decode_base64url_strict_v2(&session_id)
            .map_err(|_| StateBackupError::Malformed("sessionIdBase64Url is not base64url"))?
            .len()
            != 32
        {
            return Err(StateBackupError::Malformed(
                "sessionIdBase64Url must decode to 32 bytes",
            ));
        }
        let initiator_device_uuid = uuid_field(object, "initiatorDeviceUuid")?;
        let initiator_key_epoch_id = uuid_field(object, "initiatorKeyEpochId")?;
        let responder_key_epoch_id = uuid_field(object, "responderKeyEpochId")?;

        let root_key = RootKey::from_bytes(fixed_base64url::<32>(object, "rootKey")?);
        let local_secret_key =
            X25519SecretKey::from_bytes(fixed_base64url::<32>(object, "dhSelfPrivate")?);
        let dh_self_public = fixed_base64url::<32>(object, "dhSelfPublic")?;
        if local_secret_key.public_key().as_bytes() != &dh_self_public {
            return Err(StateBackupError::SelfKeyMismatch);
        }
        let dh_peer_public = match object.get("dhPeerPublic") {
            Some(Value::String(_)) => {
                X25519PublicKey::from_bytes(fixed_base64url::<32>(object, "dhPeerPublic")?)
            }
            _ => {
                return Err(StateBackupError::Malformed(
                    "dhPeerPublic must be present for a ready session",
                ));
            }
        };
        let sending_chain_key =
            optional_fixed_base64url::<32>(object, "sendChainKey")?.map(ChainKey::from_bytes);
        let receiving_chain_key =
            optional_fixed_base64url::<32>(object, "recvChainKey")?.map(ChainKey::from_bytes);
        let send_n = counter(object, "sendN")?;
        let recv_n = counter(object, "recvN")?;
        let previous_send_n = counter(object, "pn")?;

        let skipped_value = object
            .get("skipped")
            .and_then(Value::as_array)
            .ok_or(StateBackupError::Malformed("skipped must be an array"))?;
        let mut skipped: Vec<([u8; 32], u32, MessageKey)> = Vec::with_capacity(skipped_value.len());
        for entry in skipped_value {
            let entry = entry.as_object().ok_or(StateBackupError::Malformed(
                "skipped entry must be an object",
            ))?;
            require_exact_keys(entry, SKIPPED_KEYS)?;
            let dh_public = fixed_base64url::<32>(entry, "dhPublic")?;
            let n = counter(entry, "n")?;
            let message_key = MessageKey::from_bytes(fixed_base64url::<32>(entry, "messageKey")?);
            skipped.push((dh_public, n, message_key));
        }

        Ok(Self {
            session_id,
            initiator_device_uuid,
            initiator_key_epoch_id,
            responder_key_epoch_id,
            parts: RatchetStatePartsV2 {
                root_key,
                sending_chain_key,
                receiving_chain_key,
                local_secret_key,
                remote_public: dh_peer_public,
                send_n,
                recv_n,
                previous_send_n,
                skipped,
            },
        })
    }

    fn into_session(self, role: FscpV2SessionRole) -> Result<FscpV2SessionState, StateBackupError> {
        let ratchet = crate::v2::ratchet::RatchetState::from_parts_v2(self.session_id, self.parts)?;
        Ok(FscpV2SessionState::from_restored_ratchet(
            ratchet,
            self.initiator_device_uuid,
            self.initiator_key_epoch_id,
            self.responder_key_epoch_id,
            role,
        ))
    }
}

/// Restore a `ready` session from the §10.1 `state` object.
///
/// `own_device_uuid` comes from the enclosing `conversationSessions[]` record
/// and decides the direction: the initiator device is the initiator. Two
/// accounts of one browser or installation can share a device id, so a session
/// whose direction is already known restores through
/// [`restore_session_from_ratchet_state_with_role_v2`] instead.
///
/// # Errors
///
/// [`StateBackupError`] for any missing/malformed field, a self-key mismatch,
/// duplicate skipped positions or a limit violation.
pub fn restore_session_from_ratchet_state_v2(
    state: &Value,
    own_device_uuid: Uuid,
) -> Result<FscpV2SessionState, StateBackupError> {
    let parsed = ParsedRatchetStateV2::parse(state)?;
    let role = if parsed.initiator_device_uuid == own_device_uuid {
        FscpV2SessionRole::Initiator
    } else {
        FscpV2SessionRole::Responder
    };
    parsed.into_session(role)
}

/// Restore a `ready` session with an explicit direction.
///
/// Same validation as [`restore_session_from_ratchet_state_v2`]; the direction
/// is supplied by the owning session record because
/// `initiatorDeviceUuid == ownDeviceUuid` cannot tell the initiator from a
/// responder of another account enrolled under the same device id.
///
/// # Errors
///
/// The same errors as [`restore_session_from_ratchet_state_v2`].
pub fn restore_session_from_ratchet_state_with_role_v2(
    state: &Value,
    role: FscpV2SessionRole,
) -> Result<FscpV2SessionState, StateBackupError> {
    ParsedRatchetStateV2::parse(state)?.into_session(role)
}

fn require_exact_keys(
    object: &Map<String, Value>,
    allowed: &[&str],
) -> Result<(), StateBackupError> {
    if object.len() != allowed.len() || !object.keys().all(|key| allowed.contains(&key.as_str())) {
        return Err(StateBackupError::Malformed(
            "state has unknown or missing fields",
        ));
    }
    Ok(())
}

fn string<'a>(
    object: &'a Map<String, Value>,
    field: &'static str,
) -> Result<&'a str, StateBackupError> {
    object
        .get(field)
        .and_then(Value::as_str)
        .ok_or(StateBackupError::Malformed("field must be a string"))
}

fn integer(object: &Map<String, Value>, field: &'static str) -> Result<u64, StateBackupError> {
    object
        .get(field)
        .and_then(Value::as_u64)
        .ok_or(StateBackupError::Malformed(
            "field must be a non-negative integer",
        ))
}

fn counter(object: &Map<String, Value>, field: &'static str) -> Result<u32, StateBackupError> {
    u32::try_from(integer(object, field)?)
        .map_err(|_| StateBackupError::Malformed("counter exceeds u32"))
}

fn uuid_field(object: &Map<String, Value>, field: &'static str) -> Result<Uuid, StateBackupError> {
    let raw = string(object, field)?;
    let parsed = Uuid::parse_str(raw).map_err(|_| StateBackupError::Malformed("invalid UUID"))?;
    if parsed.to_string() != raw || parsed.get_version_num() != 4 {
        return Err(StateBackupError::Malformed(
            "UUID must be a lowercase canonical UUIDv4",
        ));
    }
    Ok(parsed)
}

fn fixed_base64url<const N: usize>(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<[u8; N], StateBackupError> {
    let raw = string(object, field)?;
    let decoded = decode_base64url_strict_v2(raw)
        .map_err(|_| StateBackupError::Malformed("invalid base64url"))?;
    decoded
        .try_into()
        .map_err(|_| StateBackupError::Malformed("base64url field has the wrong length"))
}

fn optional_fixed_base64url<const N: usize>(
    object: &Map<String, Value>,
    field: &'static str,
) -> Result<Option<[u8; N]>, StateBackupError> {
    match object.get(field) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(_)) => Ok(Some(fixed_base64url::<N>(object, field)?)),
        _ => Err(StateBackupError::Malformed(
            "field must be base64url or null",
        )),
    }
}
