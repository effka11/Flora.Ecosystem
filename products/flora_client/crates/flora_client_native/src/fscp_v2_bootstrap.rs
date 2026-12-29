//! Native FCS-2 first-epoch bootstrap (`FCS2-5b`): the mobile-first creator of the first v2
//! primary epoch.
//!
//! Owner: `Flora.Client`. The kernel (`flora-client-fscp::v2_bootstrap`) owns every byte and
//! state decision: the exact `POST .../epochs` body, the pending-first resume, the FSM proof
//! rules and the apply-before-clear order. This module supplies the native side effects:
//!
//! - [`HostTransport`] is the host's transport port (the `transport.request` /
//!   `transport.response` seam of `flora-client-ffi`); [`NativeV2EpochApi`] turns its answer into
//!   the kernel's [`FscpV2EpochApi`] outcome: `200`/`201`/`204` is accepted, a `4xx` JSON `code`
//!   is classified by the kernel vocabulary, and anything else is a transport/protocol failure so
//!   the pending body stays retryable.
//! - [`bootstrap_epoch_v2_native`] drives the `not_initialized` account state through the kernel:
//!   a persisted pending bootstrap is resumed first, stale device material is dropped, the
//!   genesis device material is generated from the fail-closed [`NativeCryptoRng`], and the
//!   first-epoch root key, salt, nonce and passphrase are drawn from the same source.
//!
//! # Secrets
//!
//! The backup passphrase is generated inside this module (32 random bytes, unpadded base64url)
//! and lives in a [`Zeroizing`] buffer only for the kernel's seal call: it never leaves the
//! process, never appears in the outcome, and no `Debug` implementation prints it. The device
//! private halves stay in the store's material; only public halves are borrowed to build the
//! genesis bundle.

use std::mem::size_of;

use flora_client::{Rng, TransportError};
use flora_client_fscp::v2::{SecureRandom, encode_base64url_v2};
use flora_client_fscp::v2_bootstrap::{
    AEAD_NONCE_BYTES, BackupAccountIdentityKeysV2, BackupSealParamsV2, CryptoError,
    FscpV2BootstrapError, FscpV2BootstrapVault, FscpV2EpochBootstrapOutcomeV2,
    FscpV2EpochBootstrapV2, RootKey, RotationDevicePublicKeysV2, RotationOneTimePreKeyV2,
    bootstrap_epoch_v2, classify_epoch_rotation_code_v2, retry_pending_epoch_bootstrap_v2,
};
// Re-exported so the FFI layer maps the refusal vocabulary through this crate without a direct
// `flora-client-fscp` edge.
pub use flora_client_fscp::v2_bootstrap::{EpochRotationRejectV2, FscpV2BootstrapAccountStateV2};
use flora_client_fscp::v2_material::{FscpV2DeviceMaterialSpecV2, FscpV2DeviceMaterialV2};
use flora_client_fscp::v2_rotation::{FscpV2EpochApi, FscpV2EpochPostOutcomeV2};
use serde_json::Value;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::fscp_v2::{NativeV2StoreError, NativeV2Stores};
use crate::rng::NativeCryptoRng;
use crate::transport::{
    FscpTransportFailure, FscpTransportOperation, FscpTransportResponse, HostTransport,
    device_request_proof_for_operation,
};

/// Argon2id salt length of the first-epoch backup (`fscp_v2.md` §10.1).
const BACKUP_SALT_BYTES: usize = 16;
/// Root key length of one epoch (`fscp_v2.md` §10.1).
const ROOT_KEY_BYTES: usize = 32;
/// Passphrase seed length: 32 random bytes encode to 43 unpadded base64url characters.
const PASSPHRASE_SEED_BYTES: usize = 32;

/// Closed input of [`bootstrap_epoch_v2_native`]: the public genesis ids, the account FSM
/// state and timestamps, plus the optional user-supplied backup password.
///
/// The owner comes from the bound store. `account_password` is user input only: it is wiped
/// on drop and [`Debug`] never prints it.
#[derive(Clone, PartialEq, Eq)]
pub struct NativeV2BootstrapRequest {
    /// Genesis device of the new epoch.
    pub device_uuid: Uuid,
    /// New primary epoch to create.
    pub new_key_epoch_id: Uuid,
    /// Caller-generated idempotency key; retries reuse it.
    pub idempotency_key: Uuid,
    /// Explicit UI confirmation id of the data-loss message.
    pub ux_confirmation_id: Uuid,
    /// Signed pre-key id of the genesis device.
    pub signed_pre_key_id: Uuid,
    /// One-time pre-key ids of the genesis device (0..=48, unique).
    pub one_time_pre_key_ids: Vec<Uuid>,
    /// `backupKeyId` of the first-epoch backup record.
    pub backup_key_id: Uuid,
    /// `createdAt` of the backup record (ISO-8601 UTC).
    pub created_at: String,
    /// `updatedAt` of this write (ISO-8601 UTC).
    pub updated_at: String,
    /// Account FSM state the bootstrap drives.
    pub account_state: FscpV2BootstrapAccountStateV2,
    /// Fresh account-recovery session for `locked`/`activeNewEpoch`; null for `notInitialized`.
    pub account_recovery_session_id: Option<Uuid>,
    /// User's own account password to seal the first backup; `None` draws a random passphrase.
    account_password: Option<Zeroizing<String>>,
}

impl NativeV2BootstrapRequest {
    /// Build the public genesis request fields of a `notInitialized` bootstrap.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn new(
        device_uuid: Uuid,
        new_key_epoch_id: Uuid,
        idempotency_key: Uuid,
        ux_confirmation_id: Uuid,
        signed_pre_key_id: Uuid,
        one_time_pre_key_ids: Vec<Uuid>,
        backup_key_id: Uuid,
        created_at: String,
        updated_at: String,
    ) -> Self {
        Self {
            device_uuid,
            new_key_epoch_id,
            idempotency_key,
            ux_confirmation_id,
            signed_pre_key_id,
            one_time_pre_key_ids,
            backup_key_id,
            created_at,
            updated_at,
            account_state: FscpV2BootstrapAccountStateV2::NotInitialized,
            account_recovery_session_id: None,
            account_password: None,
        }
    }

    /// Set the account FSM state and the fresh recovery session for `locked`/`activeNewEpoch`.
    #[must_use]
    pub fn with_account_state(
        mut self,
        account_state: FscpV2BootstrapAccountStateV2,
        account_recovery_session_id: Option<Uuid>,
    ) -> Self {
        self.account_state = account_state;
        self.account_recovery_session_id = account_recovery_session_id;
        self
    }

    /// Seal the first backup under the user's account password; the buffer is wiped on drop.
    #[must_use]
    pub fn with_account_password(mut self, password: Option<String>) -> Self {
        self.account_password = password.map(Zeroizing::new);
        self
    }
}

impl core::fmt::Debug for NativeV2BootstrapRequest {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("NativeV2BootstrapRequest")
            .field("device_uuid", &self.device_uuid)
            .field("new_key_epoch_id", &self.new_key_epoch_id)
            .field("idempotency_key", &self.idempotency_key)
            .field("ux_confirmation_id", &self.ux_confirmation_id)
            .field("signed_pre_key_id", &self.signed_pre_key_id)
            .field("one_time_pre_key_ids", &self.one_time_pre_key_ids)
            .field("backup_key_id", &self.backup_key_id)
            .field("created_at", &self.created_at)
            .field("updated_at", &self.updated_at)
            .field("account_state", &self.account_state)
            .field(
                "account_recovery_session_id",
                &self.account_recovery_session_id,
            )
            .field(
                "account_password",
                &self.account_password.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

/// Outcome of one native bootstrap call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NativeV2BootstrapOutcome {
    /// The server created the first v2 primary epoch; the store now holds the fresh history.
    Bootstrapped {
        /// New primary epoch.
        new_key_epoch_id: Uuid,
    },
    /// The server refused the bootstrap; a terminal refusal drops the pending record.
    Rejected(EpochRotationRejectV2),
}

/// Failure of one native bootstrap call.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum NativeV2BootstrapError {
    /// The bound store refused the operation or rejected the material spec.
    #[error(transparent)]
    Store(#[from] NativeV2StoreError),
    /// The kernel bootstrap orchestration failed (including transport failures).
    #[error(transparent)]
    Bootstrap(#[from] FscpV2BootstrapError<NativeV2StoreError>),
    /// The store's owner is not a UUID or the entropy draw failed.
    #[error("native FCS-2 bootstrap: {0}")]
    Malformed(&'static str),
}

/// The kernel's [`FscpV2EpochApi`] over one [`HostTransport`].
struct NativeV2EpochApi<'a, T: HostTransport + ?Sized> {
    transport: &'a T,
    /// Stored device material that signs the per-request proof, when the device is known.
    material: Option<&'a FscpV2DeviceMaterialV2>,
}

impl<'a, T: HostTransport + ?Sized> NativeV2EpochApi<'a, T> {
    fn new(transport: &'a T, material: Option<&'a FscpV2DeviceMaterialV2>) -> Self {
        Self {
            transport,
            material,
        }
    }
}

impl<T: HostTransport + ?Sized> FscpV2EpochApi for NativeV2EpochApi<'_, T> {
    async fn post_epochs(&self, body: &Value) -> Result<FscpV2EpochPostOutcomeV2, TransportError> {
        let proof = self.material.and_then(|material| {
            device_request_proof_for_operation(material, FscpTransportOperation::EpochsPost)
        });
        let response = self
            .transport
            .request_with_proof(
                FscpTransportOperation::EpochsPost,
                None,
                Some(body),
                proof.as_ref(),
            )
            .await
            .map_err(|failure| match failure {
                FscpTransportFailure::Network => TransportError::Network,
                FscpTransportFailure::Timeout => TransportError::Deadline,
                FscpTransportFailure::Protocol => TransportError::Protocol,
            })?;
        classify_post_epochs(response)
    }
}

/// Map a `POST /api/messaging/e2e/epochs` answer onto the kernel outcome (`fscp_v2.md` §3.5/§3.7,
/// §16).
///
/// `200`/`201`/`204` is accepted; a `4xx` carrying `{"code": "..."}` is a refusal classified by
/// the kernel vocabulary (an unknown code is [`EpochRotationRejectV2::Unknown`]); any other
/// status or body is a protocol failure, so the pending body stays retryable.
fn classify_post_epochs(
    response: FscpTransportResponse,
) -> Result<FscpV2EpochPostOutcomeV2, TransportError> {
    match response.status {
        200 | 201 | 204 => Ok(FscpV2EpochPostOutcomeV2::Accepted),
        400..=499 => {
            let body = response.body.ok_or(TransportError::Protocol)?;
            let value: Value = serde_json::from_str(&body).map_err(|_| TransportError::Protocol)?;
            let code = value
                .get("code")
                .and_then(Value::as_str)
                .filter(|code| !code.is_empty())
                .ok_or(TransportError::Protocol)?;
            Ok(FscpV2EpochPostOutcomeV2::Rejected(
                classify_epoch_rotation_code_v2(code).unwrap_or(EpochRotationRejectV2::Unknown),
            ))
        }
        _ => Err(TransportError::Protocol),
    }
}

/// [`SecureRandom`] over the fail-closed OS source used for device material and D2D seals.
pub(crate) struct NativeV2SecureRandom(pub(crate) NativeCryptoRng);

impl SecureRandom for NativeV2SecureRandom {
    fn fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), CryptoError> {
        for chunk in dst.chunks_mut(size_of::<u64>()) {
            let word = self.0.next_u64().to_le_bytes();
            chunk.copy_from_slice(&word[..chunk.len()]);
        }
        Ok(())
    }
}

/// Create the first v2 primary epoch for the store's owner.
///
/// Order of operations (`fscp_v2.md` §3.5/§3.6, D18/D29/D32):
///
/// 1. a persisted pending bootstrap wins: it is re-sent byte-for-byte, without regenerating
///    material and without re-running the FSM presence checks;
/// 2. otherwise the `not_initialized` FSM proof presence is checked;
/// 3. stale device material is dropped and the genesis device material of the new epoch is
///    generated from the fail-closed OS source;
/// 4. the first-epoch root key, salt, nonce and passphrase are drawn from the same source and
///    the kernel builds, seals, persists, posts and applies the bootstrap;
/// 5. a `Bootstrapped` outcome leaves the store holding the applied epoch/device record and the
///    genesis device material; a `Rejected` outcome leaves the local history unchanged (a
///    terminal refusal drops the pending record, a retryable one keeps it for the next call).
///
/// # Errors
///
/// [`NativeV2BootstrapError::Store`] for a store failure or a refused material spec,
/// [`NativeV2BootstrapError::Bootstrap`] for the kernel validation/transport/vault failure (a
/// transport failure keeps the pending body for a retry), and
/// [`NativeV2BootstrapError::Malformed`] for a non-UUID owner or a failed entropy draw.
pub async fn bootstrap_epoch_v2_native<T>(
    store: &mut NativeV2Stores,
    transport: &T,
    request: &NativeV2BootstrapRequest,
) -> Result<NativeV2BootstrapOutcome, NativeV2BootstrapError>
where
    T: HostTransport + ?Sized,
{
    let owner = store.owner_norm().to_owned();
    let user_uuid =
        Uuid::parse_str(&owner).map_err(|_| NativeV2BootstrapError::Malformed("owner"))?;

    if let Some(pending) = store.get_pending_bootstrap(&owner).await? {
        let pending_epoch = pending.new_key_epoch_id;
        let material = store.device_material()?;
        let api = NativeV2EpochApi::new(transport, material.as_deref());
        let outcome = retry_pending_epoch_bootstrap_v2(&api, store, &owner)
            .await
            .map_err(NativeV2BootstrapError::Bootstrap)?;
        drop_unaccepted_genesis_material(store, &outcome, pending_epoch)?;
        return Ok(outcome_from_kernel(outcome));
    }

    if let Some(reject) = request
        .account_state
        .check_proof_presence(request.account_recovery_session_id, None)
        .map_err(|error| {
            NativeV2BootstrapError::Bootstrap(FscpV2BootstrapError::Bootstrap(error))
        })?
    {
        return Ok(NativeV2BootstrapOutcome::Rejected(reject));
    }
    if let Some(password) = &request.account_password
        && password.trim().is_empty()
    {
        return Err(NativeV2BootstrapError::Malformed("accountPassword"));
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
    let material = store.ensure_device_material(&spec)?;
    let api = NativeV2EpochApi::new(transport, Some(material.as_ref()));

    let mut rng = NativeV2SecureRandom(NativeCryptoRng);
    let mut root = [0_u8; ROOT_KEY_BYTES];
    rng.fill_bytes(&mut root)
        .map_err(|_| NativeV2BootstrapError::Malformed("random"))?;
    let root_key = RootKey::from_bytes(root);

    // Backup passphrase (D40/D72): the account password when supplied, otherwise a random
    // client-only passphrase; never returned and wiped on drop.
    let generated_passphrase;
    let passphrase: &str = match &request.account_password {
        Some(password) => password.as_str(),
        None => {
            let mut passphrase_seed = Zeroizing::new([0_u8; PASSPHRASE_SEED_BYTES]);
            rng.fill_bytes(&mut passphrase_seed[..])
                .map_err(|_| NativeV2BootstrapError::Malformed("random"))?;
            generated_passphrase = Zeroizing::new(encode_base64url_v2(&passphrase_seed[..]));
            generated_passphrase.as_str()
        }
    };

    let mut salt = [0_u8; BACKUP_SALT_BYTES];
    rng.fill_bytes(&mut salt)
        .map_err(|_| NativeV2BootstrapError::Malformed("random"))?;
    let mut nonce = [0_u8; AEAD_NONCE_BYTES];
    rng.fill_bytes(&mut nonce)
        .map_err(|_| NativeV2BootstrapError::Malformed("random"))?;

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
        // The native host publishes no preview key (§3.3, D28/D39).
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

    let seal = BackupSealParamsV2::backup_defaults(salt, nonce);
    let params = FscpV2EpochBootstrapV2 {
        owner_user_uuid: &owner,
        user_uuid,
        account_state: request.account_state,
        new_key_epoch_id: request.new_key_epoch_id,
        idempotency_key: request.idempotency_key,
        ux_confirmation_id: request.ux_confirmation_id,
        account_recovery_session_id: request.account_recovery_session_id,
        step_up_token: None,
        identity,
        root_key: &root_key,
        device: &device,
        signer: material.as_ref(),
        passphrase,
        seal: &seal,
        backup_key_id: request.backup_key_id,
        created_at: &request.created_at,
        updated_at: &request.updated_at,
    };

    let outcome = bootstrap_epoch_v2(&api, store, &params)
        .await
        .map_err(NativeV2BootstrapError::Bootstrap)?;
    drop_unaccepted_genesis_material(store, &outcome, request.new_key_epoch_id)?;
    Ok(outcome_from_kernel(outcome))
}

/// Drop the genesis device material of a bootstrap the server terminally refused.
///
/// A terminal refusal (`not_allowed`) means this exact body can never be accepted; the kernel
/// already dropped its pending record, and the genesis material of that rejected epoch must not
/// survive as an orphan that would block later enrollment. When the server accepted the
/// bootstrap (or refused it retryably) the material stays for the replay.
fn drop_unaccepted_genesis_material(
    store: &mut NativeV2Stores,
    outcome: &FscpV2EpochBootstrapOutcomeV2,
    bootstrap_epoch: Uuid,
) -> Result<(), NativeV2BootstrapError> {
    let terminal = matches!(
        outcome,
        FscpV2EpochBootstrapOutcomeV2::Rejected(reject) if reject.is_terminal()
    );
    if !terminal {
        return Ok(());
    }
    if store
        .device_material()?
        .as_ref()
        .is_some_and(|material| material.key_epoch_id() == bootstrap_epoch)
    {
        store.clear_device_material()?;
    }
    Ok(())
}

fn outcome_from_kernel(outcome: FscpV2EpochBootstrapOutcomeV2) -> NativeV2BootstrapOutcome {
    match outcome {
        FscpV2EpochBootstrapOutcomeV2::Bootstrapped { new_key_epoch_id } => {
            NativeV2BootstrapOutcome::Bootstrapped { new_key_epoch_id }
        }
        FscpV2EpochBootstrapOutcomeV2::Rejected(reject) => {
            NativeV2BootstrapOutcome::Rejected(reject)
        }
        // `FscpV2EpochBootstrapOutcomeV2` is non-exhaustive: a future outcome is a refusal this
        // build cannot classify, reported through the closed `unknown` code.
        _ => NativeV2BootstrapOutcome::Rejected(EpochRotationRejectV2::Unknown),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeSet;
    use std::future::Future;

    use fscp_crypto::v2::SecureRandom;
    use serde_json::{Value, json};

    use super::*;
    use crate::fscp_v2_backup::{
        NativeV2BackupRefusal, NativeV2BackupRestoreOutcome, restore_key_backup_v2_native,
    };

    const OWNER: &str = "abababab-abab-4bab-8bab-abababababab";
    const DEVICE: &str = "abababab-abab-4bab-8bab-abababababac";
    const EPOCH: &str = "abababab-abab-4bab-8bab-abababababad";
    const IDEMPOTENCY: &str = "abababab-abab-4bab-8bab-abababababae";
    const UX_CONFIRMATION: &str = "abababab-abab-4bab-8bab-abababababaf";
    const SIGNED_PRE_KEY: &str = "abababab-abab-4bab-8bab-abababababb0";
    const ONE_TIME_PRE_KEY_1: &str = "abababab-abab-4bab-8bab-abababababb1";
    const ONE_TIME_PRE_KEY_2: &str = "abababab-abab-4bab-8bab-abababababb2";
    const BACKUP_KEY: &str = "abababab-abab-4bab-8bab-abababababb3";
    const SECOND_DEVICE: &str = "abababab-abab-4bab-8bab-abababababb4";
    const SECOND_SIGNED_PRE_KEY: &str = "abababab-abab-4bab-8bab-abababababb5";
    const SECOND_ONE_TIME_PRE_KEY: &str = "abababab-abab-4bab-8bab-abababababb6";
    const OTHER_EPOCH: &str = "abababab-abab-4bab-8bab-abababababb7";

    type Call = (FscpTransportOperation, Option<String>, Option<Value>);

    struct ScriptedTransport {
        responses: RefCell<Vec<Result<FscpTransportResponse, FscpTransportFailure>>>,
        calls: RefCell<Vec<Call>>,
    }

    impl ScriptedTransport {
        fn new(responses: Vec<Result<FscpTransportResponse, FscpTransportFailure>>) -> Self {
            Self {
                responses: RefCell::new(responses),
                calls: RefCell::new(Vec::new()),
            }
        }
    }

    impl HostTransport for ScriptedTransport {
        async fn request(
            &self,
            operation: FscpTransportOperation,
            subject: Option<&str>,
            body: Option<&Value>,
        ) -> Result<FscpTransportResponse, FscpTransportFailure> {
            self.calls
                .borrow_mut()
                .push((operation, subject.map(str::to_owned), body.cloned()));
            self.responses.borrow_mut().remove(0)
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut cx) {
                return output;
            }
        }
    }

    fn uuid(value: &str) -> Uuid {
        Uuid::parse_str(value).expect("valid UUID")
    }

    fn bootstrap_request() -> NativeV2BootstrapRequest {
        NativeV2BootstrapRequest {
            device_uuid: uuid(DEVICE),
            new_key_epoch_id: uuid(EPOCH),
            idempotency_key: uuid(IDEMPOTENCY),
            ux_confirmation_id: uuid(UX_CONFIRMATION),
            signed_pre_key_id: uuid(SIGNED_PRE_KEY),
            one_time_pre_key_ids: vec![uuid(ONE_TIME_PRE_KEY_1), uuid(ONE_TIME_PRE_KEY_2)],
            backup_key_id: uuid(BACKUP_KEY),
            created_at: "2026-12-17T10:11:12.123Z".to_owned(),
            updated_at: "2026-12-17T10:11:12.125Z".to_owned(),
            account_state: FscpV2BootstrapAccountStateV2::NotInitialized,
            account_recovery_session_id: None,
            account_password: None,
        }
    }

    fn accepted(status: u16) -> Result<FscpTransportResponse, FscpTransportFailure> {
        Ok(FscpTransportResponse { status, body: None })
    }

    /// The sealed first-epoch record the real bootstrap posted, plus its own `backupRevision`.
    fn captured_key_backup(transport: &ScriptedTransport) -> (Value, u64) {
        let calls = transport.calls.borrow();
        let body = calls
            .first()
            .and_then(|call| call.2.clone())
            .expect("the bootstrap posted its body");
        let record = body["keyBackup"].clone();
        let revision = record["backupRevision"]
            .as_u64()
            .expect("the sealed record carries backupRevision");
        (record, revision)
    }

    /// The `GET .../key-backup` answer a server returns right after that write: the stored
    /// record unchanged, next to the watermark naming the same epoch and revision.
    fn stored_backup_snapshot(record: &Value, revision: u64) -> ScriptedTransport {
        let primary_key_epoch_id = record["primaryKeyEpochId"]
            .as_str()
            .expect("the sealed record names its primary epoch");
        ScriptedTransport::new(vec![Ok(FscpTransportResponse {
            status: 200,
            body: Some(
                json!({
                    "keyBackup": record,
                    "watermark": {
                        "primaryKeyEpochId": primary_key_epoch_id,
                        "lastBackupRevision": revision,
                        "lastRecoveryRevision": 0,
                    },
                })
                .to_string(),
            ),
        })])
    }

    /// Give a fresh store of the same owner its own device material in the bootstrap epoch and
    /// return the account identity it started with (public halves only).
    fn ensure_second_device(store: &NativeV2Stores) -> ([u8; 32], Vec<u8>) {
        store
            .ensure_device_material(&FscpV2DeviceMaterialSpecV2 {
                user_uuid: uuid(OWNER),
                device_uuid: uuid(SECOND_DEVICE),
                key_epoch_id: uuid(EPOCH),
                signed_pre_key_id: uuid(SECOND_SIGNED_PRE_KEY),
                one_time_pre_key_ids: vec![uuid(SECOND_ONE_TIME_PRE_KEY)],
            })
            .expect("a fresh device generates its material")
            .account_identity_public()
    }

    #[test]
    fn the_first_epoch_bootstrap_posts_the_exact_body_and_applies_the_genesis_device() {
        let mut store = NativeV2Stores::new(OWNER).expect("store");
        let transport = ScriptedTransport::new(vec![accepted(204)]);
        let request = bootstrap_request();

        let outcome = block_on(bootstrap_epoch_v2_native(&mut store, &transport, &request))
            .expect("the first bootstrap succeeds");
        assert_eq!(
            outcome,
            NativeV2BootstrapOutcome::Bootstrapped {
                new_key_epoch_id: request.new_key_epoch_id,
            }
        );

        let calls = transport.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, FscpTransportOperation::EpochsPost);
        assert_eq!(calls[0].1, None);
        let body = calls[0].2.as_ref().expect("the exact body is posted");
        let keys: BTreeSet<&str> = body
            .as_object()
            .expect("the body is an object")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            BTreeSet::from([
                "idempotencyKey",
                "keyBackup",
                "newDeviceKeyBundle",
                "newDeviceKeyId",
                "newEpochAccountIdentityMlDsa65PublicKeyBase64Url",
                "newEpochAccountIdentityPublicKeyBase64Url",
                "newKeyEpochId",
                "uxConfirmationId",
            ])
        );
        assert_eq!(body["newKeyEpochId"], EPOCH);
        assert_eq!(body["idempotencyKey"], IDEMPOTENCY);
        assert_eq!(body["uxConfirmationId"], UX_CONFIRMATION);
        assert_eq!(body["keyBackup"]["primaryKeyEpochId"], EPOCH);
        assert_eq!(body["keyBackup"]["backupKeyId"], BACKUP_KEY);
        let rendered = body.to_string();
        assert!(!rendered.contains("passphrase"), "{rendered}");
        assert!(!rendered.contains("rootKeyBase64Url"), "{rendered}");
        assert!(!rendered.contains("PrivateKey"), "{rendered}");
        assert!(!rendered.contains("stepUpToken"), "{rendered}");

        let material = store
            .device_material()
            .expect("the store is readable")
            .expect("the bootstrap stored genesis material");
        assert_eq!(material.device_uuid(), request.device_uuid);
        assert_eq!(material.key_epoch_id(), request.new_key_epoch_id);
        assert_eq!(material.signed_pre_key_id(), request.signed_pre_key_id);
        assert_eq!(material.one_time_pre_key_count(), 2);
        assert!(!material.has_preview_key());
        let bundles = store.device_bundles().expect("both bundles verify");
        assert_eq!(bundles.active["deviceUuid"], DEVICE);
        assert_eq!(bundles.active["keyEpochId"], EPOCH);
        assert_eq!(bundles.active["userUuid"], OWNER);
        assert_eq!(
            bundles.active["oneTimePreKeys"].as_array().map(Vec::len),
            Some(2)
        );
        assert!(bundles.active["previewKey"].is_null());
        let pending = block_on(store.get_pending_bootstrap(store.owner_norm()))
            .expect("the store is readable");
        assert!(
            pending.is_none(),
            "the applied bootstrap drops its pending record"
        );
        let (applied_epochs, devices) = store
            .stored_bootstrap_state_for_test()
            .expect("the store is readable");
        assert_eq!(applied_epochs, vec![request.new_key_epoch_id]);
        assert_eq!(devices, vec![request.device_uuid]);
    }

    #[test]
    fn a_transport_failure_keeps_the_pending_body_and_the_next_call_replays_it_byte_for_byte() {
        let mut store = NativeV2Stores::new(OWNER).expect("store");
        let request = bootstrap_request();
        let failing = ScriptedTransport::new(vec![Err(FscpTransportFailure::Timeout)]);
        let error = block_on(bootstrap_epoch_v2_native(&mut store, &failing, &request))
            .expect_err("a timeout is a transport failure");
        assert!(
            matches!(
                error,
                NativeV2BootstrapError::Bootstrap(FscpV2BootstrapError::Transport(
                    TransportError::Deadline
                ))
            ),
            "{error:?}"
        );
        let first_body = failing.calls.borrow()[0]
            .2
            .clone()
            .expect("the failed attempt posted the body");
        assert!(
            block_on(store.get_pending_bootstrap(store.owner_norm()))
                .expect("the store is readable")
                .is_some(),
            "a transport failure keeps the pending body for the retry"
        );

        let retrying = ScriptedTransport::new(vec![accepted(200)]);
        let outcome = block_on(bootstrap_epoch_v2_native(&mut store, &retrying, &request))
            .expect("the retry applies the persisted bootstrap");
        assert_eq!(
            outcome,
            NativeV2BootstrapOutcome::Bootstrapped {
                new_key_epoch_id: request.new_key_epoch_id,
            }
        );
        let calls = retrying.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].2,
            Some(first_body),
            "the retry re-sends the exact persisted body"
        );
        assert!(
            block_on(store.get_pending_bootstrap(store.owner_norm()))
                .expect("the store is readable")
                .is_none(),
            "the applied replay drops the pending record"
        );
    }

    #[test]
    fn a_refusal_maps_to_the_closed_code_and_only_terminal_refusals_drop_the_pending_record() {
        let request = bootstrap_request();
        for (status, body, expected, terminal) in [
            (
                409_u16,
                r#"{"code":"messaging.e2e.epochs.not_allowed_in_current_account_state"}"#,
                EpochRotationRejectV2::NotAllowed,
                true,
            ),
            (
                403,
                r#"{"code":"messaging.e2e.epochs.step_up_required"}"#,
                EpochRotationRejectV2::StepUpRequired,
                false,
            ),
            (
                409,
                r#"{"code":"messaging.e2e.keys.rebound"}"#,
                EpochRotationRejectV2::Unknown,
                false,
            ),
        ] {
            let mut store = NativeV2Stores::new(OWNER).expect("store");
            let transport = ScriptedTransport::new(vec![Ok(FscpTransportResponse {
                status,
                body: Some(body.to_owned()),
            })]);
            let outcome = block_on(bootstrap_epoch_v2_native(&mut store, &transport, &request))
                .expect("a refusal is an outcome, not an error");
            assert_eq!(
                outcome,
                NativeV2BootstrapOutcome::Rejected(expected),
                "status {status}"
            );
            let pending = block_on(store.get_pending_bootstrap(store.owner_norm()))
                .expect("the store is readable");
            assert_eq!(
                pending.is_none(),
                terminal,
                "status {status}: terminal={terminal}"
            );
            assert_eq!(
                store.has_device_material().expect("the store is readable"),
                !terminal,
                "status {status}: a terminal refusal drops the genesis material"
            );
            assert_eq!(
                store
                    .has_unaccepted_bootstrap_material()
                    .expect("the store is readable"),
                !terminal,
                "status {status}: only a retryable refusal keeps the pending pair"
            );
        }
    }

    #[test]
    fn a_terminal_refusal_of_a_retried_bootstrap_drops_the_pending_body_and_its_material() {
        let mut store = NativeV2Stores::new(OWNER).expect("store");
        let request = bootstrap_request();
        let failing = ScriptedTransport::new(vec![Err(FscpTransportFailure::Timeout)]);
        block_on(bootstrap_epoch_v2_native(&mut store, &failing, &request))
            .expect_err("a timeout keeps the pending bootstrap");
        assert!(
            store
                .has_unaccepted_bootstrap_material()
                .expect("the store is readable")
        );

        let refusing = ScriptedTransport::new(vec![Ok(FscpTransportResponse {
            status: 409,
            body: Some(
                r#"{"code":"messaging.e2e.epochs.not_allowed_in_current_account_state"}"#
                    .to_owned(),
            ),
        })]);
        let outcome = block_on(bootstrap_epoch_v2_native(&mut store, &refusing, &request))
            .expect("a terminal refusal is an outcome");
        assert_eq!(
            outcome,
            NativeV2BootstrapOutcome::Rejected(EpochRotationRejectV2::NotAllowed)
        );
        assert!(
            block_on(store.get_pending_bootstrap(store.owner_norm()))
                .expect("the store is readable")
                .is_none()
        );
        assert!(
            !store.has_device_material().expect("the store is readable"),
            "the genesis material of a refused bootstrap must not stay behind"
        );
        assert!(
            !store
                .has_unaccepted_bootstrap_material()
                .expect("the store is readable")
        );
    }

    #[test]
    fn an_unaccepted_bootstrap_material_is_replaced_only_for_another_epoch() {
        let mut store = NativeV2Stores::new(OWNER).expect("store");
        let request = bootstrap_request();
        let failing = ScriptedTransport::new(vec![Err(FscpTransportFailure::Timeout)]);
        block_on(bootstrap_epoch_v2_native(&mut store, &failing, &request))
            .expect_err("a timeout keeps the pending bootstrap");

        assert!(
            !store
                .discard_unaccepted_bootstrap_material_for_epoch(uuid(EPOCH))
                .expect("the store is readable"),
            "material of the pending epoch itself stays for the replay"
        );
        assert!(
            store
                .has_unaccepted_bootstrap_material()
                .expect("the store is readable")
        );

        assert!(
            store
                .discard_unaccepted_bootstrap_material_for_epoch(uuid(OTHER_EPOCH))
                .expect("the store is readable"),
            "enrollment for the server epoch drops the orphaned bootstrap material"
        );
        assert!(!store.has_device_material().expect("the store is readable"));
        assert!(
            block_on(store.get_pending_bootstrap(store.owner_norm()))
                .expect("the store is readable")
                .is_none()
        );

        let material = store
            .ensure_device_material(&FscpV2DeviceMaterialSpecV2 {
                user_uuid: uuid(OWNER),
                device_uuid: uuid(DEVICE),
                key_epoch_id: uuid(OTHER_EPOCH),
                signed_pre_key_id: uuid(SIGNED_PRE_KEY),
                one_time_pre_key_ids: vec![uuid(ONE_TIME_PRE_KEY_1)],
            })
            .expect("fresh material for the server epoch");
        assert_eq!(material.key_epoch_id(), uuid(OTHER_EPOCH));
        assert!(
            !store
                .has_unaccepted_bootstrap_material()
                .expect("the store is readable")
        );
    }

    #[test]
    fn an_unexpected_status_or_body_is_a_transport_protocol_failure() {
        for (status, body) in [
            (500_u16, Some("{}".to_owned())),
            (409, Some("not json".to_owned())),
            (409, Some(r#"{"error":"no code"}"#.to_owned())),
            (409, Some(r#"{"code":""}"#.to_owned())),
            (409, None),
        ] {
            let mut store = NativeV2Stores::new(OWNER).expect("store");
            let transport = ScriptedTransport::new(vec![Ok(FscpTransportResponse {
                status,
                body: body.clone(),
            })]);
            let error = block_on(bootstrap_epoch_v2_native(
                &mut store,
                &transport,
                &bootstrap_request(),
            ))
            .expect_err("an unexpected answer is a protocol failure");
            assert!(
                matches!(
                    error,
                    NativeV2BootstrapError::Bootstrap(FscpV2BootstrapError::Transport(
                        TransportError::Protocol
                    ))
                ),
                "status {status} body {body:?}: {error:?}"
            );
        }
    }

    #[test]
    fn a_malformed_material_spec_is_refused_before_any_request_is_sent() {
        for one_time_pre_key_ids in [
            (0..49_u128).map(Uuid::from_u128).collect::<Vec<_>>(),
            vec![uuid(ONE_TIME_PRE_KEY_1), uuid(ONE_TIME_PRE_KEY_1)],
            vec![uuid(SIGNED_PRE_KEY)],
        ] {
            let mut store = NativeV2Stores::new(OWNER).expect("store");
            let transport = ScriptedTransport::new(Vec::new());
            let mut request = bootstrap_request();
            request.one_time_pre_key_ids = one_time_pre_key_ids;
            let error = block_on(bootstrap_epoch_v2_native(&mut store, &transport, &request))
                .expect_err("a malformed pool is refused");
            assert!(
                matches!(
                    error,
                    NativeV2BootstrapError::Store(NativeV2StoreError::DeviceMaterial(_))
                ),
                "{error:?}"
            );
            assert!(transport.calls.borrow().is_empty());
            assert!(
                store
                    .device_material()
                    .expect("the store is readable")
                    .is_none(),
                "nothing is stored when the spec is refused"
            );
        }
    }

    #[test]
    fn a_non_uuid_owner_is_malformed_and_never_posts() {
        let mut store =
            NativeV2Stores::new("not-a-uuid").expect("any non-empty owner binds a store");
        let transport = ScriptedTransport::new(Vec::new());
        let error = block_on(bootstrap_epoch_v2_native(
            &mut store,
            &transport,
            &bootstrap_request(),
        ))
        .expect_err("the owner must be a UUID to encode the backup");
        assert!(
            matches!(error, NativeV2BootstrapError::Malformed("owner")),
            "{error:?}"
        );
        assert!(transport.calls.borrow().is_empty());
    }

    #[test]
    fn a_password_backed_first_backup_restores_onto_a_fresh_device_of_the_same_epoch() {
        // D72: the account password is the backup passphrase, used as exact UTF-8. The edges
        // and inner runs of spaces plus non-ASCII bytes are part of it, and a trim changes it.
        const ACCOUNT_PASSWORD: &str = "  Пароль аккаунта 密码 с пробелами  ";

        let mut origin = NativeV2Stores::new(OWNER).expect("store");
        let bootstrap = ScriptedTransport::new(vec![accepted(204)]);
        let request = bootstrap_request().with_account_password(Some(ACCOUNT_PASSWORD.to_owned()));
        let outcome = block_on(bootstrap_epoch_v2_native(&mut origin, &bootstrap, &request))
            .expect("the password-backed first bootstrap succeeds");
        assert_eq!(
            outcome,
            NativeV2BootstrapOutcome::Bootstrapped {
                new_key_epoch_id: request.new_key_epoch_id,
            }
        );
        let (record, revision) = captured_key_backup(&bootstrap);
        let origin_identity = origin
            .device_material()
            .expect("the store is readable")
            .expect("the genesis device material is stored")
            .account_identity_public();

        let mut device = NativeV2Stores::new(OWNER).expect("store");
        let own_identity = ensure_second_device(&device);
        assert_ne!(
            own_identity, origin_identity,
            "a fresh device starts with its own account identity"
        );

        let restore = stored_backup_snapshot(&record, revision);
        let outcome = block_on(restore_key_backup_v2_native(
            &mut device,
            &restore,
            ACCOUNT_PASSWORD,
            uuid(EPOCH),
        ))
        .expect("the restore reports an outcome");
        assert_eq!(
            outcome,
            NativeV2BackupRestoreOutcome::Restored { epochs_applied: 1 }
        );
        let calls = restore.calls.borrow();
        assert_eq!(calls.len(), 1, "the restore only reads the stored record");
        assert_eq!(calls[0].0, FscpTransportOperation::KeyBackupGet);
        assert_eq!(calls[0].1, None);
        assert_eq!(calls[0].2, None);
        drop(calls);

        let restored = device
            .device_material()
            .expect("the store is readable")
            .expect("the device keeps its own material");
        assert_eq!(restored.device_uuid(), uuid(SECOND_DEVICE));
        assert_eq!(restored.key_epoch_id(), uuid(EPOCH));
        assert_eq!(
            restored.account_identity_public(),
            origin_identity,
            "the recovered account identity is now the active one"
        );
        let (applied_epochs, devices) = device
            .stored_bootstrap_state_for_test()
            .expect("the store is readable");
        assert_eq!(applied_epochs, vec![uuid(EPOCH)]);
        assert!(
            devices.is_empty(),
            "a restore applies epochs, not another device record"
        );
        let bundles = device.device_bundles().expect("the device still signs");
        assert_eq!(bundles.active["userUuid"], OWNER);
        assert_eq!(bundles.active["keyEpochId"], EPOCH);
        assert_eq!(bundles.active["deviceUuid"], SECOND_DEVICE);

        let trimmed = stored_backup_snapshot(&record, revision);
        let outcome = block_on(restore_key_backup_v2_native(
            &mut device,
            &trimmed,
            ACCOUNT_PASSWORD.trim(),
            uuid(EPOCH),
        ))
        .expect("the restore reports an outcome");
        assert_eq!(
            outcome,
            NativeV2BackupRestoreOutcome::Rejected(NativeV2BackupRefusal::Unreadable),
            "the passphrase is the exact password bytes, not its trimmed form"
        );
        let (applied_epochs, _) = device
            .stored_bootstrap_state_for_test()
            .expect("the store is readable");
        assert_eq!(
            applied_epochs,
            vec![uuid(EPOCH)],
            "an unreadable record changes no applied epoch"
        );
        assert_eq!(
            device
                .device_material()
                .expect("the store is readable")
                .expect("material is retained")
                .account_identity_public(),
            origin_identity,
            "an unreadable record leaves the active identity untouched"
        );
    }

    #[test]
    fn a_random_passphrase_first_backup_is_unreadable_with_the_account_password() {
        const ACCOUNT_PASSWORD: &str = "Пароль аккаунта 密码";

        // D40 legacy record: no account password was supplied, so the bootstrap sealed a
        // client-only random passphrase that the account password cannot reproduce.
        let mut origin = NativeV2Stores::new(OWNER).expect("store");
        let bootstrap = ScriptedTransport::new(vec![accepted(204)]);
        let request = bootstrap_request();
        let outcome = block_on(bootstrap_epoch_v2_native(&mut origin, &bootstrap, &request))
            .expect("the passphrase-backed first bootstrap succeeds");
        assert_eq!(
            outcome,
            NativeV2BootstrapOutcome::Bootstrapped {
                new_key_epoch_id: request.new_key_epoch_id,
            }
        );
        let (record, revision) = captured_key_backup(&bootstrap);

        let mut device = NativeV2Stores::new(OWNER).expect("store");
        let own_identity = ensure_second_device(&device);
        let restore = stored_backup_snapshot(&record, revision);
        let outcome = block_on(restore_key_backup_v2_native(
            &mut device,
            &restore,
            ACCOUNT_PASSWORD,
            uuid(EPOCH),
        ))
        .expect("the restore reports an outcome");
        assert_eq!(
            outcome,
            NativeV2BackupRestoreOutcome::Rejected(NativeV2BackupRefusal::Unreadable)
        );
        let (applied_epochs, _) = device
            .stored_bootstrap_state_for_test()
            .expect("the store is readable");
        assert!(
            applied_epochs.is_empty(),
            "an unreadable record applies no epoch"
        );
        assert_eq!(
            device
                .device_material()
                .expect("the store is readable")
                .expect("material is retained")
                .account_identity_public(),
            own_identity,
            "an unreadable record leaves the fresh identity untouched"
        );
    }

    #[test]
    fn the_secure_random_adapter_fills_every_byte() {
        let mut rng = NativeV2SecureRandom(NativeCryptoRng);
        let mut first = [0_u8; 37];
        rng.fill_bytes(&mut first).expect("the OS source fills");
        let mut second = [0_u8; 37];
        rng.fill_bytes(&mut second).expect("the OS source fills");
        assert_ne!(first, [0_u8; 37]);
        assert_ne!(first, second);
    }
}
