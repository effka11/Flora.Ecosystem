//! Organizer v2 server validation (`fscp_v2.md` §13; feature `fcs2`).
//!
//! The module stores the wire as an opaque blob and never decrypts it. This
//! validator enforces the §13 server rules against a caller-provided owner
//! device-registry snapshot (the port lives in
//! `flora_chat_organizer_contracts` and is implemented by `flora-messaging`,
//! which owns the device tables):
//!
//! 1. strict `fscporg2:` structure, field set, limits and recipient order
//!    (`fscp_core::v2::organizer`, pure);
//! 2. `ownerUserUuid` == authenticated owner;
//! 3. `keyEpochId` == owner's current primary v2 epoch;
//! 4. `recipients[]` == exactly the active owner devices of that epoch;
//! 5. `senderSigningPublicKey` == one active device registry key;
//! 6. hybrid signature;
//! 7. `revision` is applied later by the repository CAS (`stored + 1`, `409` on
//!    a race) — see `OrganizerService::put`.
//!
//! Key material never enters logs or the database: this module only compares
//! public halves and returns the parsed envelope.

use std::collections::BTreeSet;
use std::sync::Arc;

use flora_chat_organizer_contracts::{
    OrganizerDeviceKeysV2, OrganizerDeviceRegistryPort, OrganizerOwnerRegistryV2,
};
use fscp_core::v2::decode_base64url_strict_v2;
use fscp_core::v2::organizer::{
    OrganizerEnvelopeV2, OrganizerRecipientV2, parse_fscporg2_wire_v2,
    verify_organizer_signature_v2,
};
use uuid::Uuid;

/// Why an organizer v2 write was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum OrganizerV2Reject {
    /// §13 structure/limit rule from the core parser.
    Malformed(&'static str),
    /// `ownerUserUuid` differs from the authenticated user.
    OwnerMismatch,
    /// `keyEpochId` is not the owner's current primary epoch.
    EpochMismatch,
    /// The registry has no active v2 primary epoch or is internally inconsistent.
    RegistryUnavailable,
    /// `recipients[]` is not exactly the active device set.
    RecipientsMismatch,
    /// `senderSigningPublicKey` is not an active device registry key.
    SenderKeyMismatch,
    /// Either hybrid signature half failed.
    SignatureInvalid,
}

impl OrganizerV2Reject {
    /// Stable test-facing rule label (shared with the harness golden).
    #[must_use]
    pub fn rule(self) -> &'static str {
        match self {
            Self::Malformed(rule) => rule,
            Self::OwnerMismatch => "owner_mismatch",
            Self::EpochMismatch => "epoch_mismatch",
            Self::RegistryUnavailable => "registry_unavailable",
            Self::RecipientsMismatch => "recipients_mismatch",
            Self::SenderKeyMismatch => "sender_key_mismatch",
            Self::SignatureInvalid => "signature",
        }
    }
}

/// §13 organizer v2 validator over the owner device-registry port.
#[derive(Clone)]
pub struct OrganizerV2Service {
    registry: Arc<dyn OrganizerDeviceRegistryPort>,
}

impl OrganizerV2Service {
    /// Build the validator over an already-composed registry port.
    pub fn new(registry: Arc<dyn OrganizerDeviceRegistryPort>) -> Self {
        Self { registry }
    }

    /// Validate one `fscporg2:` wire submitted by `authenticated_owner`.
    ///
    /// Returns the parsed envelope (used for `revision` and nothing else). The
    /// payload is never decrypted and never logged.
    pub async fn validate(
        &self,
        authenticated_owner: Uuid,
        wire: &str,
    ) -> Result<OrganizerEnvelopeV2, OrganizerV2Reject> {
        let envelope = parse_fscporg2_wire_v2(wire)
            .map_err(|error| OrganizerV2Reject::Malformed(error.rule()))?;
        if envelope.owner_user_uuid != authenticated_owner {
            return Err(OrganizerV2Reject::OwnerMismatch);
        }

        let registry = self
            .registry
            .owner_primary_registry(authenticated_owner)
            .await
            .map_err(|_| OrganizerV2Reject::RegistryUnavailable)?
            .ok_or(OrganizerV2Reject::RegistryUnavailable)?;
        if registry.owner_user_uuid != authenticated_owner {
            return Err(OrganizerV2Reject::RegistryUnavailable);
        }
        if envelope.key_epoch_id != registry.key_epoch_id {
            return Err(OrganizerV2Reject::EpochMismatch);
        }
        if !registry_is_account_bound(&registry) {
            return Err(OrganizerV2Reject::RegistryUnavailable);
        }
        check_recipients(&registry, &envelope.recipients)?;
        signer_device(&registry, &envelope)?;

        verify_organizer_signature_v2(&envelope)
            .map_err(|_| OrganizerV2Reject::SignatureInvalid)?;
        Ok(envelope)
    }
}

/// §13 "recipients[] — exactly the active owner devices of that epoch".
fn check_recipients(
    registry: &OrganizerOwnerRegistryV2,
    recipients: &[OrganizerRecipientV2],
) -> Result<(), OrganizerV2Reject> {
    let active: BTreeSet<(Uuid, Uuid)> = registry
        .active_devices
        .iter()
        .map(|device| (device.device_uuid, device.device_key_id))
        .collect();
    let sent: BTreeSet<(Uuid, Uuid)> = recipients
        .iter()
        .map(|recipient| (recipient.device_uuid, recipient.recipient_device_key_id))
        .collect();
    if active.is_empty() || active != sent {
        return Err(OrganizerV2Reject::RecipientsMismatch);
    }
    Ok(())
}

/// §13 "senderSigningPublicKey == registry": exactly one active device signs.
fn signer_device<'a>(
    registry: &'a OrganizerOwnerRegistryV2,
    envelope: &OrganizerEnvelopeV2,
) -> Result<&'a OrganizerDeviceKeysV2, OrganizerV2Reject> {
    let mut matches = registry.active_devices.iter().filter(|device| {
        signing_key_matches(device, envelope) && account_identity_matches(registry, device)
    });
    let signer = matches.next().ok_or(OrganizerV2Reject::SenderKeyMismatch)?;
    if matches.next().is_some() {
        // Two active devices publishing the same signing keys is a registry
        // inconsistency, not a wire problem; fail closed.
        return Err(OrganizerV2Reject::RegistryUnavailable);
    }
    Ok(signer)
}

fn signing_key_matches(device: &OrganizerDeviceKeysV2, envelope: &OrganizerEnvelopeV2) -> bool {
    let Ok(ed25519) = decode_base64url_strict_v2(&device.signing_ed25519_public_key_base64_url)
    else {
        return false;
    };
    let Ok(ml_dsa) = decode_base64url_strict_v2(&device.signing_ml_dsa65_public_key_base64_url)
    else {
        return false;
    };
    ed25519 == envelope.sender_signing_public_key.ed25519_public_key
        && ml_dsa == envelope.sender_signing_public_key.ml_dsa_65_public_key
}

/// Every active device must carry the epoch account identity (§3.2/D54).
fn account_identity_matches(
    registry: &OrganizerOwnerRegistryV2,
    device: &OrganizerDeviceKeysV2,
) -> bool {
    device.account_identity_ed25519_public_key_base64_url
        == registry.epoch_account_identity_ed25519_public_key_base64_url
        && device.account_identity_ml_dsa65_public_key_base64_url
            == registry.epoch_account_identity_ml_dsa65_public_key_base64_url
}

/// A registry is usable only when every device is account-bound to the epoch.
fn registry_is_account_bound(registry: &OrganizerOwnerRegistryV2) -> bool {
    registry
        .active_devices
        .iter()
        .all(|device| account_identity_matches(registry, device))
}

/// Golden fixtures shared by the organizer v2 unit tests and the crate's HTTP
/// route tests. Integration tests keep their own copy: they link the crate as a
/// library and cannot see `#[cfg(test)]` items.
#[cfg(test)]
pub(crate) mod test_support {
    use flora_chat_organizer_contracts::{
        BoxFuture, OrganizerDeviceKeysV2, OrganizerDeviceRegistryPort, OrganizerOwnerRegistryV2,
    };
    use serde_json::Value;
    use uuid::Uuid;

    use super::OrganizerV2Service;

    pub(crate) const GOLDEN: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../../tools/fscp_harness/goldens/organizer_v2.json"
    ));

    /// Registry snapshot of the golden owner, or `None` for "owner has no v2
    /// primary epoch".
    pub(crate) struct StaticRegistry(pub(crate) Option<OrganizerOwnerRegistryV2>);

    impl OrganizerDeviceRegistryPort for StaticRegistry {
        fn owner_primary_registry(
            &self,
            _owner_user_uuid: Uuid,
        ) -> BoxFuture<'_, Result<Option<OrganizerOwnerRegistryV2>, String>> {
            let registry = self.0.clone();
            Box::pin(async move { Ok(registry) })
        }
    }

    /// Fails the test when consulted: proves a wire never reached the v2
    /// validator (a `fscporg1:` put must stay on the v1 path).
    pub(crate) struct PanicRegistry;

    impl OrganizerDeviceRegistryPort for PanicRegistry {
        fn owner_primary_registry(
            &self,
            _owner_user_uuid: Uuid,
        ) -> BoxFuture<'_, Result<Option<OrganizerOwnerRegistryV2>, String>> {
            Box::pin(async { panic!("v2 device registry must not be consulted") })
        }
    }

    pub(crate) fn golden() -> Value {
        serde_json::from_str(GOLDEN).expect("organizer golden")
    }

    pub(crate) fn string(value: &Value, pointer: &str) -> String {
        value
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("missing {pointer}"))
            .to_string()
    }

    pub(crate) fn uuid(value: &Value, pointer: &str) -> Uuid {
        Uuid::parse_str(&string(value, pointer)).expect("uuid")
    }

    /// Wire of the named harness negative case.
    pub(crate) fn negative_wire(label: &str) -> String {
        golden()["negatives"]
            .as_array()
            .expect("negatives")
            .iter()
            .find(|case| case["label"] == label)
            .and_then(|case| case["wire"].as_str())
            .unwrap_or_else(|| panic!("negative case {label}"))
            .to_string()
    }

    pub(crate) fn golden_wire(golden: &Value) -> String {
        string(golden, "/wire")
    }

    pub(crate) fn service(registry: Option<OrganizerOwnerRegistryV2>) -> OrganizerV2Service {
        OrganizerV2Service::new(std::sync::Arc::new(StaticRegistry(registry)))
    }

    pub(crate) fn registry_from_golden(golden: &Value) -> OrganizerOwnerRegistryV2 {
        let devices = golden["registry"]["activeDevices"]
            .as_array()
            .expect("activeDevices")
            .iter()
            .map(|device| OrganizerDeviceKeysV2 {
                device_uuid: Uuid::parse_str(device["deviceUuid"].as_str().unwrap()).unwrap(),
                device_key_id: Uuid::parse_str(device["deviceKeyId"].as_str().unwrap()).unwrap(),
                signed_pre_key_dh_public_key_base64_url: device["signedPreKeyDhPublicKeyBase64Url"]
                    .as_str()
                    .unwrap()
                    .to_string(),
                signed_pre_key_ml_kem_public_key_base64_url:
                    device["signedPreKeyMlKemPublicKeyBase64Url"]
                        .as_str()
                        .unwrap()
                        .to_string(),
                signing_ed25519_public_key_base64_url: device["signingEd25519PublicKeyBase64Url"]
                    .as_str()
                    .unwrap()
                    .to_string(),
                signing_ml_dsa65_public_key_base64_url: device["signingMlDsa65PublicKeyBase64Url"]
                    .as_str()
                    .unwrap()
                    .to_string(),
                account_identity_ed25519_public_key_base64_url:
                    device["accountIdentityEd25519PublicKeyBase64Url"]
                        .as_str()
                        .unwrap()
                        .to_string(),
                account_identity_ml_dsa65_public_key_base64_url:
                    device["accountIdentityMlDsa65PublicKeyBase64Url"]
                        .as_str()
                        .unwrap()
                        .to_string(),
            })
            .collect();
        OrganizerOwnerRegistryV2 {
            owner_user_uuid: uuid(golden, "/registry/ownerUserUuid"),
            key_epoch_id: uuid(golden, "/registry/keyEpochId"),
            epoch_account_identity_ed25519_public_key_base64_url: string(
                golden,
                "/registry/epochAccountIdentityEd25519PublicKeyBase64Url",
            ),
            epoch_account_identity_ml_dsa65_public_key_base64_url: string(
                golden,
                "/registry/epochAccountIdentityMlDsa65PublicKeyBase64Url",
            ),
            active_devices: devices,
        }
    }
}

#[cfg(test)]
mod tests {
    use fscp_core::v2::encode_base64url_v2;

    use super::test_support::{
        golden, golden_wire, negative_wire, registry_from_golden, service, uuid,
    };
    use super::*;

    #[tokio::test]
    async fn matching_registry_accepts_the_golden_wire() {
        let golden = golden();
        let envelope = service(Some(registry_from_golden(&golden)))
            .validate(
                uuid(&golden, "/inputs/ownerUserUuid"),
                &golden_wire(&golden),
            )
            .await
            .expect("accepted");
        assert_eq!(envelope.revision, 3);
        assert_eq!(envelope.recipients.len(), 3);
    }

    #[tokio::test]
    async fn foreign_authenticated_user_is_rejected() {
        let golden = golden();
        let error = service(Some(registry_from_golden(&golden)))
            .validate(Uuid::from_u128(0xdead), &golden_wire(&golden))
            .await
            .expect_err("foreign owner");
        assert_eq!(error, OrganizerV2Reject::OwnerMismatch);
    }

    #[tokio::test]
    async fn missing_registry_fails_closed() {
        let golden = golden();
        let error = service(None)
            .validate(
                uuid(&golden, "/inputs/ownerUserUuid"),
                &golden_wire(&golden),
            )
            .await
            .expect_err("no registry");
        assert_eq!(error, OrganizerV2Reject::RegistryUnavailable);
    }

    #[tokio::test]
    async fn epoch_drift_is_rejected() {
        let golden = golden();
        let mut registry = registry_from_golden(&golden);
        registry.key_epoch_id = Uuid::from_u128(0xfeed);
        let error = service(Some(registry))
            .validate(
                uuid(&golden, "/inputs/ownerUserUuid"),
                &golden_wire(&golden),
            )
            .await
            .expect_err("epoch drift");
        assert_eq!(error, OrganizerV2Reject::EpochMismatch);
    }

    #[tokio::test]
    async fn recipient_set_must_equal_the_active_devices() {
        let golden = golden();
        let mut missing = registry_from_golden(&golden);
        missing.active_devices.pop();
        let error = service(Some(missing))
            .validate(
                uuid(&golden, "/inputs/ownerUserUuid"),
                &golden_wire(&golden),
            )
            .await
            .expect_err("missing device");
        assert_eq!(error, OrganizerV2Reject::RecipientsMismatch);

        let mut extra = registry_from_golden(&golden);
        let mut device = extra.active_devices[0].clone();
        device.device_uuid = Uuid::from_u128(0x1234);
        device.device_key_id = Uuid::from_u128(0x1235);
        extra.active_devices.push(device);
        let error = service(Some(extra))
            .validate(
                uuid(&golden, "/inputs/ownerUserUuid"),
                &golden_wire(&golden),
            )
            .await
            .expect_err("extra device");
        assert_eq!(error, OrganizerV2Reject::RecipientsMismatch);
    }

    #[tokio::test]
    async fn signing_key_must_be_an_active_registry_key() {
        let golden = golden();
        let mut registry = registry_from_golden(&golden);
        for device in &mut registry.active_devices {
            if device.device_uuid == uuid(&golden, "/inputs/signingDeviceUuid") {
                device.signing_ed25519_public_key_base64_url = encode_base64url_v2(&[9u8; 32]);
            }
        }
        let error = service(Some(registry))
            .validate(
                uuid(&golden, "/inputs/ownerUserUuid"),
                &golden_wire(&golden),
            )
            .await
            .expect_err("unknown signer");
        assert_eq!(error, OrganizerV2Reject::SenderKeyMismatch);
    }

    #[tokio::test]
    async fn registry_account_identity_must_match_the_epoch() {
        let golden = golden();
        let mut registry = registry_from_golden(&golden);
        registry.active_devices[0].account_identity_ed25519_public_key_base64_url =
            encode_base64url_v2(&[5u8; 32]);
        let error = service(Some(registry))
            .validate(
                uuid(&golden, "/inputs/ownerUserUuid"),
                &golden_wire(&golden),
            )
            .await
            .expect_err("unbound device");
        assert_eq!(error, OrganizerV2Reject::RegistryUnavailable);
    }

    #[tokio::test]
    async fn tampered_signature_is_rejected() {
        let golden = golden();
        let tampered = negative_wire("tampered ed25519 signature half");
        let error = service(Some(registry_from_golden(&golden)))
            .validate(uuid(&golden, "/inputs/ownerUserUuid"), &tampered)
            .await
            .expect_err("bad signature");
        assert_eq!(error, OrganizerV2Reject::SignatureInvalid);
    }

    #[tokio::test]
    async fn structural_rules_are_reported_with_their_label() {
        let golden = golden();
        for case in golden["negatives"].as_array().unwrap() {
            let (Some(wire), Some(expected)) =
                (case["wire"].as_str(), case["expectedRule"].as_str())
            else {
                continue;
            };
            if expected == "signature" {
                continue;
            }
            let error = service(Some(registry_from_golden(&golden)))
                .validate(uuid(&golden, "/inputs/ownerUserUuid"), wire)
                .await
                .expect_err("structural negative");
            assert_eq!(error.rule(), expected, "negative: {}", case["label"]);
        }
    }

    #[tokio::test]
    async fn v1_wire_is_not_routed_to_the_v2_validator() {
        let golden = golden();
        assert!(!fscp_core::v2::is_organizer_v2_wire("fscporg1:AAAA"));
        let error = service(Some(registry_from_golden(&golden)))
            .validate(uuid(&golden, "/inputs/ownerUserUuid"), "fscporg1:AAAA")
            .await
            .expect_err("v1 wire");
        assert_eq!(error.rule(), "prefix");
    }
}
