#![forbid(unsafe_code)]
//! FCS-2 (`fscp2:`) chat profile for the `chat` route group.
//!
//! Mirrors the Android/Next v2 lifecycle over the Rust `flora-client-web` FCS-2
//! surface: one durable sealed store per owner (`social.web.v2:<owner>`, with
//! the legacy single-slot namespace migrated on open), automatic device
//! provisioning, first-epoch bootstrap from the sign-in password, v2 DM send
//! (device list, pre-key lease, handshake, upload) and v2 receive/decrypt.
//!
//! The byte-critical work stays in the FCS-2 kernel behind `flora-client-web`;
//! this module only maps the bridge-authorized HTTP routes onto the facade and
//! projects the opened v2 plaintext onto the existing chat render model.
//! Nothing here decrypts history on the server, logs secrets or weakens a
//! verification: the account password travels only into the sealed backup
//! request and is zeroized by its owner.

use serde_json::{Value, json};
use uuid::Uuid;

use crate::chat;

/// Origin namespace of the sealed v2 store, matching the Next client's
/// `FSCP_V2_PRODUCTION_PROFILE_ID`.
pub const V2_PROFILE_ID: &str = "social.web.v2";
/// Origin namespace of the sealed local plaintext cache (v2 history backup is
/// not available to the Rust profile, so opened wires are remembered locally).
pub const HISTORY_CACHE_PROFILE_ID: &str = "social.web.v2.history";
/// Format version of the sealed plaintext cache payload.
#[cfg(target_arch = "wasm32")]
const HISTORY_CACHE_VERSION: u32 = 1;
/// Per-owner cap of cached opened wires.
#[cfg(target_arch = "wasm32")]
const HISTORY_CACHE_MAX_ENTRIES: usize = 512;
/// Cap of one cached plaintext value, characters of compact JSON.
#[cfg(target_arch = "wasm32")]
const HISTORY_CACHE_MAX_VALUE_CHARS: usize = 16_384;
/// First backoff step of a transport retry, milliseconds (doubles per attempt).
#[cfg(target_arch = "wasm32")]
const TRANSPORT_RETRY_BACKOFF_MS: i32 = 300;
/// Per-browser (legacy browser-wide) v2 device identifier
/// (`flora.fscp.v2.deviceUuid`).
pub const DEVICE_UUID_STORAGE_KEY: &str = "flora.fscp.v2.deviceUuid";
/// One-time pre-key pool size of a new web enrollment (same as mobile/Next).
pub const ENROLL_ONE_TIME_PREKEY_COUNT: usize = 16;
/// Protocol cap of active devices per epoch.
pub const MAX_ACTIVE_DEVICES: usize = 16;
/// Wire prefix of the FCS-2 envelope.
const FSCP2_PREFIX: &str = "fscp2:";
/// Wire characters cap (`FSCP_V2_MAX_WIRE_CHARS`).
const MAX_WIRE_CHARS: usize = 300_000;
/// Server code of a denied pre-key lease: fall back to the published bundle.
#[cfg(target_arch = "wasm32")]
const PREKEY_LEASE_INVALID_CODE: &str = "messaging.e2e.devices.prekey_lease_request_invalid";
/// Server code of a bundle revision conflict.
#[cfg(target_arch = "wasm32")]
const BUNDLE_REVISION_CONFLICT_CODE: &str = "messaging.e2e.devices.bundle_revision_conflict";
/// Server code: the persisted recipient set is stale, rebuild under a new id.
#[cfg(target_arch = "wasm32")]
const WIRE_RECIPIENTS_INCOMPLETE_CODE: &str = "messaging.e2e.wire.recipients_incomplete";
/// Server code: a leased one-time pre-key expired, rebuild under a new id.
#[cfg(target_arch = "wasm32")]
const WIRE_PREKEY_LEASE_EXPIRED_CODE: &str = "messaging.e2e.wire.prekey_lease_expired";
/// Server code: the same messageUuid was stored with different bytes.
#[cfg(target_arch = "wasm32")]
const WIRE_MESSAGE_UUID_CONFLICT_CODE: &str = "messaging.e2e.wire.message_uuid_conflict";
/// Transport retries of one stored wire after the first upload attempt.
#[cfg(target_arch = "wasm32")]
const MAX_TRANSPORT_RETRIES: u32 = 2;
/// Fresh compositions allowed after a stale recipient set.
#[cfg(target_arch = "wasm32")]
const MAX_REBUILDS: u32 = 2;
/// TTL of the cached sender device-list read, milliseconds.
#[cfg(target_arch = "wasm32")]
const SENDER_FACTS_TTL_MS: f64 = 60_000.0;
/// Origin namespace of the sealed history-backup key material (the derived `historyKey` + `kdf`,
/// never the password; `fscp_v2.md` §10.5 client cache).
#[cfg(target_arch = "wasm32")]
const HISTORY_KEY_PROFILE_ID: &str = "social.web.v2.history-key";
/// Minimum gap between lookup-triggered history-backup syncs for one owner, milliseconds.
#[cfg(target_arch = "wasm32")]
const HISTORY_LOOKUP_SYNC_THROTTLE_MS: f64 = 5_000.0;
/// Retries of one history-backup merge after a `409 revision_conflict`.
#[cfg(target_arch = "wasm32")]
const HISTORY_MERGE_CONFLICT_RETRIES: u32 = 3;
/// Cap of captured entries waiting for the next history-backup flush.
#[cfg(target_arch = "wasm32")]
const HISTORY_PENDING_MAX_ENTRIES: usize = 512;
/// Bounded wait for an in-flight history sync before a lookup gives up, milliseconds.
#[cfg(target_arch = "wasm32")]
const HISTORY_SYNC_WAIT_MS: i32 = 50;
/// Poll attempts of that wait (5 s total) so a slow sync still resolves the lookup.
#[cfg(target_arch = "wasm32")]
const HISTORY_SYNC_WAIT_ATTEMPTS: u32 = 100;

/// `trim().to_lowercase()`: the account-id comparison rule of the FSCP path.
#[must_use]
pub fn normalize_id(raw: &str) -> String {
    raw.trim().to_ascii_lowercase()
}

/// Canonical lowercase hyphenated UUID, or `None` for any other spelling.
#[must_use]
pub fn normalize_uuid(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() != 36 {
        return None;
    }
    let parsed = Uuid::parse_str(trimmed).ok()?;
    let canonical = parsed.hyphenated().to_string();
    trimmed
        .eq_ignore_ascii_case(&canonical)
        .then_some(canonical)
}

/// Canonical lowercase UUIDv4, or `None` for any other version or spelling.
///
/// The FCS-2 kernel pins UUIDv4 for protocol ids (the ratchet state backup
/// rejects a v7 `initiatorDeviceUuid`/epoch), so every generated id uses v4
/// like Next `crypto.randomUUID()` and Android `FscpV2DeviceIdentity`.
#[must_use]
pub fn canonical_v4_uuid(raw: &str) -> Option<String> {
    let canonical = normalize_uuid(raw)?;
    let parsed = Uuid::parse_str(&canonical).ok()?;
    (parsed.get_version_num() == 4).then_some(canonical)
}

/// Sealed-store namespace of one owner inside the messaging origin.
///
/// The legacy namespace ([`V2_PROFILE_ID`]) held one envelope for the whole
/// origin, so another account displaced it on open; every owner now gets its
/// own slot and its own non-extractable DEK, like Android keeps one sealed
/// store per owner (`store_of(owner)`).
#[must_use]
pub fn owner_store_profile_id(owner: &str) -> String {
    format!("{V2_PROFILE_ID}:{}", normalize_id(owner))
}

/// Per-owner browser device-id key; the legacy browser-wide
/// [`DEVICE_UUID_STORAGE_KEY`] stays the fallback for accounts that never hit a
/// lost-material recovery.
#[must_use]
pub fn owner_device_uuid_key(owner: &str) -> String {
    format!("{DEVICE_UUID_STORAGE_KEY}:{}", normalize_id(owner))
}

/// True when the server still holds this browser's device row (`active` or
/// `pending`) while the sealed local material is gone.
///
/// An active device bundle cannot swap its device keys, so the browser must
/// enroll under a fresh device id instead of failing the unlock.
#[must_use]
pub fn device_row_without_local_material(had_local: bool, status: Option<&str>) -> bool {
    !had_local && matches!(status, Some("active" | "pending"))
}

/// Sender pair a `fscp2:` wire carries as top-level facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireSenderFacts {
    /// Sender account from the wire.
    pub sender_user_uuid: String,
    /// Sender device from the wire.
    pub sender_device_uuid: String,
}

/// Reads `senderUserUuid`/`senderDeviceUuid` from the unpadded base64url body
/// of an `fscp2:` wire; `None` for anything that is not a v2 envelope object.
#[must_use]
pub fn wire_sender_facts(wire: &str) -> Option<WireSenderFacts> {
    let trimmed = wire.trim();
    if trimmed.chars().count() > MAX_WIRE_CHARS {
        return None;
    }
    let body = trimmed.strip_prefix(FSCP2_PREFIX)?;
    let body = body.trim_end_matches('=');
    if body.is_empty() {
        return None;
    }
    let bytes = flora_client_web::fscp_profile::base64url::decode(body).ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    let object = value.as_object()?;
    let user = object.get("senderUserUuid")?.as_str()?.trim();
    let device = object.get("senderDeviceUuid")?.as_str()?.trim();
    if user.is_empty() || device.is_empty() {
        return None;
    }
    Some(WireSenderFacts {
        sender_user_uuid: user.to_string(),
        sender_device_uuid: device.to_string(),
    })
}

/// Projects one opened v2 plaintext onto the chat render model.
///
/// Text blocks are joined by `\n`; a v2 media block (§11 secretstream
/// descriptor) is not decoded by the Rust web profile yet and renders the
/// localized attachment label through `has_media`.
#[must_use]
pub fn v2_plaintext_message(value: &Value) -> Option<chat::DecryptedMessage> {
    let object = value.as_object()?;
    if object.get("type").and_then(Value::as_str) != Some("blocks") {
        return None;
    }
    let blocks = object.get("blocks")?.as_array()?;
    let mut texts: Vec<String> = Vec::new();
    let mut has_media = false;
    for block in blocks {
        let Some(record) = block.as_object() else {
            continue;
        };
        match record.get("kind").and_then(Value::as_str) {
            Some("text") => {
                if let Some(body) = record.get("body").and_then(Value::as_str) {
                    texts.push(body.to_string());
                }
            }
            Some(_) => has_media = true,
            None => {}
        }
    }
    Some(chat::DecryptedMessage {
        text: texts.join("\n").trim().to_string(),
        voice: None,
        images: Vec::new(),
        video: None,
        has_media,
    })
}

/// The v2 plaintext of one sent text message (§6.2 root).
#[must_use]
pub fn text_plaintext_json(text: &str, created_at: &str) -> Value {
    json!({
        "type": "blocks",
        "version": 2,
        "blocks": [{ "kind": "text", "body": text }],
        "clientCreatedAt": created_at,
        "frankingKeyBase64Url": Value::Null,
    })
}

/// One active device of a user's current primary epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserDevice {
    /// Device id (canonical UUID).
    pub device_uuid: String,
    /// `deviceKeyId` of the device (canonical UUID).
    pub device_key_id: String,
}

/// Parsed `GET .../e2e/users/{userUuid}/devices` response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserDevices {
    /// Current primary epoch, `None` before the first v2 epoch.
    pub primary_key_epoch_id: Option<String>,
    /// Active devices of that epoch.
    pub devices: Vec<UserDevice>,
}

/// Parses and validates the device list (`primaryKeyEpochId` + ≤16 UUID devices).
#[must_use]
pub fn parse_user_devices(value: &Value) -> Option<UserDevices> {
    let object = value.as_object()?;
    let primary_key_epoch_id = match object.get("primaryKeyEpochId") {
        None | Some(Value::Null) => None,
        Some(Value::String(raw)) => Some(normalize_uuid(raw)?),
        Some(_) => return None,
    };
    let devices_raw = object.get("devices")?.as_array()?;
    if devices_raw.len() > MAX_ACTIVE_DEVICES {
        return None;
    }
    let mut devices = Vec::with_capacity(devices_raw.len());
    for entry in devices_raw {
        let entry = entry.as_object()?;
        let device_uuid = normalize_uuid(entry.get("deviceUuid")?.as_str()?)?;
        let device_key_id = normalize_uuid(entry.get("deviceKeyId")?.as_str()?)?;
        devices.push(UserDevice {
            device_uuid,
            device_key_id,
        });
    }
    Some(UserDevices {
        primary_key_epoch_id,
        devices,
    })
}

/// One stored device bundle plus its registry lifecycle status.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceBundleRead {
    /// `pending`, `active` or `revoked`.
    pub status: String,
    /// Published bundle object.
    pub bundle: Value,
}

/// Parses the closed `{ status, bundle }` device bundle response.
#[must_use]
pub fn parse_device_bundle(value: &Value) -> Option<DeviceBundleRead> {
    let object = value.as_object()?;
    if object.len() != 2 || !object.contains_key("status") || !object.contains_key("bundle") {
        return None;
    }
    let status = object.get("status")?.as_str()?;
    if !matches!(status, "pending" | "active" | "revoked") {
        return None;
    }
    let bundle = object.get("bundle")?.as_object()?;
    Some(DeviceBundleRead {
        status: status.to_string(),
        bundle: Value::Object(bundle.clone()),
    })
}

/// `deviceUuid`/`deviceKeyId`/`keyEpochId` of a stored device bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleIds {
    /// `deviceUuid`.
    pub device_uuid: String,
    /// `deviceKeyId`.
    pub device_key_id: String,
    /// `keyEpochId`.
    pub key_epoch_id: String,
}

/// Extracts the three ids of a device bundle as canonical lowercase UUIDs.
#[must_use]
pub fn bundle_ids(bundle: &Value) -> Option<BundleIds> {
    let object = bundle.as_object()?;
    Some(BundleIds {
        device_uuid: normalize_uuid(object.get("deviceUuid")?.as_str()?)?,
        device_key_id: normalize_uuid(object.get("deviceKeyId")?.as_str()?)?,
        key_epoch_id: normalize_uuid(object.get("keyEpochId")?.as_str()?)?,
    })
}

fn bundle_normalized_id(bundle: &Value, field: &str) -> Option<String> {
    let raw = bundle.as_object()?.get(field)?.as_str()?.trim();
    (!raw.is_empty()).then(|| normalize_id(raw))
}

/// Checks that a recipient bundle names exactly the requested trust fields.
#[must_use]
pub fn verify_bundle_identity(
    bundle: &Value,
    recipient_user_uuid: &str,
    device_uuid: &str,
    device_key_id: &str,
    key_epoch_id: &str,
) -> bool {
    bundle_normalized_id(bundle, "userUuid").as_deref()
        == Some(normalize_id(recipient_user_uuid).as_str())
        && bundle_normalized_id(bundle, "deviceUuid").as_deref()
            == Some(normalize_id(device_uuid).as_str())
        && bundle_normalized_id(bundle, "deviceKeyId").as_deref()
            == Some(normalize_id(device_key_id).as_str())
        && bundle_normalized_id(bundle, "keyEpochId").as_deref()
            == Some(normalize_id(key_epoch_id).as_str())
}

/// Parsed pre-key lease response.
#[derive(Debug, Clone, PartialEq)]
pub struct LeaseResponse {
    /// Published active bundle of the recipient device.
    pub device_key_bundle: Value,
    /// Device the lease is reserved by.
    pub reserved_by_device_uuid: String,
    /// ISO-8601 expiry of the lease.
    pub expires_at: String,
    /// Reserved one-time pre-key id.
    pub pre_key_id: String,
}

/// Parses the closed `{ deviceKeyBundle, lease }` lease response.
#[must_use]
pub fn parse_lease(value: &Value) -> Option<LeaseResponse> {
    let object = value.as_object()?;
    let bundle = object.get("deviceKeyBundle")?.as_object()?;
    let lease = object.get("lease")?.as_object()?;
    let non_blank = |field: &str| -> Option<String> {
        let raw = lease.get(field)?.as_str()?.trim();
        (!raw.is_empty()).then(|| raw.to_string())
    };
    non_blank("leaseId")?;
    Some(LeaseResponse {
        device_key_bundle: Value::Object(bundle.clone()),
        reserved_by_device_uuid: non_blank("reservedByDeviceUuid")?,
        expires_at: non_blank("expiresAt")?,
        pre_key_id: non_blank("preKeyId")?,
    })
}

/// Server error `code` of a non-2xx JSON body (`code` or `Code`), if any.
#[must_use]
pub fn error_code(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    let object = value.as_object()?;
    for key in ["code", "Code"] {
        if let Some(code) = object.get(key).and_then(Value::as_str) {
            let code = code.trim();
            if !code.is_empty() {
                return Some(code.to_string());
            }
        }
    }
    None
}

/// Parses the strict UTC `YYYY-MM-DDTHH:MM:SS[.fff]Z` timestamps of the v2 API.
#[must_use]
pub fn parse_iso8601_unix_seconds(value: &str) -> Option<i64> {
    let text = value.trim();
    if text.len() < 20 {
        return None;
    }
    let bytes = text.as_bytes();
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || (bytes[10] != b'T' && bytes[10] != b't')
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let year: i64 = text.get(0..4)?.parse().ok()?;
    let month: u32 = text.get(5..7)?.parse().ok()?;
    let day: u32 = text.get(8..10)?.parse().ok()?;
    let hour: i64 = text.get(11..13)?.parse().ok()?;
    let minute: i64 = text.get(14..16)?.parse().ok()?;
    let second: i64 = text.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=60).contains(&second)
    {
        return None;
    }
    let rest = &text[19..];
    let rest = if let Some(frac) = rest.strip_prefix('.') {
        let digits = frac.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        &frac[digits..]
    } else {
        rest
    };
    let offset_seconds = match rest {
        "Z" | "z" => 0,
        other if other.len() == 6 && (other.starts_with('+') || other.starts_with('-')) => {
            if other.as_bytes()[3] != b':' {
                return None;
            }
            let sign = if other.starts_with('-') { -1 } else { 1 };
            let hours: i64 = other.get(1..3)?.parse().ok()?;
            let minutes: i64 = other.get(4..6)?.parse().ok()?;
            sign * (hours * 3600 + minutes * 60)
        }
        _ => return None,
    };
    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3600 + minute * 60 + second - offset_seconds)
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(target_arch = "wasm32")]
pub use platform::{
    SendOutcome, V2Session, V2Unlock, clear_session, clear_store_profile, decrypt_preview,
    decrypt_thread, forget_runtime, has_session, send_text, unlock,
};

#[cfg(target_arch = "wasm32")]
mod platform {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    use flora_client_web::fscp_profile::SecureRandom;
    use flora_client_web::fscp_profile::base64url;
    use flora_client_web::web::fscp_transport::JsTransport;
    use flora_client_web::web::{
        FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS, IdbV2Vault, SealedV2Platform, V2StatePlatform,
        WebCryptoV2Sealer, WebFscpV2FacadeError, WebFscpV2Store, WebSecureRandom, WebV2BackupApi,
        WebV2BootstrapOutcomeV2, WebV2BootstrapRequestV2, WebV2EpochApi, WebV2MaterialSpec,
        WebV2ReceiveRequest, WebV2RestoreBackupRequest, WebV2SendAttemptOutcome, WebV2SendRequest,
        WebV2SendRetryActionKind, WebV2SenderDeviceStatus, bootstrap_epoch_with, clear_v2_store,
        fscp_v2_history as hb, restore_key_backup_with_api, web_v2_platform,
    };
    use serde_json::{Map, Value, json};
    use uuid::Uuid;
    use zeroize::Zeroizing;

    use super::{
        BUNDLE_REVISION_CONFLICT_CODE, DEVICE_UUID_STORAGE_KEY, ENROLL_ONE_TIME_PREKEY_COUNT,
        FSCP2_PREFIX, HISTORY_CACHE_MAX_ENTRIES, HISTORY_CACHE_MAX_VALUE_CHARS,
        HISTORY_CACHE_PROFILE_ID, HISTORY_CACHE_VERSION, HISTORY_KEY_PROFILE_ID,
        HISTORY_LOOKUP_SYNC_THROTTLE_MS, HISTORY_MERGE_CONFLICT_RETRIES,
        HISTORY_PENDING_MAX_ENTRIES, HISTORY_SYNC_WAIT_ATTEMPTS, HISTORY_SYNC_WAIT_MS,
        MAX_REBUILDS, MAX_TRANSPORT_RETRIES, PREKEY_LEASE_INVALID_CODE, SENDER_FACTS_TTL_MS,
        TRANSPORT_RETRY_BACKOFF_MS, UserDevice, V2_PROFILE_ID, WIRE_MESSAGE_UUID_CONFLICT_CODE,
        WIRE_PREKEY_LEASE_EXPIRED_CODE, WIRE_RECIPIENTS_INCOMPLETE_CODE, bundle_ids,
        canonical_v4_uuid, device_row_without_local_material, error_code, normalize_id,
        normalize_uuid, owner_device_uuid_key, owner_store_profile_id, parse_device_bundle,
        parse_iso8601_unix_seconds, parse_lease, parse_user_devices, text_plaintext_json,
        v2_plaintext_message, verify_bundle_identity, wire_sender_facts,
    };
    use crate::chat;

    /// One open v2 device session bound to the current bridge document.
    #[derive(Clone)]
    pub struct V2Session {
        pub(crate) owner: String,
        store: Rc<WebFscpV2Store>,
    }

    /// Closed verdict of one unlock/provisioning pass.
    pub enum V2Unlock {
        /// Device material is active; the store is ready for send/receive.
        Ready(V2Session),
        /// The account password is required to restore or seal the backup.
        NeedsPassword,
        /// The key backup did not open with the supplied password (changed
        /// password, legacy passphrase or an unreadable record).
        BackupUnreadable,
        /// The account has no key backup to restore.
        NoBackup,
        /// This device is enrolled pending and waits for a trusted device.
        Pending,
        /// Account FSM `locked`/`active_new_epoch` needs the recovery flow.
        RecoveryRequired,
        /// Account FSM `recovering`/`rotating`: a retry later may succeed.
        Wait,
        /// Account is frozen.
        Frozen,
        /// No usable keys in this browser; stay quiet and readable.
        Unavailable,
        /// Terminal failure of the resolve.
        Failed,
    }

    /// Outcome of one send attempt.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum SendOutcome {
        /// The server accepted the wire.
        Sent,
        /// The bridge token is rejected; the caller ends the session.
        Unauthorized,
        /// The recipient account has no active encryption keys yet.
        PeerNoKeys,
        /// Any other failure.
        Failed,
    }

    #[derive(Clone)]
    struct CachedUserDevices {
        devices: super::UserDevices,
        expires_at_ms: f64,
    }

    /// One cached opened wire: its plaintext root and whether the wire already
    /// went through the durable checked receive. Preview-sourced entries are not
    /// durable and never bypass the checked receive of a thread read.
    #[derive(Clone)]
    struct CacheEntry {
        durable: bool,
        plaintext: Value,
    }

    type CachePlatform = SealedV2Platform<WebCryptoV2Sealer, IdbV2Vault>;

    struct HistoryCache {
        owner: String,
        platform: Rc<CachePlatform>,
        entries: Vec<(String, CacheEntry)>,
        dirty: bool,
    }

    /// Device-scoped history-backup v2 session state (`fscp_v2.md` §10.5).
    struct HistoryBackupState {
        owner: String,
        key_material: Option<hb::HistoryBackupKeyMaterialV2>,
        key_bytes: Option<Zeroizing<[u8; hb::HISTORY_KEY_BYTES_V2]>>,
        entries: HashMap<String, Value>,
        pending: Vec<hb::HistoryBackupEntryV2>,
        opened_revision: Option<u64>,
        key_loaded: bool,
        syncing: bool,
        last_lookup_sync_ms: f64,
    }

    thread_local! {
        static SESSION: RefCell<Option<V2Session>> = const { RefCell::new(None) };
        static ESTABLISHED: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
        static SENDER_FACTS: RefCell<HashMap<String, CachedUserDevices>> = RefCell::new(HashMap::new());
        static HISTORY: RefCell<Option<HistoryCache>> = const { RefCell::new(None) };
        static HISTORY_BACKUP: RefCell<Option<HistoryBackupState>> = const { RefCell::new(None) };
        static HISTORY_PASSWORD: RefCell<Option<(String, Zeroizing<String>)>> =
            const { RefCell::new(None) };
    }

    /// Whether a v2 session is open (composer and decrypt paths check it).
    #[must_use]
    pub fn has_session() -> bool {
        SESSION.with(|slot| slot.borrow().is_some())
    }

    /// Drops the in-memory v2 session and the decrypted wire cache; the sealed
    /// stores stay on disk.
    pub fn clear_session() {
        SESSION.with(|slot| *slot.borrow_mut() = None);
        clear_history_memory();
        clear_history_backup_memory();
    }

    /// Drops the session plus the in-memory session/sender-fact caches.
    pub fn forget_runtime() {
        clear_session();
        ESTABLISHED.with(|slot| slot.borrow_mut().clear());
        SENDER_FACTS.with(|slot| slot.borrow_mut().clear());
    }

    fn current_session() -> Option<V2Session> {
        SESSION.with(|slot| slot.borrow().clone())
    }

    /// Drops the plaintext caches of the messaging origin on logout; the sealed
    /// v2 stores are owner-scoped and survive the sign-out, like on Android.
    ///
    /// Another account opens its own namespace and cannot read this owner's
    /// store (every envelope is AAD-bound to its owner).
    pub async fn clear_store_profile() -> bool {
        clear_history_memory();
        clear_history_backup_memory();
        let cache = clear_v2_store(HISTORY_CACHE_PROFILE_ID).await.is_ok();
        let key = clear_v2_store(HISTORY_KEY_PROFILE_ID).await.is_ok();
        cache && key
    }

    fn clear_history_memory() {
        HISTORY.with(|slot| *slot.borrow_mut() = None);
    }

    /// Drops the in-memory history-backup state and the remembered account password; the sealed
    /// `historyKey` cache stays on disk until logout (`clear_store_profile`).
    fn clear_history_backup_memory() {
        HISTORY_BACKUP.with(|slot| *slot.borrow_mut() = None);
        HISTORY_PASSWORD.with(|slot| *slot.borrow_mut() = None);
    }

    /// Cache key of one wire: its bounded prefix (same prefix the own plaintext
    /// records use).
    fn wire_cache_key(wire: &str) -> String {
        wire.trim()
            .chars()
            .take(FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS)
            .collect()
    }

    fn parse_history_cache(bytes: &[u8]) -> Vec<(String, CacheEntry)> {
        let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
            return Vec::new();
        };
        if value.get("version").and_then(Value::as_u64) != Some(u64::from(HISTORY_CACHE_VERSION)) {
            return Vec::new();
        }
        let Some(entries) = value.get("entries").and_then(Value::as_array) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries {
            let Some(record) = entry.as_array() else {
                continue;
            };
            let (Some(key), Some(durable), Some(plaintext)) = (
                record.first().and_then(Value::as_str),
                record.get(1).and_then(Value::as_bool),
                record.get(2),
            ) else {
                continue;
            };
            if !plaintext.is_object() || key.is_empty() || out.len() >= HISTORY_CACHE_MAX_ENTRIES {
                continue;
            }
            out.push((
                key.to_string(),
                CacheEntry {
                    durable,
                    plaintext: plaintext.clone(),
                },
            ));
        }
        out
    }

    fn encode_history_cache(entries: &[(String, CacheEntry)]) -> Vec<u8> {
        let encoded: Vec<Value> = entries
            .iter()
            .map(|(key, entry)| json!([key, entry.durable, entry.plaintext]))
            .collect();
        json!({ "version": HISTORY_CACHE_VERSION, "entries": encoded })
            .to_string()
            .into_bytes()
    }

    /// Loads (once per owner and page) the sealed plaintext cache into memory.
    async fn ensure_history_cache(owner: &str) {
        if HISTORY.with(|slot| {
            slot.borrow()
                .as_ref()
                .is_some_and(|cache| cache.owner == owner)
        }) {
            return;
        }
        let platform: Rc<CachePlatform> = Rc::new(web_v2_platform(HISTORY_CACHE_PROFILE_ID));
        let entries = match platform.load(owner).await {
            Ok(Some(bytes)) => parse_history_cache(&bytes),
            Ok(None) => Vec::new(),
            Err(_) => {
                // Foreign or corrupt cache envelope: drop the namespace and
                // start empty (the cache is best-effort by contract).
                let _ = clear_v2_store(HISTORY_CACHE_PROFILE_ID).await;
                Vec::new()
            }
        };
        HISTORY.with(|slot| {
            let mut slot = slot.borrow_mut();
            // A concurrent load for the same owner wins; its entries are newer.
            if slot.as_ref().is_some_and(|cache| cache.owner == owner) {
                return;
            }
            *slot = Some(HistoryCache {
                owner: owner.to_string(),
                platform,
                entries,
                dirty: false,
            });
        });
    }

    fn history_lookup(owner: &str, wire: &str) -> Option<CacheEntry> {
        let key = wire_cache_key(wire);
        HISTORY.with(|slot| {
            let slot = slot.borrow();
            let cache = slot.as_ref().filter(|cache| cache.owner == owner)?;
            cache
                .entries
                .iter()
                .find(|(candidate, _)| *candidate == key)
                .map(|(_, entry)| entry.clone())
        })
    }

    fn history_remember(owner: &str, wire: &str, plaintext: &Value, durable: bool) {
        if !plaintext.is_object() {
            return;
        }
        if serde_json::to_string(plaintext)
            .map(|text| text.chars().count())
            .unwrap_or(usize::MAX)
            > HISTORY_CACHE_MAX_VALUE_CHARS
        {
            return;
        }
        let key = wire_cache_key(wire);
        HISTORY.with(|slot| {
            let mut slot = slot.borrow_mut();
            let Some(cache) = slot.as_mut().filter(|cache| cache.owner == owner) else {
                return;
            };
            let existing = cache
                .entries
                .iter()
                .position(|(candidate, _)| *candidate == key);
            let next = CacheEntry {
                durable: durable
                    || existing
                        .and_then(|index| cache.entries.get(index))
                        .is_some_and(|(_, entry)| entry.durable),
                plaintext: plaintext.clone(),
            };
            if let Some(index) = existing {
                cache.entries.remove(index);
            }
            cache.entries.push((key, next));
            while cache.entries.len() > HISTORY_CACHE_MAX_ENTRIES {
                cache.entries.remove(0);
            }
            cache.dirty = true;
        });
    }

    /// Flushes the dirty plaintext cache into its sealed namespace; best-effort.
    async fn flush_history_cache(owner: &str) {
        let Some((platform, bytes)) = HISTORY.with(|slot| {
            let mut slot = slot.borrow_mut();
            let cache = slot.as_mut().filter(|cache| cache.owner == owner)?;
            if !cache.dirty {
                return None;
            }
            cache.dirty = false;
            Some((
                Rc::clone(&cache.platform),
                encode_history_cache(&cache.entries),
            ))
        }) else {
            return;
        };
        if platform.store(owner, &bytes).await.is_err() {
            // A failed write (for example a stale revision from another tab)
            // marks the cache dirty again for the next decrypt pass.
            HISTORY.with(|slot| {
                if let Some(cache) = slot
                    .borrow_mut()
                    .as_mut()
                    .filter(|cache| cache.owner == owner)
                {
                    cache.dirty = true;
                }
            });
        }
    }

    fn now_ms() -> f64 {
        js_sys::Date::now()
    }

    fn now_unix_seconds() -> i64 {
        (now_ms() / 1000.0).floor() as i64
    }

    fn now_iso() -> String {
        js_sys::Date::new_0()
            .to_iso_string()
            .as_string()
            .unwrap_or_default()
    }

    /// Reads (or creates and stores) the v2 device identifier of `owner`.
    ///
    /// The sealed local material is authoritative: a store keeps the device id
    /// it was enrolled with. Otherwise the owner's own key wins, then the legacy
    /// browser-wide key, and an empty browser mints a fresh UUIDv4 (Android
    /// `FscpV2DeviceUuidStore`).
    fn device_uuid(owner: &str, local_device: Option<&str>) -> String {
        let storage = web_sys::window().and_then(|window| window.local_storage().ok().flatten());
        if let Some(local) = local_device.and_then(canonical_v4_uuid) {
            set_owner_device_uuid(storage.as_ref(), owner, &local);
            return local;
        }
        if let Some(storage) = &storage {
            let key = owner_device_uuid_key(owner);
            if let Ok(Some(stored)) = storage.get_item(&key)
                && let Some(valid) = canonical_v4_uuid(&stored)
            {
                return valid;
            }
            if let Ok(Some(stored)) = storage.get_item(DEVICE_UUID_STORAGE_KEY)
                && let Some(valid) = canonical_v4_uuid(&stored)
            {
                let _ = storage.set_item(&key, &valid);
                return valid;
            }
        }
        fresh_device_uuid(owner)
    }

    fn set_owner_device_uuid(storage: Option<&web_sys::Storage>, owner: &str, value: &str) {
        let Some(storage) = storage else { return };
        let key = owner_device_uuid_key(owner);
        if storage.get_item(&key).ok().flatten().as_deref() != Some(value) {
            let _ = storage.set_item(&key, value);
        }
    }

    /// Mints and stores a fresh device id for `owner`, replacing any registered
    /// identity this browser can no longer prove (lost sealed material).
    fn fresh_device_uuid(owner: &str) -> String {
        let storage = web_sys::window().and_then(|window| window.local_storage().ok().flatten());
        let fresh = Uuid::new_v4().to_string();
        set_owner_device_uuid(storage.as_ref(), owner, &fresh);
        fresh
    }

    /// Moves the owner's sealed store out of the legacy single-slot namespace
    /// (`social.web.v2`: one envelope per origin, bound to the last owner) into
    /// the owner's own namespace, so two accounts in this browser stop
    /// displacing each other's keys.
    async fn migrate_legacy_store(owner: &str, profile: &str) {
        let platform = web_v2_platform(profile);
        match platform.load(owner).await {
            // Already migrated, or the owner's namespace is unreadable and
            // `open_store` drops it below; a legacy copy must not be layered
            // over a document this owner's namespace already holds.
            Ok(Some(_)) | Err(_) => return,
            Ok(None) => {}
        }
        let legacy = web_v2_platform(V2_PROFILE_ID);
        match legacy.load(owner).await {
            Ok(Some(payload)) => {
                let payload = zeroize::Zeroizing::new(payload);
                if platform.store(owner, &payload).await.is_ok() {
                    let _ = clear_v2_store(V2_PROFILE_ID).await;
                }
            }
            // Empty or another owner's document (AAD-checked): leave it for its owner.
            Ok(None) | Err(_) => {}
        }
    }

    /// Opens the owner's durable sealed store; a corrupt envelope of that owner
    /// is dropped once and the namespace reopened, like the Next facade does on
    /// a switch. Another owner's store lives in its own namespace and survives.
    async fn open_store(owner: &str) -> Result<WebFscpV2Store, ()> {
        let profile = owner_store_profile_id(owner);
        migrate_legacy_store(owner, &profile).await;
        match WebFscpV2Store::open(&profile, owner).await {
            Ok(store) => Ok(store),
            Err(flora_client_web::web::WebFscpV2StoreError::Unreadable)
            | Err(flora_client_web::web::WebFscpV2StoreError::Corrupt)
            | Err(flora_client_web::web::WebFscpV2StoreError::UnsupportedVersion { .. }) => {
                clear_v2_store(&profile).await.map_err(|_| ())?;
                migrate_legacy_store(owner, &profile).await;
                WebFscpV2Store::open(&profile, owner).await.map_err(|_| ())
            }
            Err(_) => Err(()),
        }
    }

    /// One bridge-authorized HTTP hop against the shell origin.
    pub(super) struct BridgeHttp {
        origin: String,
        token: String,
    }

    impl BridgeHttp {
        fn new(origin: &str, token: &str) -> Option<Self> {
            let origin = crate::bridge::origin_only(origin)?;
            Some(Self {
                origin,
                token: token.to_string(),
            })
        }

        async fn send(
            &self,
            method: &str,
            path_and_query: &str,
            body: Option<&str>,
        ) -> Result<(u16, String), ()> {
            let url = format!("{}{path_and_query}", self.origin);
            crate::web_chat::request(method, &url, &self.token, body).await
        }
    }

    /// Host transport seam (`JsTransport`) over [`BridgeHttp`]: one closed op
    /// per request, the frozen `{ok, body}`/`{ok, error}` reply envelope.
    struct BridgeTransport<'a> {
        http: &'a BridgeHttp,
        device_uuid: String,
    }

    fn failure_name(name: &str) -> String {
        json!({ "ok": false, "error": name }).to_string()
    }

    impl JsTransport for BridgeTransport<'_> {
        async fn send(&self, request_json: String) -> String {
            self.exchange(&request_json).await
        }
    }

    impl BridgeTransport<'_> {
        async fn exchange(&self, request_json: &str) -> String {
            let Ok(value) = serde_json::from_str::<Value>(request_json) else {
                return failure_name("protocol");
            };
            let Some(op) = value.get("op").and_then(Value::as_str) else {
                return failure_name("protocol");
            };
            let owner = value.get("ownerUserUuid").and_then(Value::as_str);
            let payload = value.get("payload").cloned();
            let body = payload.as_ref().map(Value::to_string);
            let device = normalize_id(&self.device_uuid);
            let backup_path = format!("/api/messaging/e2e/key-backup?deviceUuid={device}");
            let (method, path) = match op {
                "getE2eState" => ("GET", "/api/messaging/e2e/state".to_string()),
                "getKeyBackup" => ("GET", backup_path),
                "putKeyBackup" => ("POST", backup_path),
                "putMyE2ePublicKey" => ("POST", "/api/auth/me/e2e-public-key".to_string()),
                "tryGetUserE2ePublicKey" => {
                    let Some(owner) = owner.and_then(normalize_uuid) else {
                        return failure_name("protocol");
                    };
                    ("GET", format!("/api/auth/users/{owner}/e2e-public-key"))
                }
                "checkEpoch" => ("POST", "/api/fscp/epoch-check".to_string()),
                "postEpochs" => ("POST", "/api/messaging/e2e/epochs".to_string()),
                _ => return failure_name("protocol"),
            };
            let body = if method == "POST" {
                Some(body.as_deref().unwrap_or("null"))
            } else {
                None
            };
            match self.http.send(method, &path, body).await {
                Err(()) => failure_name("network"),
                Ok((status, text)) if (200..300).contains(&status) => {
                    if text.trim().is_empty() {
                        json!({ "ok": true, "body": Value::Null }).to_string()
                    } else {
                        match serde_json::from_str::<Value>(&text) {
                            Ok(parsed) => json!({ "ok": true, "body": parsed }).to_string(),
                            Err(_) => failure_name("protocol"),
                        }
                    }
                }
                Ok((status, text)) => {
                    let mut error = Map::new();
                    error.insert("status".to_string(), Value::from(status));
                    if let Some(code) = error_code(&text) {
                        error.insert("code".to_string(), Value::String(code));
                    }
                    json!({ "ok": false, "error": Value::Object(error) }).to_string()
                }
            }
        }
    }

    enum FetchError {
        Unauthorized,
        Failed,
    }

    async fn fetch_user_devices(
        http: &BridgeHttp,
        user_uuid: &str,
    ) -> Result<super::UserDevices, FetchError> {
        let Some(user) = normalize_uuid(user_uuid) else {
            return Err(FetchError::Failed);
        };
        let path = format!("/api/messaging/e2e/users/{user}/devices");
        let (status, body) = http
            .send("GET", &path, None)
            .await
            .map_err(|()| FetchError::Failed)?;
        match status {
            401 => return Err(FetchError::Unauthorized),
            200..=299 => {}
            _ => return Err(FetchError::Failed),
        }
        let value: Value = serde_json::from_str(&body).map_err(|_| FetchError::Failed)?;
        parse_user_devices(&value).ok_or(FetchError::Failed)
    }

    async fn fetch_device_bundle(
        http: &BridgeHttp,
        key_epoch_id: &str,
        device_uuid: &str,
    ) -> Result<Option<super::DeviceBundleRead>, FetchError> {
        let Some(epoch) = normalize_uuid(key_epoch_id) else {
            return Err(FetchError::Failed);
        };
        let Some(device) = normalize_uuid(device_uuid) else {
            return Err(FetchError::Failed);
        };
        let path = format!("/api/messaging/e2e/epochs/{epoch}/devices/{device}");
        let (status, body) = http
            .send("GET", &path, None)
            .await
            .map_err(|()| FetchError::Failed)?;
        match status {
            404 => return Ok(None),
            401 => return Err(FetchError::Unauthorized),
            200..=299 => {}
            _ => return Err(FetchError::Failed),
        }
        let value: Value = serde_json::from_str(&body).map_err(|_| FetchError::Failed)?;
        parse_device_bundle(&value)
            .map(Some)
            .ok_or(FetchError::Failed)
    }

    enum PutBundle {
        Ok,
        Refused { code: Option<String> },
    }

    async fn put_device_bundle(
        http: &BridgeHttp,
        key_epoch_id: &str,
        device_uuid: &str,
        bundle: &Value,
    ) -> Result<PutBundle, ()> {
        let epoch = normalize_uuid(key_epoch_id).ok_or(())?;
        let device = normalize_uuid(device_uuid).ok_or(())?;
        let path = format!("/api/messaging/e2e/epochs/{epoch}/devices/{device}/bundle");
        let body = bundle.to_string();
        let (status, text) = http
            .send("PUT", &path, Some(&body))
            .await
            .map_err(|()| ())?;
        if (200..300).contains(&status) {
            Ok(PutBundle::Ok)
        } else {
            Ok(PutBundle::Refused {
                code: error_code(&text),
            })
        }
    }

    async fn restore_backup(
        store: &WebFscpV2Store,
        http: &BridgeHttp,
        device_uuid: &str,
        primary: &str,
        password: &str,
    ) -> Result<(), WebFscpV2FacadeError> {
        let request_value = json!({
            "password": password,
            "primaryKeyEpochId": primary,
        });
        let request = WebV2RestoreBackupRequest::from_json(&request_value)?;
        let transport = BridgeTransport {
            http,
            device_uuid: device_uuid.to_string(),
        };
        let api = WebV2BackupApi::new(transport);
        restore_key_backup_with_api(store, &api, &request)
            .await
            .map(|_| ())
    }

    enum ProvisionResult {
        Active,
        NeedsBootstrap,
        PasswordRequired,
        BackupUnreadable,
        NoBackup,
        Failed,
    }

    fn map_restore_failure(error: &WebFscpV2FacadeError) -> ProvisionResult {
        match error {
            WebFscpV2FacadeError::Backup(message) => {
                if message == "missing" {
                    ProvisionResult::NoBackup
                } else if message.starts_with("unreadable") {
                    ProvisionResult::BackupUnreadable
                } else {
                    ProvisionResult::Failed
                }
            }
            _ => ProvisionResult::Failed,
        }
    }

    async fn provision_existing(
        http: &BridgeHttp,
        store: &Rc<WebFscpV2Store>,
        owner: &str,
        device: &str,
        password: Option<&str>,
    ) -> ProvisionResult {
        let local_bundle = match store.device_bundle() {
            Ok(bundle) => Some(bundle),
            Err(WebFscpV2FacadeError::MissingDeviceMaterial) => None,
            Err(_) => return ProvisionResult::Failed,
        };
        let devices = match fetch_user_devices(http, owner).await {
            Ok(devices) => devices,
            Err(_) => return ProvisionResult::Failed,
        };
        let Some(primary) = devices.primary_key_epoch_id.clone() else {
            return ProvisionResult::NeedsBootstrap;
        };

        let mut device = normalize_id(device);
        let mut had_local = false;
        if let Some(bundle) = &local_bundle {
            let Some(ids) = bundle_ids(bundle) else {
                return ProvisionResult::Failed;
            };
            if ids.device_uuid != device || ids.key_epoch_id != normalize_id(&primary) {
                return ProvisionResult::Failed;
            }
            had_local = true;
        }

        let mut existing = match fetch_device_bundle(http, &primary, &device).await {
            Ok(found) => found,
            Err(_) => return ProvisionResult::Failed,
        };
        if device_row_without_local_material(
            had_local,
            existing.as_ref().map(|read| read.status.as_str()),
        ) {
            // The server still holds this browser's device row (`active` or
            // `pending`) while the sealed local material is gone: the legacy
            // single-slot store was displaced by another account, or browser
            // storage was cleared. An active bundle cannot swap its device
            // keys, so this browser enrolls under a fresh owner device id like
            // a new browser; the key backup password still gates activation.
            device = fresh_device_uuid(owner);
            existing = match fetch_device_bundle(http, &primary, &device).await {
                Ok(None) => None,
                _ => return ProvisionResult::Failed,
            };
        }
        if let Some(read) = &existing {
            match read.status.as_str() {
                "active" => {
                    if !had_local {
                        return ProvisionResult::Failed;
                    }
                    if let Some(password) = password.filter(|value| !value.trim().is_empty())
                        && restore_backup(store, http, &device, &primary, password)
                            .await
                            .is_ok()
                    {
                        let _ = store.persist().await;
                    }
                    return ProvisionResult::Active;
                }
                "revoked" => return ProvisionResult::Failed,
                "pending" => {
                    if !had_local {
                        return ProvisionResult::Failed;
                    }
                }
                _ => return ProvisionResult::Failed,
            }
        }

        if !had_local && existing.is_none() {
            let one_time_pre_keys: Vec<String> = (0..ENROLL_ONE_TIME_PREKEY_COUNT)
                .map(|_| Uuid::new_v4().to_string())
                .collect();
            let spec_value = json!({
                "ownerUserUuid": owner,
                "deviceUuid": device,
                "keyEpochId": primary,
                "signedPreKeyId": Uuid::new_v4().to_string(),
                "oneTimePreKeyIds": one_time_pre_keys,
            });
            let Ok(spec) = WebV2MaterialSpec::from_json(&spec_value) else {
                return ProvisionResult::Failed;
            };
            let Ok(state) = store.ensure_material(&spec) else {
                return ProvisionResult::Failed;
            };
            if !state.has_material
                || state.owner_user_uuid.to_string() != owner
                || state.device_uuid.to_string() != device
                || state.key_epoch_id.to_string() != primary
            {
                return ProvisionResult::Failed;
            }
            if store.persist().await.is_err() {
                return ProvisionResult::Failed;
            }
        }

        if existing.is_none() {
            let Ok(pending) = store.pending_device_bundle() else {
                return ProvisionResult::Failed;
            };
            match put_device_bundle(http, &primary, &device, &pending).await {
                Ok(PutBundle::Ok) => {}
                _ => return ProvisionResult::Failed,
            }
        }

        // History/chat protection is disabled in the auth policy
        // (`PgDeviceApprovalPolicy` returns false): the device activates after
        // the password restores the account identity from the key backup.
        let Some(password) = password.filter(|value| !value.trim().is_empty()) else {
            return ProvisionResult::PasswordRequired;
        };
        match restore_backup(store, http, &device, &primary, password).await {
            Ok(()) => {
                if store.persist().await.is_err() {
                    return ProvisionResult::Failed;
                }
            }
            Err(error) => return map_restore_failure(&error),
        }
        let Ok(active_bundle) = store.active_device_bundle() else {
            return ProvisionResult::Failed;
        };
        match put_device_bundle(http, &primary, &device, &active_bundle).await {
            Ok(PutBundle::Ok) => ProvisionResult::Active,
            Ok(PutBundle::Refused { code })
                if code.as_deref() == Some(BUNDLE_REVISION_CONFLICT_CODE) =>
            {
                match fetch_user_devices(http, owner).await {
                    Ok(current)
                        if current
                            .devices
                            .iter()
                            .any(|entry| entry.device_uuid == device) =>
                    {
                        ProvisionResult::Active
                    }
                    _ => ProvisionResult::Failed,
                }
            }
            _ => ProvisionResult::Failed,
        }
    }

    async fn bootstrap_first_epoch(
        http: &BridgeHttp,
        store: &Rc<WebFscpV2Store>,
        device: &str,
        password: &str,
    ) -> Result<(), String> {
        let mut rng = WebSecureRandom;
        let mut salt = [0_u8; 16];
        let mut nonce = [0_u8; 24];
        rng.fill_bytes(&mut salt)
            .map_err(|_| "random".to_string())?;
        rng.fill_bytes(&mut nonce)
            .map_err(|_| "random".to_string())?;
        let now = now_iso();
        let one_time_pre_keys: Vec<String> = (0..ENROLL_ONE_TIME_PREKEY_COUNT)
            .map(|_| Uuid::new_v4().to_string())
            .collect();
        let request_value = json!({
            "accountState": "notInitialized",
            "newKeyEpochId": Uuid::new_v4().to_string(),
            "idempotencyKey": Uuid::new_v4().to_string(),
            "uxConfirmationId": Uuid::new_v4().to_string(),
            "accountRecoverySessionId": Value::Null,
            "stepUpToken": Value::Null,
            "deviceUuid": device,
            "signedPreKeyId": Uuid::new_v4().to_string(),
            "oneTimePreKeyIds": one_time_pre_keys,
            "passphrase": password,
            "saltBase64Url": flora_client_web::fscp_profile::base64url::encode(&salt),
            "nonceBase64Url": flora_client_web::fscp_profile::base64url::encode(&nonce),
            "backupKeyId": Uuid::new_v4().to_string(),
            "createdAt": now,
            "updatedAt": now,
        });
        let request = WebV2BootstrapRequestV2::from_json(&request_value)
            .map_err(|_| "malformed".to_string())?;
        let transport = BridgeTransport {
            http,
            device_uuid: device.to_string(),
        };
        let api = WebV2EpochApi::new(Rc::clone(store), transport);
        let outcome = bootstrap_epoch_with(store.as_ref(), &api, &mut rng, &request)
            .await
            .map_err(|_| "bootstrap".to_string())?;
        match outcome {
            WebV2BootstrapOutcomeV2::Bootstrapped { .. } => {
                store.persist().await.map_err(|_| "store".to_string())
            }
            WebV2BootstrapOutcomeV2::Rejected(code) => Err(format!("rejected:{code:?}")),
            _ => Err("bootstrap".to_string()),
        }
    }

    /// Runs one provisioning/bootstrap pass for `owner` and opens the session.
    pub async fn unlock(
        origin: &str,
        token: &str,
        owner: &str,
        password: Option<&str>,
    ) -> V2Unlock {
        let Some(owner) = normalize_uuid(owner) else {
            return V2Unlock::Unavailable;
        };
        // A renewal re-resolves the same material: an open session of this
        // owner already holds working device keys and needs no password.
        if password.is_none()
            && let Some(session) = current_session()
            && session.owner == owner
            && session.store.device_bundle().is_ok()
        {
            return V2Unlock::Ready(session);
        }
        let Some(http) = BridgeHttp::new(origin, token) else {
            return V2Unlock::Failed;
        };
        let Ok(opened) = open_store(&owner).await else {
            return V2Unlock::Unavailable;
        };
        let store = Rc::new(opened);
        // The sealed material keeps the device id it was enrolled with; an
        // empty store falls back to the owner's browser id.
        let local_device = store
            .device_material()
            .ok()
            .flatten()
            .map(|material| material.device_uuid().to_string());
        let device = device_uuid(&owner, local_device.as_deref());
        let state = match http.send("GET", "/api/messaging/e2e/state", None).await {
            Ok((status, body)) if (200..300).contains(&status) => {
                serde_json::from_str::<Value>(&body).ok().and_then(|value| {
                    value
                        .get("state")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
            }
            _ => None,
        };
        let Some(state) = state else {
            return V2Unlock::Failed;
        };
        match state.as_str() {
            "recovering" | "rotating" => return V2Unlock::Wait,
            "frozen" => return V2Unlock::Frozen,
            "locked" => return V2Unlock::RecoveryRequired,
            "active" | "active_new_epoch" | "not_initialized" => {}
            _ => return V2Unlock::Unavailable,
        }

        let ready = |store: Rc<WebFscpV2Store>| {
            let session = V2Session {
                owner: owner.clone(),
                store,
            };
            SESSION.with(|slot| *slot.borrow_mut() = Some(session.clone()));
            V2Unlock::Ready(session)
        };

        match provision_existing(&http, &store, &owner, &device, password).await {
            ProvisionResult::Active => {
                let outcome = ready(store);
                history_backup_remember_password(&owner, password);
                history_backup_spawn_sync(origin.to_string(), token.to_string(), true);
                outcome
            }
            ProvisionResult::PasswordRequired => V2Unlock::NeedsPassword,
            ProvisionResult::BackupUnreadable => V2Unlock::BackupUnreadable,
            ProvisionResult::NoBackup => V2Unlock::NoBackup,
            ProvisionResult::Failed => V2Unlock::Failed,
            ProvisionResult::NeedsBootstrap => match state.as_str() {
                "not_initialized" => {
                    let Some(password) = password.filter(|value| !value.trim().is_empty()) else {
                        return V2Unlock::NeedsPassword;
                    };
                    match bootstrap_first_epoch(&http, &store, &device, password).await {
                        Ok(()) => {
                            let outcome = ready(store);
                            history_backup_remember_password(&owner, Some(password));
                            history_backup_spawn_sync(origin.to_string(), token.to_string(), true);
                            outcome
                        }
                        Err(_) => V2Unlock::Failed,
                    }
                }
                // `active_new_epoch` without a primary epoch is the recovery
                // path; an `active` legacy account needs explicit step-up
                // confirmation that this profile does not offer.
                "active_new_epoch" => V2Unlock::RecoveryRequired,
                _ => V2Unlock::Unavailable,
            },
        }
    }

    async fn cached_user_devices(http: &BridgeHttp, user: &str) -> Option<super::UserDevices> {
        let now = now_ms();
        let cached = SENDER_FACTS.with(|slot| slot.borrow().get(user).cloned());
        if let Some(entry) = cached
            && now < entry.expires_at_ms
        {
            return Some(entry.devices);
        }
        let devices = fetch_user_devices(http, user).await.ok()?;
        SENDER_FACTS.with(|slot| {
            let mut map = slot.borrow_mut();
            if map.len() >= 128 {
                map.clear();
            }
            map.insert(
                user.to_string(),
                CachedUserDevices {
                    devices: devices.clone(),
                    expires_at_ms: now + SENDER_FACTS_TTL_MS,
                },
            );
        });
        Some(devices)
    }

    async fn sender_facts(
        http: &BridgeHttp,
        owner: &str,
        sender_user: &str,
        sender_device: &str,
    ) -> (WebV2SenderDeviceStatus, bool) {
        let sender = normalize_id(sender_user);
        if sender == normalize_id(owner) {
            return (WebV2SenderDeviceStatus::Active, true);
        }
        let Some(devices) = cached_user_devices(http, &sender).await else {
            // Fail-open: the server that accepted the wire already checked the
            // registry, and an unavailable registry must not drop messages.
            return (WebV2SenderDeviceStatus::Active, true);
        };
        let device = normalize_id(sender_device);
        if devices
            .devices
            .iter()
            .any(|entry| entry.device_uuid == device)
        {
            (WebV2SenderDeviceStatus::Active, true)
        } else {
            (WebV2SenderDeviceStatus::Unknown, false)
        }
    }

    // --- Encrypted history backup v2 (`fscp_v2.md` §10.5) -------------------

    fn history_backup_state_mut<R>(owner: &str, f: impl FnOnce(&mut HistoryBackupState) -> R) -> R {
        HISTORY_BACKUP.with(|slot| {
            let mut slot = slot.borrow_mut();
            let matches = slot.as_ref().is_some_and(|state| state.owner == owner);
            if !matches {
                *slot = Some(HistoryBackupState {
                    owner: owner.to_string(),
                    key_material: None,
                    key_bytes: None,
                    entries: HashMap::new(),
                    pending: Vec::new(),
                    opened_revision: None,
                    key_loaded: false,
                    syncing: false,
                    last_lookup_sync_ms: 0.0,
                });
            }
            let state = slot.as_mut().expect("history backup state initialized");
            f(state)
        })
    }

    fn history_backup_remember_password(owner: &str, password: Option<&str>) {
        let Some(password) = password.filter(|value| !value.trim().is_empty()) else {
            return;
        };
        HISTORY_PASSWORD.with(|slot| {
            *slot.borrow_mut() = Some((owner.to_string(), Zeroizing::new(password.to_string())));
        });
    }

    fn history_backup_password(owner: &str) -> Option<Zeroizing<String>> {
        HISTORY_PASSWORD.with(|slot| {
            let slot = slot.borrow();
            let (cached_owner, password) = slot.as_ref()?;
            (cached_owner == owner).then(|| Zeroizing::new(password.to_string()))
        })
    }

    fn history_backup_device(session: &V2Session) -> Option<String> {
        let material = session.store.device_material().ok().flatten()?;
        Some(material.device_uuid().to_string())
    }

    fn history_backup_epoch(session: &V2Session) -> Option<String> {
        let material = session.store.device_material().ok().flatten()?;
        Some(material.key_epoch_id().to_string())
    }

    fn history_backup_path(device: &str) -> String {
        format!("/api/messaging/e2e/history-backup?deviceUuid={device}")
    }

    fn history_backup_key_bytes(
        material: &hb::HistoryBackupKeyMaterialV2,
    ) -> Option<Zeroizing<[u8; hb::HISTORY_KEY_BYTES_V2]>> {
        let bytes = base64url::decode(&material.key_base64_url).ok()?;
        let key: [u8; hb::HISTORY_KEY_BYTES_V2] = bytes.try_into().ok()?;
        Some(Zeroizing::new(key))
    }

    async fn history_backup_load_sealed_key(
        owner: &str,
    ) -> Option<(
        hb::HistoryBackupKeyMaterialV2,
        Zeroizing<[u8; hb::HISTORY_KEY_BYTES_V2]>,
    )> {
        let platform: CachePlatform = web_v2_platform(HISTORY_KEY_PROFILE_ID);
        let bytes = platform.load(owner).await.ok()??;
        let value: Value = serde_json::from_slice(&bytes).ok()?;
        let material = hb::parse_history_backup_key_material_v2(&value)?;
        let key = history_backup_key_bytes(&material)?;
        Some((material, key))
    }

    async fn history_backup_persist_key(owner: &str, material: &hb::HistoryBackupKeyMaterialV2) {
        let Ok(value) = serde_json::to_vec(material) else {
            return;
        };
        let platform: CachePlatform = web_v2_platform(HISTORY_KEY_PROFILE_ID);
        let _ = platform.store(owner, &value).await;
    }

    /// Cached history key material that matches `record_kdf` (or any for a brand-new record),
    /// falling back from the in-memory key to the sealed cache and finally to the remembered
    /// account password. Never blocks on anything but Argon2id and the sealed store.
    async fn history_backup_ensure_material(
        owner: &str,
        record_kdf: Option<&hb::HistoryKdfParamsV2>,
    ) -> Option<(
        hb::HistoryBackupKeyMaterialV2,
        Zeroizing<[u8; hb::HISTORY_KEY_BYTES_V2]>,
    )> {
        let cached = history_backup_state_mut(owner, |state| {
            state
                .key_material
                .clone()
                .zip(state.key_bytes.as_ref().map(|key| Zeroizing::new(**key)))
        });
        if let Some((material, key)) = cached
            && record_kdf.is_none_or(|kdf| &material.kdf == kdf)
        {
            return Some((material, key));
        }
        let key_loaded = history_backup_state_mut(owner, |state| state.key_loaded);
        if !key_loaded {
            let loaded = history_backup_load_sealed_key(owner).await;
            history_backup_state_mut(owner, |state| state.key_loaded = true);
            if let Some((material, key)) = loaded {
                let matches = record_kdf.is_none_or(|kdf| &material.kdf == kdf);
                history_backup_state_mut(owner, |state| {
                    state.key_material = Some(material.clone());
                    state.key_bytes = Some(Zeroizing::new(*key));
                });
                if matches {
                    return Some((material, key));
                }
            }
        }
        let password = history_backup_password(owner)?;
        let kdf = match record_kdf {
            Some(kdf) => kdf.clone(),
            None => hb::default_history_backup_kdf_v2(owner).ok()?,
        };
        let key = hb::derive_history_backup_key_v2(&password, &kdf).ok()?;
        let material = hb::HistoryBackupKeyMaterialV2 {
            key_base64_url: base64url::encode(key.as_ref()),
            kdf,
        };
        history_backup_persist_key(owner, &material).await;
        history_backup_state_mut(owner, |state| {
            state.key_material = Some(material.clone());
            state.key_bytes = Some(Zeroizing::new(*key));
            state.key_loaded = true;
        });
        Some((material, key))
    }

    async fn fetch_history_backup_record(
        http: &BridgeHttp,
        device: &str,
    ) -> Result<Option<hb::HistoryBackupRecordV2>, ()> {
        let (status, body) = http.send("GET", &history_backup_path(device), None).await?;
        if status == 404 {
            return Ok(None);
        }
        if !(200..300).contains(&status) {
            return Err(());
        }
        let value: Value = serde_json::from_str(&body).map_err(|_| ())?;
        let record = value.get("historyBackup").ok_or(())?;
        hb::parse_history_backup_record_v2(record)
            .map(Some)
            .map_err(|_| ())
    }

    enum HistoryUploadVerdict {
        Stored,
        Conflict,
        Failed,
    }

    async fn upload_history_backup_record(
        http: &BridgeHttp,
        device: &str,
        record: &hb::HistoryBackupRecordV2,
    ) -> HistoryUploadVerdict {
        let Ok(body) = serde_json::to_string(record) else {
            return HistoryUploadVerdict::Failed;
        };
        match http
            .send("POST", &history_backup_path(device), Some(&body))
            .await
        {
            Ok((status, _)) if (200..300).contains(&status) => HistoryUploadVerdict::Stored,
            Ok((409, _)) => HistoryUploadVerdict::Conflict,
            _ => HistoryUploadVerdict::Failed,
        }
    }

    /// Captures one decrypted plaintext under its exact wire; never throws.
    fn history_backup_capture(owner: &str, wire: &str, plaintext: &Value) {
        let now = now_iso();
        let Ok(entry) = hb::build_history_backup_entry_v2(wire, plaintext, None, &now) else {
            return;
        };
        history_backup_state_mut(owner, |state| {
            if state.entries.contains_key(&entry.wire_hash_base64_url) {
                return;
            }
            if state
                .pending
                .iter()
                .any(|existing| existing.wire_hash_base64_url == entry.wire_hash_base64_url)
            {
                return;
            }
            if state.pending.len() >= HISTORY_PENDING_MAX_ENTRIES {
                state.pending.remove(0);
            }
            state.pending.push(entry);
        });
    }

    fn history_backup_has_pending(owner: &str) -> bool {
        HISTORY_BACKUP.with(|slot| {
            let slot = slot.borrow();
            slot.as_ref()
                .filter(|state| state.owner == owner)
                .is_some_and(|state| !state.pending.is_empty())
        })
    }

    /// Cached plaintext from the opened account history backup; `None` when absent.
    fn history_backup_lookup(owner: &str, wire: &str) -> Option<Value> {
        let hash = hb::history_wire_hash_v2(wire).ok()?;
        HISTORY_BACKUP.with(|slot| {
            let slot = slot.borrow();
            let state = slot.as_ref().filter(|state| state.owner == owner)?;
            state.entries.get(&hash).cloned()
        })
    }

    fn history_backup_restore_pending(owner: &str, batch: Vec<hb::HistoryBackupEntryV2>) {
        if batch.is_empty() {
            return;
        }
        history_backup_state_mut(owner, |state| {
            for entry in batch.into_iter().rev() {
                state.pending.insert(0, entry);
            }
            while state.pending.len() > HISTORY_PENDING_MAX_ENTRIES {
                state.pending.pop();
            }
        });
    }

    struct HistorySyncGuard {
        owner: String,
    }

    impl Drop for HistorySyncGuard {
        fn drop(&mut self) {
            let owner = self.owner.clone();
            let finished_at = now_ms();
            HISTORY_BACKUP.with(|slot| {
                if let Some(state) = slot.borrow_mut().as_mut()
                    && state.owner == owner
                {
                    state.syncing = false;
                    // Anchor the lookup throttle at completion, not start.
                    state.last_lookup_sync_ms = finished_at;
                }
            });
        }
    }

    async fn history_backup_flush_locked(
        session: &V2Session,
        http: &BridgeHttp,
        owner: &str,
        device: &str,
    ) -> bool {
        for _ in 0..HISTORY_MERGE_CONFLICT_RETRIES {
            let batch = history_backup_state_mut(owner, |state| {
                let copied = state.pending.clone();
                state.pending.clear();
                copied
            });
            if batch.is_empty() {
                return true;
            }
            let existing = match fetch_history_backup_record(http, device).await {
                Ok(record) => record,
                Err(()) => {
                    history_backup_restore_pending(owner, batch);
                    return false;
                }
            };
            let Some(epoch) = history_backup_epoch(session) else {
                history_backup_restore_pending(owner, batch);
                return false;
            };
            let kdf_hint = existing.as_ref().map(|record| record.kdf.clone());
            let Some((material, key)) =
                history_backup_ensure_material(owner, kdf_hint.as_ref()).await
            else {
                history_backup_restore_pending(owner, batch);
                return false;
            };
            let now = now_iso();
            let (existing_entries, revision, key_id, created_at, kdf) = match existing.as_ref() {
                Some(record) => {
                    if material.kdf != record.kdf {
                        history_backup_restore_pending(owner, batch);
                        return false;
                    }
                    let Ok(opened) =
                        hb::open_history_backup_record_v2(record, &key, Some(owner), None, &now)
                    else {
                        history_backup_restore_pending(owner, batch);
                        return false;
                    };
                    (
                        opened.plaintext.entries,
                        record.history_revision + 1,
                        record.history_backup_key_id.clone(),
                        record.created_at.clone(),
                        record.kdf.clone(),
                    )
                }
                None => (
                    Vec::new(),
                    1_u64,
                    Uuid::new_v4().to_string(),
                    now.clone(),
                    material.kdf.clone(),
                ),
            };
            let Ok(merged) =
                hb::merge_history_backup_plaintext_v2(owner, &epoch, &existing_entries, &batch)
            else {
                history_backup_restore_pending(owner, batch);
                return false;
            };
            let mut nonce = [0_u8; hb::HISTORY_NONCE_BYTES_V2];
            if WebSecureRandom.fill_bytes(&mut nonce).is_err() {
                history_backup_restore_pending(owner, batch);
                return false;
            }
            let sealed = match hb::seal_history_backup_record_v2(&hb::SealHistoryBackupInputV2 {
                plaintext: &merged,
                key: &key,
                history_revision: revision,
                history_backup_key_id: &key_id,
                created_at: &created_at,
                updated_at: &now,
                kdf: &kdf,
                nonce: &nonce,
            }) {
                Ok(record) => record,
                Err(_) => {
                    history_backup_restore_pending(owner, batch);
                    return false;
                }
            };
            match upload_history_backup_record(http, device, &sealed).await {
                HistoryUploadVerdict::Stored => {
                    history_backup_state_mut(owner, |state| {
                        state.opened_revision = Some(revision);
                        for entry in &merged.entries {
                            state
                                .entries
                                .entry(entry.wire_hash_base64_url.clone())
                                .or_insert_with(|| entry.plaintext.clone());
                        }
                    });
                }
                HistoryUploadVerdict::Conflict => {
                    history_backup_restore_pending(owner, batch);
                }
                HistoryUploadVerdict::Failed => {
                    history_backup_restore_pending(owner, batch);
                    return false;
                }
            }
        }
        !history_backup_has_pending(owner)
    }

    /// One single-flight history-backup pass: pull and open the current record, then (when asked)
    /// merge and upload the pending captures. Best-effort by contract.
    async fn history_backup_sync(
        session: &V2Session,
        http: &BridgeHttp,
        flush_pending: bool,
    ) -> bool {
        let owner = session.owner.clone();
        let Some(device) = history_backup_device(session) else {
            return false;
        };
        let started = history_backup_state_mut(&owner, |state| {
            if state.syncing {
                false
            } else {
                state.syncing = true;
                true
            }
        });
        if !started {
            return false;
        }
        let _guard = HistorySyncGuard {
            owner: owner.clone(),
        };
        let Ok(record) = fetch_history_backup_record(http, &device).await else {
            return false;
        };
        let now = now_iso();
        if let Some(record) = record.as_ref() {
            let opened_revision = history_backup_state_mut(&owner, |state| state.opened_revision);
            if opened_revision != Some(record.history_revision) {
                let Some((material, key)) =
                    history_backup_ensure_material(&owner, Some(&record.kdf)).await
                else {
                    return false;
                };
                if material.kdf != record.kdf {
                    return false;
                }
                let Ok(opened) =
                    hb::open_history_backup_record_v2(record, &key, Some(&owner), None, &now)
                else {
                    return false;
                };
                history_backup_state_mut(&owner, |state| {
                    state.opened_revision = Some(record.history_revision);
                    for entry in opened.plaintext.entries {
                        state
                            .entries
                            .entry(entry.wire_hash_base64_url)
                            .or_insert(entry.plaintext);
                    }
                });
            }
        }
        if !flush_pending {
            return true;
        }
        history_backup_flush_locked(session, http, &owner, &device).await
    }

    /// Lookup with one throttled server sync; `None` when the wire is not in the account history.
    async fn history_backup_lookup_or_sync(
        session: &V2Session,
        http: &BridgeHttp,
        wire: &str,
    ) -> Option<Value> {
        let owner = session.owner.clone();
        if let Some(value) = history_backup_lookup(&owner, wire) {
            return Some(value);
        }
        let current = now_ms();
        let decision = history_backup_state_mut(&owner, |state| {
            if state.syncing {
                return HistorySyncDecision::Wait;
            }
            if state.last_lookup_sync_ms > 0.0
                && current - state.last_lookup_sync_ms < HISTORY_LOOKUP_SYNC_THROTTLE_MS
            {
                return HistorySyncDecision::Skip;
            }
            state.last_lookup_sync_ms = current;
            HistorySyncDecision::Run
        });
        match decision {
            HistorySyncDecision::Run => {
                let _ = history_backup_sync(session, http, true).await;
            }
            HistorySyncDecision::Wait => {
                for _ in 0..HISTORY_SYNC_WAIT_ATTEMPTS {
                    let busy = history_backup_state_mut(&owner, |state| state.syncing);
                    if !busy {
                        break;
                    }
                    crate::web_chat::sleep_ms(HISTORY_SYNC_WAIT_MS).await;
                }
            }
            HistorySyncDecision::Skip => {}
        }
        history_backup_lookup(&owner, wire)
    }

    enum HistorySyncDecision {
        Run,
        Wait,
        Skip,
    }

    /// Fires one background history-backup pass for the current session (fire-and-forget).
    fn history_backup_spawn_sync(origin: String, token: String, flush_pending: bool) {
        wasm_bindgen_futures::spawn_local(async move {
            let Some(session) = current_session() else {
                return;
            };
            let Some(http) = BridgeHttp::new(&origin, &token) else {
                return;
            };
            let _ = history_backup_sync(&session, &http, flush_pending).await;
            if flush_pending && history_backup_has_pending(&session.owner) {
                // A capture raced the pass; one more run drains it.
                let _ = history_backup_sync(&session, &http, true).await;
            }
        });
    }

    fn own_plaintext(session: &V2Session, wire: &str) -> Option<chat::DecryptedMessage> {
        let prefix: String = wire
            .chars()
            .take(FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS)
            .collect();
        let record = session
            .store
            .own_plaintext_by_wire_prefix(&prefix)
            .ok()
            .flatten()?;
        let value: Value = serde_json::from_str(&record).ok()?;
        let plaintext = value.get("plaintext")?.clone();
        let message = v2_plaintext_message(&plaintext)?;
        history_remember(&session.owner, wire, &plaintext, true);
        history_backup_capture(&session.owner, wire, &plaintext);
        Some(message)
    }

    /// Decrypts the last-message wires of the conversation list without
    /// persisting replay/session/anchor state.
    pub async fn decrypt_preview(
        origin: &str,
        token: &str,
        wires: Vec<String>,
    ) -> HashMap<String, chat::DecryptedMessage> {
        let mut out = HashMap::new();
        let Some(session) = current_session() else {
            return out;
        };
        let Some(http) = BridgeHttp::new(origin, token) else {
            return out;
        };
        ensure_history_cache(&session.owner).await;
        let mut seen = std::collections::HashSet::new();
        for wire in wires {
            if !seen.insert(wire.clone()) {
                continue;
            }
            let trimmed = wire.trim();
            if !trimmed.starts_with(FSCP2_PREFIX) {
                continue;
            }
            let Some(facts) = wire_sender_facts(&wire) else {
                continue;
            };
            let Some(sender_user) = normalize_uuid(&facts.sender_user_uuid) else {
                continue;
            };
            let Some(sender_device) = normalize_uuid(&facts.sender_device_uuid) else {
                continue;
            };
            if let Some(entry) = history_lookup(&session.owner, &wire)
                && let Some(message) = v2_plaintext_message(&entry.plaintext)
            {
                history_backup_capture(&session.owner, &wire, &entry.plaintext);
                out.insert(wire, message);
                continue;
            }
            if sender_user == session.owner
                && let Some(message) = own_plaintext(&session, &wire)
            {
                out.insert(wire, message);
                continue;
            }
            let (status, epoch_current) =
                sender_facts(&http, &session.owner, &sender_user, &sender_device).await;
            let (Ok(user_uuid), Ok(device_uuid)) = (
                Uuid::parse_str(&sender_user),
                Uuid::parse_str(&sender_device),
            ) else {
                continue;
            };
            let request = WebV2ReceiveRequest {
                wire: wire.clone(),
                sender_user_uuid: user_uuid,
                sender_device_uuid: device_uuid,
                sender_device_status: status,
                sender_epoch_current: epoch_current,
                sender_bundle_revision_retained: true,
                received_at_unix_seconds: now_unix_seconds(),
            };
            let opened = match session.store.receive_dm_preview(request).await {
                Ok(checked) => checked
                    .outcome
                    .plaintext_json
                    .and_then(|json| serde_json::from_str::<Value>(&json).ok()),
                Err(_) => None,
            };
            if let Some(value) = opened {
                history_remember(&session.owner, &wire, &value, false);
                history_backup_capture(&session.owner, &wire, &value);
                if let Some(message) = v2_plaintext_message(&value) {
                    out.insert(wire, message);
                }
            } else if let Some(value) = history_backup_lookup(&session.owner, &wire)
                && let Some(message) = v2_plaintext_message(&value)
            {
                out.insert(wire, message);
            }
        }
        flush_history_cache(&session.owner).await;
        if history_backup_has_pending(&session.owner) {
            history_backup_spawn_sync(origin.to_string(), token.to_string(), true);
        }
        out
    }

    /// Decrypts the wires of one rendered thread page with the durable checked
    /// receive (the single accept), persisting the advanced replay/session state.
    pub async fn decrypt_thread(
        origin: &str,
        token: &str,
        items: Vec<(String, String)>,
    ) -> HashMap<String, chat::DecryptedMessage> {
        let mut out = HashMap::new();
        let Some(session) = current_session() else {
            return out;
        };
        let Some(http) = BridgeHttp::new(origin, token) else {
            return out;
        };
        ensure_history_cache(&session.owner).await;
        let mut dirty = false;
        let mut seen = std::collections::HashSet::new();
        for (wire, expected_sender) in items {
            if !seen.insert(wire.clone()) {
                continue;
            }
            let trimmed = wire.trim();
            if !trimmed.starts_with(FSCP2_PREFIX) {
                continue;
            }
            let Some(facts) = wire_sender_facts(&wire) else {
                continue;
            };
            let Some(facts_sender) = normalize_uuid(&facts.sender_user_uuid) else {
                continue;
            };
            let Some(facts_device) = normalize_uuid(&facts.sender_device_uuid) else {
                continue;
            };
            let Some(expected) = normalize_uuid(&expected_sender) else {
                continue;
            };
            // Fail closed on a wire whose sender contradicts the row.
            if facts_sender != expected {
                continue;
            }
            // A wire already accepted by a checked receive is answered from the
            // sealed local cache: the v2 replay gate reports it as a duplicate
            // without plaintext after a reload.
            if let Some(entry) = history_lookup(&session.owner, &wire)
                && entry.durable
                && let Some(message) = v2_plaintext_message(&entry.plaintext)
            {
                history_backup_capture(&session.owner, &wire, &entry.plaintext);
                out.insert(wire, message);
                continue;
            }
            if expected == session.owner
                && let Some(message) = own_plaintext(&session, &wire)
            {
                out.insert(wire, message);
                continue;
            }
            let (status, epoch_current) =
                sender_facts(&http, &session.owner, &facts_sender, &facts_device).await;
            let (Ok(user_uuid), Ok(device_uuid)) = (
                Uuid::parse_str(&facts_sender),
                Uuid::parse_str(&facts_device),
            ) else {
                continue;
            };
            let request = WebV2ReceiveRequest {
                wire: wire.clone(),
                sender_user_uuid: user_uuid,
                sender_device_uuid: device_uuid,
                sender_device_status: status,
                sender_epoch_current: epoch_current,
                sender_bundle_revision_retained: true,
                received_at_unix_seconds: now_unix_seconds(),
            };
            let mut resolved: Option<Value> = None;
            match session.store.receive_dm_checked(request).await {
                Ok(checked) => {
                    dirty = true;
                    if let Some(json) = checked.outcome.plaintext_json
                        && let Ok(value) = serde_json::from_str::<Value>(&json)
                    {
                        history_remember(&session.owner, &wire, &value, true);
                        history_backup_capture(&session.owner, &wire, &value);
                        resolved = Some(value);
                    } else if let Some(entry) = history_lookup(&session.owner, &wire) {
                        // A replay/duplicate returns no plaintext; a cached
                        // preview copy stays authoritative and is promoted.
                        history_remember(&session.owner, &wire, &entry.plaintext, true);
                        history_backup_capture(&session.owner, &wire, &entry.plaintext);
                        resolved = Some(entry.plaintext);
                    }
                }
                Err(_) => {
                    // A refused wire (for example one addressed to another device
                    // of the account) may still be answered from the account
                    // history backup below.
                }
            }
            if resolved.is_none()
                && let Some(value) = history_backup_lookup_or_sync(&session, &http, &wire).await
            {
                history_remember(&session.owner, &wire, &value, true);
                resolved = Some(value);
            }
            if let Some(value) = resolved
                && let Some(message) = v2_plaintext_message(&value)
            {
                out.insert(wire, message);
            }
        }
        if dirty {
            let _ = session.store.persist().await;
        }
        flush_history_cache(&session.owner).await;
        if history_backup_has_pending(&session.owner) {
            history_backup_spawn_sync(origin.to_string(), token.to_string(), true);
        }
        out
    }

    #[derive(Clone)]
    struct DeviceRef {
        user_uuid: String,
        device_uuid: String,
        device_key_id: String,
    }

    struct RecipientPlan {
        user_uuid: String,
        device_uuid: String,
        device_key_id: String,
        bundle: Option<Value>,
        one_time_pre_key_id: Option<String>,
    }

    struct PreparedRecipients {
        plans: Vec<RecipientPlan>,
        receiver_devices: Vec<DeviceRef>,
    }

    fn session_cache_key(owner: &str, device_key_id: &str) -> String {
        format!("{owner}\u{0000}{device_key_id}")
    }

    fn established_session(owner: &str, device_key_id: &str) -> Option<String> {
        let key = session_cache_key(owner, &normalize_id(device_key_id));
        ESTABLISHED.with(|slot| slot.borrow().get(&key).cloned())
    }

    fn remember_session(owner: &str, device_key_id: &str, session_id: &str) {
        let key = session_cache_key(owner, &normalize_id(device_key_id));
        ESTABLISHED.with(|slot| {
            let mut map = slot.borrow_mut();
            if map.len() >= 512 {
                map.clear();
            }
            map.insert(key, session_id.to_string());
        });
    }

    async fn prepare_recipients(
        http: &BridgeHttp,
        session: &V2Session,
        recipient_user_uuid: &str,
        sender_key_epoch_id: &str,
        sender_device_uuid: &str,
        devices_override: Option<&super::UserDevices>,
    ) -> Result<PreparedRecipients, SendOutcome> {
        let recipient = normalize_uuid(recipient_user_uuid).ok_or(SendOutcome::Failed)?;
        let devices = match devices_override {
            Some(devices) => devices.clone(),
            None => fetch_user_devices(http, &recipient)
                .await
                .map_err(|error| match error {
                    FetchError::Unauthorized => SendOutcome::Unauthorized,
                    FetchError::Failed => SendOutcome::Failed,
                })?,
        };
        let Some(primary) = devices.primary_key_epoch_id.clone() else {
            return Err(SendOutcome::PeerNoKeys);
        };
        if devices.devices.is_empty() {
            return Err(SendOutcome::PeerNoKeys);
        }
        let mut plans = Vec::with_capacity(devices.devices.len());
        let mut receiver_devices = Vec::with_capacity(devices.devices.len());
        for device in &devices.devices {
            receiver_devices.push(DeviceRef {
                user_uuid: recipient.clone(),
                device_uuid: device.device_uuid.clone(),
                device_key_id: device.device_key_id.clone(),
            });
            if established_session(&session.owner, &device.device_key_id).is_some() {
                plans.push(RecipientPlan {
                    user_uuid: recipient.clone(),
                    device_uuid: device.device_uuid.clone(),
                    device_key_id: device.device_key_id.clone(),
                    bundle: None,
                    one_time_pre_key_id: None,
                });
                continue;
            }
            let idempotency_key = Uuid::new_v4().to_string();
            let lease_body = json!({
                "recipientUserUuid": recipient,
                "recipientDeviceUuid": device.device_uuid,
                "recipientDeviceKeyId": device.device_key_id,
                "idempotencyKey": idempotency_key,
            })
            .to_string();
            let lease_path = format!(
                "/api/messaging/e2e/epochs/{sender_key_epoch_id}/devices/{sender_device_uuid}/pre-key"
            );
            let (status, text) = http
                .send("POST", &lease_path, Some(&lease_body))
                .await
                .map_err(|()| SendOutcome::Failed)?;
            if status == 200 {
                let value: Value = serde_json::from_str(&text).map_err(|_| SendOutcome::Failed)?;
                let lease = parse_lease(&value).ok_or(SendOutcome::Failed)?;
                if normalize_id(&lease.reserved_by_device_uuid) != sender_device_uuid {
                    return Err(SendOutcome::Failed);
                }
                let expires =
                    parse_iso8601_unix_seconds(&lease.expires_at).ok_or(SendOutcome::Failed)?;
                if expires <= now_unix_seconds() {
                    return Err(SendOutcome::Failed);
                }
                if !verify_bundle_identity(
                    &lease.device_key_bundle,
                    &recipient,
                    &device.device_uuid,
                    &device.device_key_id,
                    &primary,
                ) {
                    return Err(SendOutcome::Failed);
                }
                plans.push(RecipientPlan {
                    user_uuid: recipient.clone(),
                    device_uuid: device.device_uuid.clone(),
                    device_key_id: device.device_key_id.clone(),
                    bundle: Some(lease.device_key_bundle),
                    one_time_pre_key_id: Some(lease.pre_key_id),
                });
                continue;
            }
            if status == 401 {
                return Err(SendOutcome::Unauthorized);
            }
            let denied = status == 429
                || (status == 400
                    && error_code(&text).as_deref() == Some(PREKEY_LEASE_INVALID_CODE));
            if !denied {
                return Err(SendOutcome::Failed);
            }
            let bundle_path = format!(
                "/api/messaging/e2e/users/{recipient}/devices/{}/bundle",
                device.device_uuid
            );
            let (bundle_status, bundle_text) = http
                .send("GET", &bundle_path, None)
                .await
                .map_err(|()| SendOutcome::Failed)?;
            if bundle_status == 401 {
                return Err(SendOutcome::Unauthorized);
            }
            if !(200..300).contains(&bundle_status) {
                return Err(SendOutcome::Failed);
            }
            let bundle: Value =
                serde_json::from_str(&bundle_text).map_err(|_| SendOutcome::Failed)?;
            if !bundle.is_object() {
                return Err(SendOutcome::Failed);
            }
            if !verify_bundle_identity(
                &bundle,
                &recipient,
                &device.device_uuid,
                &device.device_key_id,
                &primary,
            ) {
                return Err(SendOutcome::Failed);
            }
            plans.push(RecipientPlan {
                user_uuid: recipient.clone(),
                device_uuid: device.device_uuid.clone(),
                device_key_id: device.device_key_id.clone(),
                bundle: Some(bundle),
                one_time_pre_key_id: None,
            });
        }
        Ok(PreparedRecipients {
            plans,
            receiver_devices,
        })
    }

    struct ResolvedRecipient {
        user_uuid: String,
        device_uuid: String,
        device_key_id: String,
        session_id: String,
        handshake: Option<Value>,
    }

    fn canonical_plans(plans: Vec<RecipientPlan>) -> Vec<RecipientPlan> {
        let mut by_identity: std::collections::BTreeMap<(String, String), RecipientPlan> =
            std::collections::BTreeMap::new();
        for plan in plans {
            let key = (
                normalize_id(&plan.user_uuid),
                normalize_id(&plan.device_uuid),
            );
            by_identity.entry(key).or_insert(plan);
        }
        by_identity.into_values().collect()
    }

    async fn compose_wire(
        http: &BridgeHttp,
        session: &V2Session,
        conversation_uuid: &str,
        peer_uuid: &str,
        plaintext: &Value,
        message_uuid: Uuid,
        message_key_id: Uuid,
        created_at: &str,
    ) -> Result<String, SendOutcome> {
        let bundle = session
            .store
            .device_bundle()
            .map_err(|_| SendOutcome::Failed)?;
        let ids = bundle_ids(&bundle).ok_or(SendOutcome::Failed)?;
        let own = fetch_user_devices(http, &session.owner)
            .await
            .map_err(|error| match error {
                FetchError::Unauthorized => SendOutcome::Unauthorized,
                FetchError::Failed => SendOutcome::Failed,
            })?;
        let own_primary = own
            .primary_key_epoch_id
            .clone()
            .ok_or(SendOutcome::Failed)?;
        if own_primary != ids.key_epoch_id {
            return Err(SendOutcome::Failed);
        }
        let own_devices: Vec<DeviceRef> = own
            .devices
            .iter()
            .map(|device| DeviceRef {
                user_uuid: session.owner.clone(),
                device_uuid: device.device_uuid.clone(),
                device_key_id: device.device_key_id.clone(),
            })
            .collect();
        if !own_devices.iter().any(|device| {
            device.device_uuid == ids.device_uuid && device.device_key_id == ids.device_key_id
        }) {
            return Err(SendOutcome::Failed);
        }
        let self_dm = normalize_id(peer_uuid) == session.owner;
        let prepared = prepare_recipients(
            http,
            session,
            peer_uuid,
            &own_primary,
            &ids.device_uuid,
            None,
        )
        .await?;
        let receiver_devices = prepared.receiver_devices;
        let mut plans = prepared.plans;
        if !self_dm {
            let other_devices: Vec<UserDevice> = own
                .devices
                .iter()
                .filter(|device| {
                    !(device.device_uuid == ids.device_uuid
                        && device.device_key_id == ids.device_key_id)
                })
                .cloned()
                .collect();
            if !other_devices.is_empty() {
                let synthetic = super::UserDevices {
                    primary_key_epoch_id: Some(own_primary.clone()),
                    devices: other_devices,
                };
                let self_copy = prepare_recipients(
                    http,
                    session,
                    &session.owner,
                    &own_primary,
                    &ids.device_uuid,
                    Some(&synthetic),
                )
                .await?;
                plans.extend(self_copy.plans);
            }
        }
        let plans = canonical_plans(plans);
        let mut resolved = Vec::with_capacity(plans.len());
        for plan in &plans {
            if let Some(session_id) = established_session(&session.owner, &plan.device_key_id) {
                resolved.push(ResolvedRecipient {
                    user_uuid: plan.user_uuid.clone(),
                    device_uuid: plan.device_uuid.clone(),
                    device_key_id: plan.device_key_id.clone(),
                    session_id,
                    handshake: None,
                });
                continue;
            }
            let Some(bundle) = &plan.bundle else {
                return Err(SendOutcome::Failed);
            };
            let established = session
                .store
                .establish_outbound_session(bundle, plan.one_time_pre_key_id.as_deref())
                .await
                .map_err(|_| SendOutcome::Failed)?;
            let Some(session_id) = established
                .get("sessionId")
                .and_then(Value::as_str)
                .map(str::to_owned)
            else {
                return Err(SendOutcome::Failed);
            };
            let handshake = established
                .get("handshake")
                .cloned()
                .filter(Value::is_object)
                .ok_or(SendOutcome::Failed)?;
            remember_session(&session.owner, &plan.device_key_id, &session_id);
            resolved.push(ResolvedRecipient {
                user_uuid: plan.user_uuid.clone(),
                device_uuid: plan.device_uuid.clone(),
                device_key_id: plan.device_key_id.clone(),
                session_id,
                handshake: Some(handshake),
            });
        }
        let any_handshake = resolved
            .iter()
            .any(|recipient| recipient.handshake.is_some());
        let recipients_json: Vec<Value> = resolved
            .iter()
            .map(|recipient| {
                json!({
                    "userUuid": recipient.user_uuid,
                    "deviceUuid": recipient.device_uuid,
                    "recipientDeviceKeyId": recipient.device_key_id,
                    "sessionId": recipient.session_id,
                    "handshake": recipient.handshake.clone().unwrap_or(Value::Null),
                })
            })
            .collect();
        let device_refs = |devices: &[DeviceRef]| -> Vec<Value> {
            devices
                .iter()
                .map(|device| {
                    json!({
                        "userUuid": device.user_uuid,
                        "deviceUuid": device.device_uuid,
                        "deviceKeyId": device.device_key_id,
                    })
                })
                .collect()
        };
        let request_value = json!({
            "conversationUuid": conversation_uuid,
            "keyEpochId": own_primary,
            "messageUuid": message_uuid.to_string(),
            "messageKeyId": message_key_id.to_string(),
            "senderUserUuid": session.owner,
            "senderDeviceUuid": ids.device_uuid,
            "createdAt": created_at,
            "plaintext": plaintext,
            "recipients": recipients_json,
            "senderDeviceKeyBundle": if any_handshake { bundle } else { Value::Null },
            "frankTagBase64Url": Value::Null,
            "senderDevices": device_refs(&own_devices),
            "receiverDevices": device_refs(&receiver_devices),
            "senderOtherEpochDevices": Vec::<Value>::new(),
        });
        let request =
            WebV2SendRequest::from_json(&request_value).map_err(|_| SendOutcome::Failed)?;
        session
            .store
            .send_dm(request)
            .await
            .map_err(|_| SendOutcome::Failed)
    }

    enum UploadVerdict {
        Acked,
        Unauthorized,
        Network,
        Status { code: Option<String> },
    }

    async fn upload_wire(http: &BridgeHttp, conversation_uuid: &str, wire: &str) -> UploadVerdict {
        let Some(conversation) = normalize_uuid(conversation_uuid) else {
            return UploadVerdict::Status { code: None };
        };
        let path = format!("/api/messaging/conversations/{conversation}/messages");
        let body = json!({
            "encryptedForReceiver": wire,
            "encryptedForSender": wire,
            "voiceAssetUuids": Vec::<String>::new(),
            "imageAssetUuids": Vec::<String>::new(),
            "videoAssetUuids": Vec::<String>::new(),
        })
        .to_string();
        match http.send("POST", &path, Some(&body)).await {
            Err(()) => UploadVerdict::Network,
            Ok((status, text)) if (200..300).contains(&status) => {
                match serde_json::from_str::<Value>(&text) {
                    Ok(value) if value.is_object() => UploadVerdict::Acked,
                    _ => UploadVerdict::Status { code: None },
                }
            }
            Ok((401, _)) => UploadVerdict::Unauthorized,
            Ok((_, text)) => UploadVerdict::Status {
                code: error_code(&text),
            },
        }
    }

    async fn report_attempt(
        session: &V2Session,
        message_uuid: Uuid,
        outcome: WebV2SendAttemptOutcome,
    ) -> Option<flora_client_web::web::WebV2SendRetryAction> {
        session
            .store
            .retry_pending_send(message_uuid, outcome, Uuid::now_v7())
            .await
            .ok()
    }

    /// Composes, uploads and retries one v2 text DM until it is acked, refused
    /// or kept in the persisted outbox.
    pub async fn send_text(
        origin: &str,
        token: &str,
        conversation_uuid: &str,
        peer_uuid: &str,
        text: &str,
    ) -> SendOutcome {
        let Some(session) = current_session() else {
            return SendOutcome::Failed;
        };
        let Some(http) = BridgeHttp::new(origin, token) else {
            return SendOutcome::Failed;
        };
        let Some(conversation_uuid) = normalize_uuid(conversation_uuid) else {
            return SendOutcome::Failed;
        };
        let Some(peer_uuid) = normalize_uuid(peer_uuid) else {
            return SendOutcome::Failed;
        };
        let mut message_uuid = Uuid::now_v7();
        let mut message_key_id = Uuid::now_v7();
        let mut created_at = now_iso();
        let mut rebuilds = 0_u32;
        loop {
            let plaintext = text_plaintext_json(text, &created_at);
            let mut outgoing = match compose_wire(
                &http,
                &session,
                &conversation_uuid,
                &peer_uuid,
                &plaintext,
                message_uuid,
                message_key_id,
                &created_at,
            )
            .await
            {
                Ok(wire) => wire,
                Err(outcome) => return outcome,
            };
            let mut retries = 0_u32;
            let verdict = loop {
                match upload_wire(&http, &conversation_uuid, &outgoing).await {
                    UploadVerdict::Network => {
                        let Some(action) = report_attempt(
                            &session,
                            message_uuid,
                            WebV2SendAttemptOutcome::TransportFailure,
                        )
                        .await
                        else {
                            let _ = session.store.persist().await;
                            return SendOutcome::Failed;
                        };
                        if action.action != WebV2SendRetryActionKind::RetryPersistedWire
                            || retries >= MAX_TRANSPORT_RETRIES
                        {
                            let _ = session.store.persist().await;
                            return SendOutcome::Failed;
                        }
                        crate::web_chat::sleep_ms(TRANSPORT_RETRY_BACKOFF_MS << retries.min(4))
                            .await;
                        retries += 1;
                        if let Some(wire) = action.wire {
                            outgoing = wire;
                        }
                    }
                    other => break other,
                }
            };
            match verdict {
                UploadVerdict::Acked => {
                    let _ = report_attempt(&session, message_uuid, WebV2SendAttemptOutcome::Acked)
                        .await;
                    let _ = session.store.persist().await;
                    history_backup_capture(&session.owner, &outgoing, &plaintext);
                    history_backup_spawn_sync(origin.to_string(), token.to_string(), true);
                    return SendOutcome::Sent;
                }
                UploadVerdict::Unauthorized => {
                    let _ =
                        report_attempt(&session, message_uuid, WebV2SendAttemptOutcome::Rejected)
                            .await;
                    let _ = session.store.persist().await;
                    return SendOutcome::Unauthorized;
                }
                UploadVerdict::Status { code } => {
                    let stale = matches!(
                        code.as_deref(),
                        Some(WIRE_RECIPIENTS_INCOMPLETE_CODE)
                            | Some(WIRE_PREKEY_LEASE_EXPIRED_CODE)
                    );
                    if stale {
                        let action = report_attempt(
                            &session,
                            message_uuid,
                            WebV2SendAttemptOutcome::RecipientsIncomplete,
                        )
                        .await;
                        if let Some(action) = action
                            && action.action == WebV2SendRetryActionKind::Rebuild
                            && rebuilds < MAX_REBUILDS
                        {
                            rebuilds += 1;
                            message_uuid = action.new_message_uuid.unwrap_or_else(Uuid::now_v7);
                            message_key_id = Uuid::now_v7();
                            created_at = now_iso();
                            let _ = session.store.persist().await;
                            continue;
                        }
                        let _ = session.store.persist().await;
                        return SendOutcome::Failed;
                    }
                    let outcome = if code.as_deref() == Some(WIRE_MESSAGE_UUID_CONFLICT_CODE) {
                        WebV2SendAttemptOutcome::MessageUuidConflict
                    } else {
                        WebV2SendAttemptOutcome::Rejected
                    };
                    let _ = report_attempt(&session, message_uuid, outcome).await;
                    let _ = session.store.persist().await;
                    return SendOutcome::Failed;
                }
                UploadVerdict::Network => unreachable!("the transport retry loop handles network"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn wire_with(facts: Value) -> String {
        // Canonical JSON is only needed by the kernel; the sender-facts reader
        // accepts any JSON object of the decoded body.
        let text = facts.to_string();
        let bytes = text.as_bytes();
        let encoded = flora_client_web::fscp_profile::base64url::encode(bytes);
        format!("fscp2:{encoded}")
    }

    #[test]
    fn uuid_normalization_is_canonical_and_strict() {
        assert_eq!(
            normalize_uuid("  7B0C1A2D-3E4F-4A5B-8C9D-0E1F2A3B4C5D ").as_deref(),
            Some("7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d")
        );
        assert!(normalize_uuid("not-a-uuid").is_none());
        assert!(normalize_uuid("7b0c1a2d3e4f4a5b8c9d0e1f2a3b4c5d").is_none());
    }

    #[test]
    fn device_uuid_is_canonical_v4_only() {
        assert_eq!(
            canonical_v4_uuid(" 550E8400-E29B-41D4-A716-446655440000 ").as_deref(),
            Some("550e8400-e29b-41d4-a716-446655440000")
        );
        // v7 (an earlier web generator) and v1 are not kernel protocol ids.
        assert!(canonical_v4_uuid("01a2c682-8fc0-7952-8875-dcd05989916c").is_none());
        assert!(canonical_v4_uuid("a8098c1a-f86e-11da-bd1a-00112444be1e").is_none());
        assert!(canonical_v4_uuid("not-a-uuid").is_none());
    }

    #[test]
    fn owner_store_namespaces_and_device_keys_are_owner_scoped() {
        let owner = "01A2C6EC-1EF8-78D3-95D7-4C3D19CD1F04";
        let other = "01a2c704-5fcb-7603-8280-0fd508d33eaa";
        assert_eq!(
            owner_store_profile_id(owner),
            format!("{V2_PROFILE_ID}:01a2c6ec-1ef8-78d3-95d7-4c3d19cd1f04")
        );
        assert_eq!(
            owner_device_uuid_key(owner),
            format!("{DEVICE_UUID_STORAGE_KEY}:01a2c6ec-1ef8-78d3-95d7-4c3d19cd1f04")
        );
        assert_ne!(owner_store_profile_id(owner), V2_PROFILE_ID);
        assert_ne!(owner_store_profile_id(owner), owner_store_profile_id(other));
        assert_ne!(owner_device_uuid_key(owner), owner_device_uuid_key(other));
    }

    #[test]
    fn orphan_recovery_only_fires_for_registered_rows_without_material() {
        assert!(device_row_without_local_material(false, Some("active")));
        assert!(device_row_without_local_material(false, Some("pending")));
        assert!(!device_row_without_local_material(true, Some("active")));
        assert!(!device_row_without_local_material(true, Some("pending")));
        assert!(!device_row_without_local_material(false, None));
        assert!(!device_row_without_local_material(false, Some("revoked")));
    }

    #[test]
    fn wire_sender_facts_reads_the_top_level_pair() {
        let wire = wire_with(json!({
            "senderUserUuid": "7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d",
            "senderDeviceUuid": "22222222-2222-4222-8222-222222222222",
        }));
        let facts = wire_sender_facts(&wire).expect("facts");
        assert_eq!(
            facts.sender_user_uuid,
            "7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d"
        );
        assert_eq!(
            facts.sender_device_uuid,
            "22222222-2222-4222-8222-222222222222"
        );
        assert!(wire_sender_facts("fscp1:abc").is_none());
        assert!(wire_sender_facts(&wire.replace("fscp2:", "FSCP2:")).is_none());
        assert!(wire_sender_facts("fscp2:!!!").is_none());
        assert!(wire_sender_facts("").is_none());
    }

    #[test]
    fn wire_sender_facts_accepts_padded_and_trimmed_bodies() {
        let facts = json!({
            "senderUserUuid": " 7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d ",
            "senderDeviceUuid": "22222222-2222-4222-8222-222222222222",
        });
        let text = facts.to_string();
        let encoded = flora_client_web::fscp_profile::base64url::encode(text.as_bytes());
        let padded = format!("fscp2:{encoded}=");
        let parsed = wire_sender_facts(&format!(" {padded} ")).expect("facts");
        assert_eq!(
            parsed.sender_user_uuid,
            "7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d"
        );
    }

    #[test]
    fn v2_plaintext_projects_text_and_media_blocks() {
        let plain = json!({
            "type": "blocks",
            "version": 2,
            "blocks": [
                { "kind": "text", "body": "Hello" },
                { "kind": "text", "body": "Bob" },
            ],
            "clientCreatedAt": "2026-12-30T10:00:00.000Z",
            "frankingKeyBase64Url": null,
        });
        let message = v2_plaintext_message(&plain).expect("message");
        assert_eq!(message.text, "Hello\nBob");
        assert!(!message.has_media);
        assert!(message.voice.is_none());
        assert!(message.images.is_empty());

        let media = json!({
            "type": "blocks",
            "version": 2,
            "blocks": [{ "kind": "image", "assetUuid": "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa", "encryption": {} }],
        });
        let message = v2_plaintext_message(&media).expect("message");
        assert_eq!(message.text, "");
        assert!(message.has_media);
        assert!(v2_plaintext_message(&json!({ "type": "other" })).is_none());
    }

    #[test]
    fn text_plaintext_is_the_strict_v2_root() {
        let value = text_plaintext_json("Hi", "2026-12-30T10:00:00.000Z");
        assert_eq!(value["type"], json!("blocks"));
        assert_eq!(value["version"], json!(2));
        assert_eq!(value["blocks"][0], json!({ "kind": "text", "body": "Hi" }));
        assert_eq!(value["frankingKeyBase64Url"], Value::Null);
    }

    #[test]
    fn user_devices_parse_validates_ids_and_cap() {
        let value = json!({
            "primaryKeyEpochId": "11111111-1111-4111-8111-111111111111",
            "devices": [{
                "deviceUuid": "22222222-2222-4222-8222-222222222222",
                "deviceKeyId": "33333333-3333-4333-8333-333333333333",
            }],
        });
        let parsed = parse_user_devices(&value).expect("devices");
        assert_eq!(
            parsed.primary_key_epoch_id.as_deref(),
            Some("11111111-1111-4111-8111-111111111111")
        );
        assert_eq!(parsed.devices.len(), 1);
        let empty = parse_user_devices(&json!({ "primaryKeyEpochId": null, "devices": [] }))
            .expect("empty");
        assert!(empty.primary_key_epoch_id.is_none());
        assert!(parse_user_devices(&json!({ "primaryKeyEpochId": 5, "devices": [] })).is_none());
    }

    #[test]
    fn device_bundle_read_is_closed() {
        let read = parse_device_bundle(&json!({
            "status": "pending",
            "bundle": { "deviceUuid": "22222222-2222-4222-8222-222222222222" },
        }))
        .expect("bundle");
        assert_eq!(read.status, "pending");
        assert!(parse_device_bundle(&json!({ "status": "unknown", "bundle": {} })).is_none());
        assert!(
            parse_device_bundle(&json!({ "status": "active", "bundle": {}, "extra": 1 })).is_none()
        );
    }

    #[test]
    fn bundle_identity_checks_all_four_fields() {
        let bundle = json!({
            "userUuid": "11111111-1111-4111-8111-111111111111",
            "deviceUuid": "22222222-2222-4222-8222-222222222222",
            "deviceKeyId": "33333333-3333-4333-8333-333333333333",
            "keyEpochId": "44444444-4444-4444-8444-444444444444",
        });
        let user = "11111111-1111-4111-8111-111111111111";
        let device = "22222222-2222-4222-8222-222222222222";
        let key = "33333333-3333-4333-8333-333333333333";
        let epoch = "44444444-4444-4444-8444-444444444444";
        assert!(verify_bundle_identity(&bundle, user, device, key, epoch));
        assert!(!verify_bundle_identity(
            &bundle,
            user,
            device,
            key,
            "55555555-5555-4555-8555-555555555555"
        ));
        assert!(!verify_bundle_identity(
            &bundle,
            user,
            "55555555-5555-4555-8555-555555555555",
            key,
            epoch
        ));
    }

    #[test]
    fn lease_response_parses_the_closed_shape() {
        let value = json!({
            "deviceKeyBundle": { "deviceUuid": "22222222-2222-4222-8222-222222222222" },
            "lease": {
                "leaseId": "55555555-5555-4555-8555-555555555555",
                "reservedByDeviceUuid": "66666666-6666-4666-8666-666666666666",
                "expiresAt": "2026-12-30T10:05:00.000Z",
                "preKeyId": "77777777-7777-4777-8777-777777777777",
            },
        });
        let lease = parse_lease(&value).expect("lease");
        assert_eq!(
            lease.reserved_by_device_uuid,
            "66666666-6666-4666-8666-666666666666"
        );
        assert_eq!(lease.pre_key_id, "77777777-7777-4777-8777-777777777777");
        let mut broken = value.clone();
        broken["lease"]["preKeyId"] = json!(" ");
        assert!(parse_lease(&broken).is_none());
    }

    #[test]
    fn iso_timestamps_convert_to_unix_seconds() {
        assert_eq!(
            parse_iso8601_unix_seconds("2026-12-30T10:05:00.000Z"),
            Some(1_798_625_100)
        );
        assert_eq!(parse_iso8601_unix_seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_iso8601_unix_seconds("1970-01-01T01:00:00+01:00"),
            Some(0)
        );
        assert!(parse_iso8601_unix_seconds("not a date").is_none());
        assert!(parse_iso8601_unix_seconds("2026-12-30 10:05:00").is_none());
    }

    #[test]
    fn error_codes_read_the_server_object() {
        assert_eq!(
            error_code(r#"{"code":"messaging.e2e.wire.recipients_incomplete","error":"x"}"#),
            Some("messaging.e2e.wire.recipients_incomplete".to_string())
        );
        assert_eq!(error_code(r#"{"Code":"X"}"#), Some("X".to_string()));
        assert_eq!(error_code(r#"{"error":"no code"}"#), None);
        assert_eq!(error_code("not json"), None);
    }
}
