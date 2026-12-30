//! Active `UserDeviceKey` v2 bundle verification (spec §3.2, §8).

use serde_json::{Map, Value};
use uuid::Uuid;

use super::canonical::canonical_json_v2;
use super::hybrid_signature::verify_hybrid_signature_v2;
use super::ids::{decode_base64url_strict_v2, device_key_id_v2};

/// Domains from `fscp_v2.md` §8.
pub const DEVICE_KEY_BUNDLE_DOMAIN: &str = "flora.fscp.v2.device-key-bundle";
pub const ACCOUNT_DEVICE_BINDING_DOMAIN: &str = "flora.fscp.v2.account-device-binding";

/// Summary returned after both signatures and the account binding verify.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedDeviceBundleV2 {
    pub device_key_id: Uuid,
    pub user_uuid: Uuid,
    pub device_uuid: Uuid,
    pub key_epoch_id: Uuid,
    pub bundle_revision: u64,
    pub account_identity_ed25519_public_key: [u8; 32],
    pub account_identity_ml_dsa_65_public_key: Vec<u8>,
    pub one_time_pre_key_count: usize,
    pub preview_key_present: bool,
}

fn object<'a>(value: &'a Value, context: &str) -> Result<&'a Map<String, Value>, String> {
    value
        .as_object()
        .ok_or_else(|| format!("FCS-2 device bundle: {context} must be an object"))
}

fn string<'a>(value: &'a Value, name: &str) -> Result<&'a str, String> {
    value
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("FCS-2 device bundle: missing string field {name}"))
}

fn uuid(value: &Value, name: &str) -> Result<Uuid, String> {
    let raw = string(value, name)?;
    let parsed =
        Uuid::parse_str(raw).map_err(|_| format!("FCS-2 device bundle: invalid UUID in {name}"))?;
    if parsed.to_string() != raw {
        return Err(format!(
            "FCS-2 device bundle: {name} must be a lowercase canonical UUID"
        ));
    }
    Ok(parsed)
}

fn base64url_array<const N: usize>(value: &Value, name: &str) -> Result<[u8; N], String> {
    let bytes = decode_base64url_strict_v2(string(value, name)?)?;
    bytes
        .try_into()
        .map_err(|_| format!("FCS-2 device bundle: {name} must decode to {N} bytes"))
}

fn base64url_vec(value: &Value, name: &str) -> Result<Vec<u8>, String> {
    decode_base64url_strict_v2(string(value, name)?)
}

fn bundle_preimage_value(bundle: &Value) -> Result<Value, String> {
    let mut preimage = bundle.clone();
    let object = preimage
        .as_object_mut()
        .ok_or_else(|| "FCS-2 device bundle: bundle must be an object".to_string())?;
    object.remove("deviceSignature");
    if let Some(account_identity) = object.get_mut("accountIdentity") {
        let account_identity = account_identity
            .as_object_mut()
            .ok_or_else(|| "FCS-2 device bundle: accountIdentity must be an object".to_string())?;
        account_identity.remove("signature");
    }
    Ok(preimage)
}

fn signature_preimage(domain: &str, preimage: &Value) -> Result<Vec<u8>, String> {
    Ok(format!("{domain} | {}", canonical_json_v2(preimage)?).into_bytes())
}

/// Verify an active `UserDeviceKey` v2 bundle: both hybrid signatures, account
/// identity binding, `deviceKeyId` derivation, and basic shape.
pub fn verify_active_device_bundle_v2(bundle: &Value) -> Result<VerifiedDeviceBundleV2, String> {
    let root = object(bundle, "bundle")?;
    if root.get("version").and_then(Value::as_u64) != Some(2) {
        return Err("FCS-2 device bundle: version must be 2".into());
    }
    let bundle_revision = root
        .get("bundleRevision")
        .and_then(Value::as_u64)
        .ok_or_else(|| "FCS-2 device bundle: bundleRevision must be an integer".to_string())?;
    if bundle_revision == 0 {
        return Err("FCS-2 device bundle: bundleRevision must be at least 1".into());
    }

    let user_uuid = uuid(bundle, "userUuid")?;
    let device_uuid = uuid(bundle, "deviceUuid")?;
    let key_epoch_id = uuid(bundle, "keyEpochId")?;
    let declared_device_key_id = uuid(bundle, "deviceKeyId")?;
    let expected_device_key_id = device_key_id_v2(&user_uuid, &device_uuid, &key_epoch_id);
    if declared_device_key_id != expected_device_key_id {
        return Err("FCS-2 device bundle: deviceKeyId does not match the UUIDv5 derivation".into());
    }

    let account_identity = root
        .get("accountIdentity")
        .ok_or_else(|| "FCS-2 device bundle: active bundle requires accountIdentity".to_string())?;
    let account_identity_object = object(account_identity, "accountIdentity")?;
    let account_ed25519_public_key: [u8; 32] =
        base64url_array(account_identity, "ed25519PublicKeyBase64Url")?;
    let account_ml_dsa_public_key: Vec<u8> =
        base64url_vec(account_identity, "mlDsa65PublicKeyBase64Url")?;

    let device_signature = root
        .get("deviceSignature")
        .ok_or_else(|| "FCS-2 device bundle: missing deviceSignature".to_string())?;
    let account_signature = account_identity_object
        .get("signature")
        .ok_or_else(|| "FCS-2 device bundle: missing accountIdentity.signature".to_string())?;

    let device_ed25519_public_key: [u8; 32] =
        base64url_array(bundle, "signingEd25519PublicKeyBase64Url")?;
    let device_ml_dsa_public_key: Vec<u8> =
        base64url_vec(bundle, "signingMlDsa65PublicKeyBase64Url")?;

    let preimage = bundle_preimage_value(bundle)?;
    let device_preimage = signature_preimage(DEVICE_KEY_BUNDLE_DOMAIN, &preimage)?;
    let account_preimage = signature_preimage(ACCOUNT_DEVICE_BINDING_DOMAIN, &preimage)?;

    verify_hybrid_signature_v2(
        &device_ed25519_public_key,
        &device_ml_dsa_public_key,
        &device_preimage,
        &base64url_array(device_signature, "ed25519Base64Url")?,
        &base64url_vec(device_signature, "mlDsa65Base64Url")?,
    )?;
    verify_hybrid_signature_v2(
        &account_ed25519_public_key,
        &account_ml_dsa_public_key,
        &account_preimage,
        &base64url_array(account_signature, "ed25519Base64Url")?,
        &base64url_vec(account_signature, "mlDsa65Base64Url")?,
    )?;

    let one_time_pre_keys = root
        .get("oneTimePreKeys")
        .and_then(Value::as_array)
        .ok_or_else(|| "FCS-2 device bundle: oneTimePreKeys must be an array".to_string())?;
    let preview_key = root
        .get("previewKey")
        .ok_or_else(|| "FCS-2 device bundle: previewKey must be object or null".to_string())?;
    if !preview_key.is_null() && !preview_key.is_object() {
        return Err("FCS-2 device bundle: previewKey must be object or null".into());
    }

    Ok(VerifiedDeviceBundleV2 {
        device_key_id: declared_device_key_id,
        user_uuid,
        device_uuid,
        key_epoch_id,
        bundle_revision,
        account_identity_ed25519_public_key: account_ed25519_public_key,
        account_identity_ml_dsa_65_public_key: account_ml_dsa_public_key,
        one_time_pre_key_count: one_time_pre_keys.len(),
        preview_key_present: preview_key.is_object(),
    })
}
