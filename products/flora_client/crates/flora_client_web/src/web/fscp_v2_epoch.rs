#![forbid(unsafe_code)]
//! Web FCS-2 epoch bootstrap (`FCS2-5a`): the host side of the one-time `POST .../epochs`.
//!
//! Owner: `Flora.Client`. The kernel (`flora-client-fscp::v2_bootstrap`) owns every byte and every
//! state decision: the exact request body, the pending-first resume, the FSM proof rules and the
//! apply-before-clear order. This module only turns that orchestration into the browser seam:
//!
//! - [`WebV2EpochApi`] implements the kernel's [`FscpV2EpochApi`] over the existing
//!   [`JsTransport`] callback, adds the `postEpochs` operation and persists the sealed store
//!   **before** the JS exchange, so a lost response or a crash still replays the same bytes.
//! - [`WebV2BootstrapRequestV2`] is the closed camelCase input of the host call; every field,
//!   type and base64url length is checked before the store is touched.
//! - [`bootstrap_epoch_with`] drives the four account states (`notInitialized`, `locked`,
//!   `activeNewEpoch`, `active`) through the kernel and writes the durable revision afterwards.
//! - [`discard_pending_bootstrap`] is the explicit reset when the proof itself must be renewed.
//!
//! # Wire shapes
//!
//! Request: `{"op": "postEpochs", "payload": <exact §3.5/§3.6 body>}`. The host answers either
//! `{"ok": true, ...}` or `{"ok": false, "error": {"status": <u16>, "code": <§16 code>}}`; the code
//! is classified with [`classify_epoch_rotation_code_v2`]. An error without a `code` falls back to
//! the frozen v1 taxonomy ([`parse_transport_reply`]), so a `409` without a code still becomes a
//! status failure rather than a refusal outcome.
//!
//! Outcome: `{"status": "bootstrapped", "newKeyEpochId": "..."}` or
//! `{"status": "rejected", "code": "notAllowed" | "stepUpRequired" | ... | "unknown"}`.
//!
//! # Secrets
//!
//! `passphrase`, `stepUpToken` and the device private halves never cross this module as copied
//! values: the request keeps them owned, the identity halves are borrowed from the material's
//! export for the duration of one call, and no `Debug` impl prints them. `previewKey` is `None`
//! for a web device (D28).
//!
//! # Deliberately absent
//!
//! No wasm export, no TS flow and no UI trigger: those are the next slice (`56c`). The module is
//! platform-neutral Rust that any host harness or a later entry point can call.

use std::collections::BTreeSet;
use std::rc::Rc;

use flora_client::TransportError;
use flora_client_fscp::v2::{SecureRandom, decode_base64url_strict_v2};
use flora_client_fscp::v2_bootstrap::{
    BackupAccountIdentityKeysV2, FscpV2BootstrapAccountStateV2, FscpV2BootstrapError,
    FscpV2BootstrapVault, FscpV2EpochBootstrapOutcomeV2, FscpV2EpochBootstrapV2,
    bootstrap_epoch_v2, discard_pending_epoch_bootstrap_v2, retry_pending_epoch_bootstrap_v2,
};
use flora_client_fscp::v2_material::FscpV2DeviceMaterialSpecV2;
use flora_client_fscp::v2_rotation::{FscpV2EpochApi, FscpV2EpochPostOutcomeV2};
use fscp_client::v2::{
    BackupSealParamsV2, EpochRotationRejectV2, FSCP_V2_MAX_ONE_TIME_PREKEYS,
    RotationDevicePublicKeysV2, RotationOneTimePreKeyV2, classify_epoch_rotation_code_v2,
};
use fscp_crypto::v2::{AEAD_NONCE_BYTES, RootKey};
use serde_json::{Map, Value, json};
use uuid::Uuid;
use zeroize::Zeroize;

use super::fscp_transport::{
    FscpTransportOperation, FscpTransportReply, FscpTransportRequest, FscpV2EpochReply,
    JsTransport, parse_epoch_reply, parse_transport_reply,
};
use super::fscp_v2_facade::WebFscpV2FacadeError;
use super::fscp_v2_store::WebFscpV2Store;

/// Argon2id salt length of the first-epoch backup (`fscp_v2.md` §10.1).
const BACKUP_SALT_BYTES: usize = 16;
/// Upper bound of the client-only backup passphrase accepted from the JS boundary.
const MAX_PASSPHRASE_BYTES: usize = 1024;
/// Upper bound of the optional step-up token accepted from the JS boundary.
const MAX_STEP_UP_TOKEN_BYTES: usize = 4096;
/// Upper bound of an ISO-8601 timestamp accepted from the JS boundary.
const MAX_TIMESTAMP_BYTES: usize = 64;

/// Every field [`WebV2BootstrapRequestV2::from_json`] accepts.
const REQUEST_FIELDS: &[&str] = &[
    "accountState",
    "newKeyEpochId",
    "idempotencyKey",
    "uxConfirmationId",
    "accountRecoverySessionId",
    "stepUpToken",
    "deviceUuid",
    "signedPreKeyId",
    "oneTimePreKeyIds",
    "passphrase",
    "saltBase64Url",
    "nonceBase64Url",
    "backupKeyId",
    "createdAt",
    "updatedAt",
];

// ---------------------------------------------------------------------------
// Transport adapter
// ---------------------------------------------------------------------------

/// The kernel's [`FscpV2EpochApi`] over one [`JsTransport`] and one sealed store.
///
/// `post_epochs` persists the store first, but only when the store is durable: a realm-local store
/// has nothing to write, and production always opens the durable one. A persistence failure is
/// reported as [`TransportError::Protocol`], so the kernel keeps the pending body and the host
/// decides whether to retry.
pub struct WebV2EpochApi<T> {
    store: Rc<WebFscpV2Store>,
    transport: T,
}

impl<T> WebV2EpochApi<T> {
    /// Wrap one durable (or realm-local) store and one host transport.
    #[must_use]
    pub fn new(store: Rc<WebFscpV2Store>, transport: T) -> Self {
        Self { store, transport }
    }
}

impl<T: JsTransport> FscpV2EpochApi for WebV2EpochApi<T> {
    async fn post_epochs(&self, body: &Value) -> Result<FscpV2EpochPostOutcomeV2, TransportError> {
        // Persist strictly before the JS exchange: a host that never answers must still find the
        // pending body (and its idempotency key) in the sealed store on the next start.
        if self.store.is_durable() {
            self.store
                .persist()
                .await
                .map_err(|_| TransportError::Protocol)?;
        }
        let request = FscpTransportRequest {
            operation: FscpTransportOperation::EpochsPost,
            owner_user_uuid: None,
            payload: Some(body),
        };
        let raw = self.transport.send(request.to_json()).await;
        match parse_epoch_reply(&raw) {
            Some(FscpV2EpochReply::Accepted) => Ok(FscpV2EpochPostOutcomeV2::Accepted),
            Some(FscpV2EpochReply::Rejected { code }) => Ok(FscpV2EpochPostOutcomeV2::Rejected(
                classify_epoch_rotation_code_v2(&code).unwrap_or(EpochRotationRejectV2::Unknown),
            )),
            // An error without a §16 `code` is not an epoch refusal: let the frozen v1 taxonomy
            // decide (a `409`-style answer becomes a status failure the kernel retries).
            None => match parse_transport_reply(&raw) {
                Some(FscpTransportReply::Failure(error)) => Err(error),
                _ => Err(TransportError::Protocol),
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Request DTO
// ---------------------------------------------------------------------------

/// Closed camelCase input of [`bootstrap_epoch_with`].
///
/// The struct owns the passphrase and the optional step-up token, so it has no `Debug` impl; both
/// secrets are wiped on drop. All ids are parsed and the two base64url fields are length-checked
/// by [`Self::from_json`]; the kernel still validates the nil/empty rules, because those are
/// protocol decisions.
pub struct WebV2BootstrapRequestV2 {
    /// Current account FSM state (D18/D32).
    pub account_state: FscpV2BootstrapAccountStateV2,
    /// New primary epoch.
    pub new_key_epoch_id: Uuid,
    /// Caller-generated idempotency key; retries reuse it.
    pub idempotency_key: Uuid,
    /// Explicit UI confirmation of the data-loss message (§3.5).
    pub ux_confirmation_id: Uuid,
    /// Fresh account-recovery session for `locked`/`active_new_epoch`.
    pub account_recovery_session_id: Option<Uuid>,
    /// Fresh step-up token for `active`.
    pub step_up_token: Option<String>,
    /// Genesis device of the new epoch.
    pub device_uuid: Uuid,
    /// Signed pre-key id of the genesis device.
    pub signed_pre_key_id: Uuid,
    /// One-time pre-key ids of the genesis device (0..=48, unique).
    pub one_time_pre_key_ids: Vec<Uuid>,
    /// Client-only backup passphrase (D40).
    pub passphrase: String,
    /// 16-byte Argon2id salt of the first-epoch backup.
    pub salt: [u8; BACKUP_SALT_BYTES],
    /// 24-byte XChaCha20-Poly1305 nonce of the first-epoch backup.
    pub nonce: [u8; AEAD_NONCE_BYTES],
    /// `backupKeyId` of the new record.
    pub backup_key_id: Uuid,
    /// `createdAt` of the new record.
    pub created_at: String,
    /// `updatedAt` of this write.
    pub updated_at: String,
}

impl WebV2BootstrapRequestV2 {
    /// Parse the closed request object.
    ///
    /// # Errors
    ///
    /// [`WebFscpV2FacadeError::Malformed`] for a non-object root, an unknown field, a missing
    /// field, a wrong JSON type, an unparsable UUID, a `oneTimePreKeyIds` pool above the §3.3 cap
    /// or with a duplicate id, a salt that is not exactly 16 bytes, or a nonce that is not exactly
    /// 24 bytes.
    pub fn from_json(value: &Value) -> Result<Self, WebFscpV2FacadeError> {
        let object = as_object(value, "request")?;
        if object
            .keys()
            .any(|key| !REQUEST_FIELDS.contains(&key.as_str()))
        {
            return Err(WebFscpV2FacadeError::Malformed("request"));
        }
        let step_up_token = optional_string(object, "stepUpToken")?;
        if step_up_token
            .as_ref()
            .is_some_and(|token| token.len() > MAX_STEP_UP_TOKEN_BYTES)
        {
            return Err(WebFscpV2FacadeError::Malformed("stepUpToken"));
        }
        let passphrase = required_string(object, "passphrase")?;
        if passphrase.len() > MAX_PASSPHRASE_BYTES {
            return Err(WebFscpV2FacadeError::Malformed("passphrase"));
        }
        let created_at = required_string(object, "createdAt")?;
        let updated_at = required_string(object, "updatedAt")?;
        if created_at.len() > MAX_TIMESTAMP_BYTES || updated_at.len() > MAX_TIMESTAMP_BYTES {
            return Err(WebFscpV2FacadeError::Malformed("timestamp"));
        }
        Ok(Self {
            account_state: account_state(object)?,
            new_key_epoch_id: required_uuid(object, "newKeyEpochId")?,
            idempotency_key: required_uuid(object, "idempotencyKey")?,
            ux_confirmation_id: required_uuid(object, "uxConfirmationId")?,
            account_recovery_session_id: optional_uuid(object, "accountRecoverySessionId")?,
            step_up_token,
            device_uuid: required_uuid(object, "deviceUuid")?,
            signed_pre_key_id: required_uuid(object, "signedPreKeyId")?,
            one_time_pre_key_ids: one_time_pre_key_ids(object)?,
            passphrase,
            salt: fixed_base64(object, "saltBase64Url")?,
            nonce: fixed_base64(object, "nonceBase64Url")?,
            backup_key_id: required_uuid(object, "backupKeyId")?,
            created_at,
            updated_at,
        })
    }

    /// Wipe the secret fields in place; [`Drop`] calls this so a parsed request never leaves its
    /// passphrase or step-up token behind in freed memory.
    fn wipe_secrets(&mut self) {
        self.passphrase.zeroize();
        if let Some(token) = self.step_up_token.as_mut() {
            token.zeroize();
        }
    }
}

impl Drop for WebV2BootstrapRequestV2 {
    fn drop(&mut self) {
        self.wipe_secrets();
    }
}

// ---------------------------------------------------------------------------
// Outcome
// ---------------------------------------------------------------------------

/// Result of [`bootstrap_epoch_with`] after the kernel decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum WebV2BootstrapOutcomeV2 {
    /// The server created the first v2 primary epoch and the local history was started.
    Bootstrapped {
        /// New primary epoch.
        new_key_epoch_id: Uuid,
    },
    /// The server refused the bootstrap; the local history is unchanged.
    Rejected(EpochRotationRejectV2),
}

impl WebV2BootstrapOutcomeV2 {
    /// Serialize the closed outcome object.
    #[must_use]
    pub fn to_json(&self) -> Value {
        match self {
            Self::Bootstrapped { new_key_epoch_id } => json!({
                "status": "bootstrapped",
                "newKeyEpochId": new_key_epoch_id,
            }),
            Self::Rejected(reject) => json!({
                "status": "rejected",
                "code": reject_code(*reject),
            }),
        }
    }
}

/// Wire name of one §16 refusal.
fn reject_code(reject: EpochRotationRejectV2) -> &'static str {
    match reject {
        EpochRotationRejectV2::NotAllowed => "notAllowed",
        EpochRotationRejectV2::StepUpRequired => "stepUpRequired",
        EpochRotationRejectV2::RevisionConflict => "revisionConflict",
        EpochRotationRejectV2::EpochMismatch => "epochMismatch",
        EpochRotationRejectV2::IdentityConflict => "identityConflict",
        EpochRotationRejectV2::UnsupportedVersion => "unsupportedVersion",
        EpochRotationRejectV2::KdfNotAllowed => "kdfNotAllowed",
        EpochRotationRejectV2::Unknown => "unknown",
        _ => "unknown",
    }
}

// ---------------------------------------------------------------------------
// Orchestration
// ---------------------------------------------------------------------------

/// Create the first v2 primary epoch for the store's owner.
///
/// Order of operations (`fscp_v2.md` §3.5/§3.6, D18/D29/D32):
///
/// 1. a persisted pending bootstrap wins over everything: it is re-sent byte-for-byte, without
///    regenerating material and without re-running the FSM presence checks;
/// 2. otherwise the FSM proof presence is checked; an `active` account without a step-up token is
///    the `StepUpRequired` outcome and nothing local changes;
/// 3. stale device material is dropped, the genesis device of the new epoch is generated from
///    `rng`, and the identity/device/seal inputs are assembled for the kernel;
/// 4. the kernel builds, seals, persists and posts the exact body (the transport persists again
///    strictly before the JS call), applies the accepted epoch and drops the pending record;
/// 5. a durable store is persisted once more, so the applied epoch/pin/watermark and the cleared
///    pending state survive a reload.
///
/// # Errors
///
/// [`WebFscpV2FacadeError::Malformed`] for an owner that is not a UUID or a failed entropy
/// source, [`WebFscpV2FacadeError::Store`] for the store itself, and
/// [`WebFscpV2FacadeError::Bootstrap`] for every kernel refusal or transport failure.
pub async fn bootstrap_epoch_with<A, R>(
    store: &WebFscpV2Store,
    api: &A,
    rng: &mut R,
    request: &WebV2BootstrapRequestV2,
) -> Result<WebV2BootstrapOutcomeV2, WebFscpV2FacadeError>
where
    A: FscpV2EpochApi,
    R: SecureRandom + ?Sized,
{
    let owner = store.owner_norm().to_owned();
    let user_uuid =
        Uuid::parse_str(&owner).map_err(|_| WebFscpV2FacadeError::Malformed("owner"))?;

    if store.get_pending_bootstrap(&owner).await?.is_some() {
        let mut vault: &WebFscpV2Store = store;
        let outcome = retry_pending_epoch_bootstrap_v2(api, &mut vault, &owner)
            .await
            .map_err(WebFscpV2FacadeError::Bootstrap)?;
        persist_if_durable(store).await?;
        return outcome_from_kernel(outcome);
    }

    if let Some(reject) = request
        .account_state
        .check_proof_presence(
            request.account_recovery_session_id,
            request.step_up_token.as_deref(),
        )
        .map_err(|error| WebFscpV2FacadeError::Bootstrap(FscpV2BootstrapError::Bootstrap(error)))?
    {
        return Ok(WebV2BootstrapOutcomeV2::Rejected(reject));
    }

    // A bootstrap starts a fresh device/epoch: any material of an earlier attempt must not leak
    // into the new bundle.
    store.clear_device_material()?;
    let spec = FscpV2DeviceMaterialSpecV2 {
        user_uuid,
        device_uuid: request.device_uuid,
        key_epoch_id: request.new_key_epoch_id,
        signed_pre_key_id: request.signed_pre_key_id,
        one_time_pre_key_ids: request.one_time_pre_key_ids.clone(),
    };
    store.ensure_device_material_with_rng(rng, &spec)?;
    let material = store
        .device_material()?
        .ok_or(WebFscpV2FacadeError::MissingDeviceMaterial)?;

    let mut root = [0_u8; 32];
    rng.fill_bytes(&mut root)
        .map_err(|_| WebFscpV2FacadeError::Malformed("random"))?;
    let root_key = RootKey::from_bytes(root);

    let identity_dh_public_key = *material.identity_dh_public_key().as_bytes();
    let signing_ed25519_public_key = material.signing_ed25519_public_key();
    let signing_ml_dsa_65_public_key = material.signing_ml_dsa_65_public_key();
    let signed_pre_key_dh_public_key = *material.signed_pre_key_dh_public_key().as_bytes();
    let signed_pre_key_ml_kem_public_key = material.signed_pre_key_ml_kem_public_key().to_bytes();
    let one_time_pre_key_publics = material.one_time_pre_key_publics();
    let one_time_pre_keys: Vec<RotationOneTimePreKeyV2<'_>> = one_time_pre_key_publics
        .iter()
        .map(|entry| RotationOneTimePreKeyV2 {
            pre_key_id: entry.pre_key_id,
            dh_public_key: &entry.dh_public_key,
            ml_kem_public_key: &entry.ml_kem_public_key,
        })
        .collect();
    let device = RotationDevicePublicKeysV2 {
        device_uuid: material.device_uuid(),
        identity_dh_public_key: &identity_dh_public_key,
        signing_ed25519_public_key: &signing_ed25519_public_key,
        signing_ml_dsa_65_public_key: &signing_ml_dsa_65_public_key,
        signed_pre_key_id: material.signed_pre_key_id(),
        signed_pre_key_dh_public_key: &signed_pre_key_dh_public_key,
        signed_pre_key_ml_kem_public_key: &signed_pre_key_ml_kem_public_key,
        one_time_pre_keys: &one_time_pre_keys,
        // The web host publishes no preview key (§3.3, D28/D39).
        preview_key: None,
    };

    let parts = material.export_parts();
    let (identity_ed25519_public_key, identity_ml_dsa_65_public_key) =
        material.account_identity_public();
    let identity = BackupAccountIdentityKeysV2 {
        ed25519_private_key: &parts.account_identity_ed25519_secret_key[..],
        ml_dsa65_private_key: &parts.account_identity_ml_dsa_65_seed[..],
        ed25519_public_key: &identity_ed25519_public_key,
        ml_dsa65_public_key: &identity_ml_dsa_65_public_key,
    };

    let seal = BackupSealParamsV2::backup_defaults(request.salt, request.nonce);
    let params = FscpV2EpochBootstrapV2 {
        owner_user_uuid: &owner,
        user_uuid,
        account_state: request.account_state,
        new_key_epoch_id: request.new_key_epoch_id,
        idempotency_key: request.idempotency_key,
        ux_confirmation_id: request.ux_confirmation_id,
        account_recovery_session_id: request.account_recovery_session_id,
        step_up_token: request.step_up_token.as_deref(),
        identity,
        root_key: &root_key,
        device: &device,
        signer: material.as_ref(),
        passphrase: &request.passphrase,
        seal: &seal,
        backup_key_id: request.backup_key_id,
        created_at: &request.created_at,
        updated_at: &request.updated_at,
    };

    let mut vault: &WebFscpV2Store = store;
    let outcome = bootstrap_epoch_v2(api, &mut vault, &params)
        .await
        .map_err(WebFscpV2FacadeError::Bootstrap)?;
    persist_if_durable(store).await?;
    outcome_from_kernel(outcome)
}

/// Drop the persisted bootstrap without touching the local history.
///
/// The host calls this when the retryable cause cannot be resolved with the same body — in
/// practice when the recovery session or step-up proof must be renewed. The clear is
/// unconditional and idempotent; a durable store is persisted afterwards.
///
/// # Errors
///
/// [`WebFscpV2FacadeError::Bootstrap`] when the kernel rejects the owner or the vault fails, and
/// [`WebFscpV2FacadeError::Store`] when the durable write fails.
pub async fn discard_pending_bootstrap(store: &WebFscpV2Store) -> Result<(), WebFscpV2FacadeError> {
    let owner = store.owner_norm().to_owned();
    let mut vault: &WebFscpV2Store = store;
    discard_pending_epoch_bootstrap_v2(&mut vault, &owner)
        .await
        .map_err(WebFscpV2FacadeError::Bootstrap)?;
    persist_if_durable(store).await
}

/// Write the durable revision after a state-changing step, when there is one.
async fn persist_if_durable(store: &WebFscpV2Store) -> Result<(), WebFscpV2FacadeError> {
    if store.is_durable() {
        store.persist().await?;
    }
    Ok(())
}

/// Map the kernel outcome; a future kernel verdict is refused instead of being reported as success.
fn outcome_from_kernel(
    outcome: FscpV2EpochBootstrapOutcomeV2,
) -> Result<WebV2BootstrapOutcomeV2, WebFscpV2FacadeError> {
    match outcome {
        FscpV2EpochBootstrapOutcomeV2::Bootstrapped { new_key_epoch_id } => {
            Ok(WebV2BootstrapOutcomeV2::Bootstrapped { new_key_epoch_id })
        }
        FscpV2EpochBootstrapOutcomeV2::Rejected(reject) => {
            Ok(WebV2BootstrapOutcomeV2::Rejected(reject))
        }
        _ => Err(WebFscpV2FacadeError::Malformed("outcome")),
    }
}

// ---------------------------------------------------------------------------
// JSON helpers
// ---------------------------------------------------------------------------

fn as_object<'a>(
    value: &'a Value,
    field: &'static str,
) -> Result<&'a Map<String, Value>, WebFscpV2FacadeError> {
    value
        .as_object()
        .ok_or(WebFscpV2FacadeError::Malformed(field))
}

fn required_string(
    object: &Map<String, Value>,
    key: &'static str,
) -> Result<String, WebFscpV2FacadeError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or(WebFscpV2FacadeError::Malformed(key))
}

fn optional_string(
    object: &Map<String, Value>,
    key: &'static str,
) -> Result<Option<String>, WebFscpV2FacadeError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(WebFscpV2FacadeError::Malformed(key)),
    }
}

fn required_uuid(
    object: &Map<String, Value>,
    key: &'static str,
) -> Result<Uuid, WebFscpV2FacadeError> {
    let raw = required_string(object, key)?;
    Uuid::parse_str(&raw).map_err(|_| WebFscpV2FacadeError::Malformed(key))
}

fn optional_uuid(
    object: &Map<String, Value>,
    key: &'static str,
) -> Result<Option<Uuid>, WebFscpV2FacadeError> {
    match optional_string(object, key)? {
        None => Ok(None),
        Some(raw) => Uuid::parse_str(&raw)
            .map(Some)
            .map_err(|_| WebFscpV2FacadeError::Malformed(key)),
    }
}

fn account_state(
    object: &Map<String, Value>,
) -> Result<FscpV2BootstrapAccountStateV2, WebFscpV2FacadeError> {
    match object.get("accountState").and_then(Value::as_str) {
        Some("notInitialized") => Ok(FscpV2BootstrapAccountStateV2::NotInitialized),
        Some("locked") => Ok(FscpV2BootstrapAccountStateV2::Locked),
        Some("activeNewEpoch") => Ok(FscpV2BootstrapAccountStateV2::ActiveNewEpoch),
        Some("active") => Ok(FscpV2BootstrapAccountStateV2::Active),
        _ => Err(WebFscpV2FacadeError::Malformed("accountState")),
    }
}

fn one_time_pre_key_ids(object: &Map<String, Value>) -> Result<Vec<Uuid>, WebFscpV2FacadeError> {
    let entries = object
        .get("oneTimePreKeyIds")
        .and_then(Value::as_array)
        .ok_or(WebFscpV2FacadeError::Malformed("oneTimePreKeyIds"))?;
    if entries.len() > FSCP_V2_MAX_ONE_TIME_PREKEYS {
        return Err(WebFscpV2FacadeError::Malformed("oneTimePreKeyIds"));
    }
    let mut ids = Vec::with_capacity(entries.len());
    let mut seen = BTreeSet::new();
    for entry in entries {
        let raw = entry
            .as_str()
            .ok_or(WebFscpV2FacadeError::Malformed("oneTimePreKeyIds"))?;
        let id = Uuid::parse_str(raw)
            .map_err(|_| WebFscpV2FacadeError::Malformed("oneTimePreKeyIds"))?;
        if !seen.insert(id) {
            return Err(WebFscpV2FacadeError::Malformed("oneTimePreKeyIds"));
        }
        ids.push(id);
    }
    Ok(ids)
}

fn fixed_base64<const N: usize>(
    object: &Map<String, Value>,
    key: &'static str,
) -> Result<[u8; N], WebFscpV2FacadeError> {
    let raw = required_string(object, key)?;
    let bytes =
        decode_base64url_strict_v2(&raw).map_err(|_| WebFscpV2FacadeError::Malformed(key))?;
    bytes
        .try_into()
        .map_err(|_| WebFscpV2FacadeError::Malformed(key))
}

#[cfg(test)]
mod tests {
    use flora_client_fscp::v2::encode_base64url_v2;
    use serde_json::{Value, json};

    use super::{
        MAX_PASSPHRASE_BYTES, MAX_STEP_UP_TOKEN_BYTES, MAX_TIMESTAMP_BYTES, WebFscpV2FacadeError,
        WebV2BootstrapRequestV2,
    };

    fn bootstrap_request() -> Value {
        json!({
            "accountState": "notInitialized",
            "newKeyEpochId": "00000000-0000-4000-8000-000000000001",
            "idempotencyKey": "00000000-0000-4000-8000-000000000002",
            "uxConfirmationId": "00000000-0000-4000-8000-000000000003",
            "deviceUuid": "00000000-0000-4000-8000-000000000004",
            "signedPreKeyId": "00000000-0000-4000-8000-000000000005",
            "oneTimePreKeyIds": ["00000000-0000-4000-8000-000000000006"],
            "passphrase": "bootstrap passphrase",
            "saltBase64Url": encode_base64url_v2(&[0x22_u8; 16]),
            "nonceBase64Url": encode_base64url_v2(&[0x23_u8; 24]),
            "backupKeyId": "00000000-0000-4000-8000-000000000007",
            "createdAt": "2026-01-01T00:00:00Z",
            "updatedAt": "2026-01-01T00:00:00Z",
        })
    }

    #[test]
    fn wiping_a_bootstrap_request_clears_the_passphrase_and_step_up_token() {
        let mut request_json = bootstrap_request();
        request_json["stepUpToken"] = json!("step-up-token");
        let mut parsed = WebV2BootstrapRequestV2::from_json(&request_json).expect("request");
        assert_eq!(parsed.passphrase, "bootstrap passphrase");
        assert_eq!(parsed.step_up_token.as_deref(), Some("step-up-token"));

        parsed.wipe_secrets();
        assert!(parsed.passphrase.is_empty());
        assert!(parsed.step_up_token.as_deref().is_none_or(str::is_empty));
    }

    #[test]
    fn bootstrap_request_fields_are_bounded_at_the_boundary() {
        let at_cap_passphrase = "p".repeat(MAX_PASSPHRASE_BYTES);
        let over_cap_passphrase = "p".repeat(MAX_PASSPHRASE_BYTES + 1);
        let at_cap_token = "t".repeat(MAX_STEP_UP_TOKEN_BYTES);
        let over_cap_token = "t".repeat(MAX_STEP_UP_TOKEN_BYTES + 1);
        let at_cap_timestamp = "2".repeat(MAX_TIMESTAMP_BYTES);
        let over_cap_timestamp = "2".repeat(MAX_TIMESTAMP_BYTES + 1);

        let mut at_cap = bootstrap_request();
        at_cap["passphrase"] = json!(at_cap_passphrase.as_str());
        at_cap["stepUpToken"] = json!(at_cap_token.as_str());
        at_cap["createdAt"] = json!(at_cap_timestamp.as_str());
        at_cap["updatedAt"] = json!(at_cap_timestamp.as_str());
        let parsed = WebV2BootstrapRequestV2::from_json(&at_cap).expect("fields at the cap");
        assert_eq!(parsed.passphrase, at_cap_passphrase);
        assert_eq!(parsed.step_up_token.as_deref(), Some(at_cap_token.as_str()));
        assert_eq!(parsed.created_at, at_cap_timestamp);
        assert_eq!(parsed.updated_at, at_cap_timestamp);

        let mut over_passphrase = bootstrap_request();
        over_passphrase["passphrase"] = json!(over_cap_passphrase.as_str());
        assert!(matches!(
            WebV2BootstrapRequestV2::from_json(&over_passphrase),
            Err(WebFscpV2FacadeError::Malformed("passphrase"))
        ));

        let mut over_token = bootstrap_request();
        over_token["stepUpToken"] = json!(over_cap_token.as_str());
        assert!(matches!(
            WebV2BootstrapRequestV2::from_json(&over_token),
            Err(WebFscpV2FacadeError::Malformed("stepUpToken"))
        ));

        for field in ["createdAt", "updatedAt"] {
            let mut over_timestamp = bootstrap_request();
            over_timestamp[field] = json!(over_cap_timestamp.as_str());
            assert!(
                matches!(
                    WebV2BootstrapRequestV2::from_json(&over_timestamp),
                    Err(WebFscpV2FacadeError::Malformed("timestamp"))
                ),
                "{field}"
            );
        }
    }
}
