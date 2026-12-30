#![forbid(unsafe_code)]
//! FSCP E2E transport for the `chat` route group (`P6-2g`).
//!
//! The messaging origin has no cookie and no cookie-bound CSRF token; every E2E
//! call goes through the shell bridge proxy with the short-lived bridge token.
//! [`BridgeE2eApi`] implements the I/O-free `flora_client_fscp::E2eApi` port over
//! the [`JsonHttp`] seam, so the request shape, the status mapping and the
//! fail-closed rules are host-testable while [`crate::web_chat`] supplies the
//! DOM `fetch`.
//!
//! # Wire rules
//!
//! - The two legacy auth-prefixed public key routes are the only `/api/auth/*`
//!   paths inside the bridge scope; the shell proxy matches them by exact shape
//!   (`bridge_token.rs`).
//! - `404` stays `TransportError::status(404)` so the kernel classifies it as
//!   `not_found` (a restore scenario, not a retry); only the peer-key read turns
//!   `404` into `Ok(None)`, exactly like the TypeScript helper.
//! - Payloads stay `serde_json::Value`: the messaging routes have no generated
//!   client DTO, and the kernel's own codecs parse them (`key_backup.rs`).
//! - The bridge token is never part of a URL; the [`JsonHttp`] implementation
//!   owns the `Authorization` header and is constructed with one live token.

use std::future::Future;

use flora_client_web::fscp_profile::{E2eApi, FscpDeviceApi, FscpRecoveryApi, TransportError};
use serde_json::Value;

use crate::bridge;
use crate::chat;

/// `GET /api/messaging/e2e/state`.
pub const E2E_STATE_PATH: &str = "/api/messaging/e2e/state";
/// `GET|PUT /api/messaging/e2e/key-backup`.
pub const KEY_BACKUP_PATH: &str = "/api/messaging/e2e/key-backup";
/// `POST /api/fscp/epoch-check` (shell route; the browser never reaches the
/// internal upstream route).
pub const EPOCH_CHECK_PATH: &str = "/api/fscp/epoch-check";
/// `POST /api/fscp/account-password` (shell handoff of the sign-in password).
pub const ACCOUNT_PASSWORD_PATH: &str = "/api/fscp/account-password";
/// `PUT /api/auth/me/e2e-public-key` (messaging-owned legacy route).
pub const MY_PUBLIC_KEY_PATH: &str = "/api/auth/me/e2e-public-key";
/// `POST /api/messaging/e2e/unlock-complete/challenge`.
pub const UNLOCK_CHALLENGE_PATH: &str = "/api/messaging/e2e/unlock-complete/challenge";
/// `POST /api/messaging/e2e/unlock-complete`.
pub const UNLOCK_COMPLETE_PATH: &str = "/api/messaging/e2e/unlock-complete";

/// The bridge-authorized JSON transport seam. One request, status and text
/// body; `Err` is a transport failure (network/CORS/abort), never an HTTP
/// failure.
pub trait JsonHttp {
    /// Sends one request with the bridge token bound by the adapter.
    fn send<'a>(
        &'a self,
        method: &'a str,
        url: &'a str,
        body: Option<&'a str>,
    ) -> impl Future<Output = Result<(u16, String), ()>> + 'a;
}

/// Why a URL could not be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ChatApiError {
    /// The shell origin rendered into the page is malformed.
    #[error("chat shell origin is invalid")]
    InvalidOrigin,
    /// A path segment is not a UUID.
    #[error("chat user id is not a uuid")]
    InvalidUser,
    /// A key epoch id is not a UUID.
    #[error("chat key epoch id is not a uuid")]
    InvalidEpoch,
    /// A device id is not a UUID.
    #[error("chat device id is not a uuid")]
    InvalidDevice,
}

/// Shell proxy path of the E2E state.
///
/// # Errors
///
/// [`ChatApiError::InvalidOrigin`] for a malformed shell origin.
pub fn state_url(shell_origin: &str) -> Result<String, ChatApiError> {
    Ok(format!("{}{E2E_STATE_PATH}", base(shell_origin)?))
}

/// Shell proxy path of the key backup.
///
/// # Errors
///
/// [`ChatApiError::InvalidOrigin`] for a malformed shell origin.
pub fn key_backup_url(shell_origin: &str) -> Result<String, ChatApiError> {
    Ok(format!("{}{KEY_BACKUP_PATH}", base(shell_origin)?))
}

/// Shell proxy path of the own E2E public key.
///
/// # Errors
///
/// [`ChatApiError::InvalidOrigin`] for a malformed shell origin.
pub fn my_public_key_url(shell_origin: &str) -> Result<String, ChatApiError> {
    Ok(format!("{}{MY_PUBLIC_KEY_PATH}", base(shell_origin)?))
}

/// Shell proxy path of a peer E2E public key.
///
/// # Errors
///
/// [`ChatApiError::InvalidOrigin`] for a malformed shell origin and
/// [`ChatApiError::InvalidUser`] for a non-UUID user id.
pub fn user_public_key_url(shell_origin: &str, user_uuid: &str) -> Result<String, ChatApiError> {
    if !chat::is_uuid(user_uuid) {
        return Err(ChatApiError::InvalidUser);
    }
    Ok(format!(
        "{}/api/auth/users/{user_uuid}/e2e-public-key",
        base(shell_origin)?
    ))
}

/// Shell route of the FSCP epoch check.
///
/// # Errors
///
/// [`ChatApiError::InvalidOrigin`] for a malformed shell origin.
pub fn epoch_check_url(shell_origin: &str) -> Result<String, ChatApiError> {
    Ok(format!("{}{EPOCH_CHECK_PATH}", base(shell_origin)?))
}

/// Shell route that hands the sign-in password to the bridge once.
///
/// # Errors
///
/// [`ChatApiError::InvalidOrigin`] for a malformed shell origin.
pub fn account_password_url(shell_origin: &str) -> Result<String, ChatApiError> {
    Ok(format!("{}{ACCOUNT_PASSWORD_PATH}", base(shell_origin)?))
}

/// `E2eApi` over the shell bridge: one bridge token, one origin, no cookies.
pub struct BridgeE2eApi<'a, H> {
    http: &'a H,
    shell_origin: &'a str,
}

impl<'a, H> BridgeE2eApi<'a, H> {
    /// Binds the port to one bridge-authorized transport.
    #[must_use]
    pub fn new(http: &'a H, shell_origin: &'a str) -> Self {
        Self { http, shell_origin }
    }

    fn origin(&self) -> Result<String, TransportError> {
        bridge::origin_only(self.shell_origin).ok_or(TransportError::Protocol)
    }

    async fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, TransportError>
    where
        H: JsonHttp,
    {
        let origin = self.origin()?;
        let url = format!("{origin}{path}");
        let encoded = match body {
            Some(value) => {
                Some(serde_json::to_string(value).map_err(|_| TransportError::Protocol)?)
            }
            None => None,
        };
        let (status, body) = self
            .http
            .send(method, &url, encoded.as_deref())
            .await
            .map_err(|()| TransportError::Network)?;
        parse_json(status, &body)
    }

    /// Peer-key read: `404` is "this user publishes no key", not a failure.
    async fn get_peer_key(&self, owner_norm: &str) -> Result<Option<Value>, TransportError>
    where
        H: JsonHttp,
    {
        let origin = self.origin()?;
        let url = user_public_key_url(&origin, owner_norm).map_err(|_| TransportError::Protocol)?;
        let (status, body) = self
            .http
            .send("GET", &url, None)
            .await
            .map_err(|()| TransportError::Network)?;
        if status == 404 {
            return Ok(None);
        }
        parse_json(status, &body).map(Some)
    }
}

fn parse_json(status: u16, body: &str) -> Result<Value, TransportError> {
    if !(200..300).contains(&status) {
        return Err(TransportError::status(status));
    }
    if body.trim().is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(body).map_err(|_| TransportError::Protocol)
}

impl<H: JsonHttp> E2eApi for BridgeE2eApi<'_, H> {
    async fn get_e2e_state(&self) -> Result<Value, TransportError> {
        self.send("GET", E2E_STATE_PATH, None).await
    }

    async fn get_key_backup(&self) -> Result<Value, TransportError> {
        self.send("GET", KEY_BACKUP_PATH, None).await
    }

    async fn put_my_e2e_public_key(&self, payload: &Value) -> Result<Value, TransportError> {
        self.send("PUT", MY_PUBLIC_KEY_PATH, Some(payload)).await
    }

    async fn put_key_backup(&self, payload: &Value) -> Result<Value, TransportError> {
        self.send("PUT", KEY_BACKUP_PATH, Some(payload)).await
    }

    async fn try_get_user_e2e_public_key(
        &self,
        owner_norm: &str,
    ) -> Result<Option<Value>, TransportError> {
        let owner = owner_norm.trim().to_lowercase();
        self.get_peer_key(&owner).await
    }

    async fn check_fscp_epoch(&self, payload: &Value) -> Result<Value, TransportError> {
        self.send("POST", EPOCH_CHECK_PATH, Some(payload)).await
    }
}

impl<H: JsonHttp> FscpDeviceApi for BridgeE2eApi<'_, H> {
    async fn migrate_legacy_device(
        &self,
        key_epoch_id: &str,
        payload: &Value,
    ) -> Result<Value, TransportError> {
        let devices = devices_path(key_epoch_id).map_err(|_| TransportError::Protocol)?;
        self.send("POST", &format!("{devices}/migrate-legacy"), Some(payload))
            .await
    }

    async fn add_pending_device(
        &self,
        key_epoch_id: &str,
        payload: &Value,
    ) -> Result<Value, TransportError> {
        let devices = devices_path(key_epoch_id).map_err(|_| TransportError::Protocol)?;
        self.send("POST", &format!("{devices}/pending"), Some(payload))
            .await
    }

    async fn list_devices(&self, key_epoch_id: &str) -> Result<Value, TransportError> {
        let devices = devices_path(key_epoch_id).map_err(|_| TransportError::Protocol)?;
        self.send("GET", &devices, None).await
    }

    async fn approve_device(
        &self,
        key_epoch_id: &str,
        device_uuid: &str,
        payload: &Value,
    ) -> Result<Value, TransportError> {
        let devices = devices_path(key_epoch_id).map_err(|_| TransportError::Protocol)?;
        let device = device_uuid.trim();
        if !chat::is_uuid(device) {
            return Err(TransportError::Protocol);
        }
        self.send(
            "POST",
            &format!("{devices}/{device}/approve"),
            Some(payload),
        )
        .await
    }
}

impl<H: JsonHttp> FscpRecoveryApi for BridgeE2eApi<'_, H> {
    async fn get_recovery_envelope(
        &self,
        key_epoch_id: &str,
        device_uuid: &str,
    ) -> Result<Value, TransportError> {
        let path = recovery_key_path(key_epoch_id, device_uuid)?;
        self.send("GET", &path, None).await
    }

    async fn post_recovery_envelope(
        &self,
        key_epoch_id: &str,
        device_uuid: &str,
        payload: &Value,
    ) -> Result<Value, TransportError> {
        let path = recovery_key_path(key_epoch_id, device_uuid)?;
        self.send("POST", &path, Some(payload)).await
    }

    async fn request_unlock_challenge(&self) -> Result<Value, TransportError> {
        self.send("POST", UNLOCK_CHALLENGE_PATH, None).await
    }

    async fn unlock_complete(&self, payload: &Value) -> Result<Value, TransportError> {
        self.send("POST", UNLOCK_COMPLETE_PATH, Some(payload)).await
    }
}

/// `.../epochs/{keyEpochId}/devices` path, validated as a UUID.
fn devices_path(key_epoch_id: &str) -> Result<String, ChatApiError> {
    let epoch = key_epoch_id.trim();
    if !chat::is_uuid(epoch) {
        return Err(ChatApiError::InvalidEpoch);
    }
    Ok(format!("/api/messaging/e2e/epochs/{epoch}/devices"))
}

/// `.../epochs/{keyEpochId}/devices/{deviceUuid}/recover-key`, both ids validated.
fn recovery_key_path(key_epoch_id: &str, device_uuid: &str) -> Result<String, TransportError> {
    let devices = devices_path(key_epoch_id).map_err(|_| TransportError::Protocol)?;
    let device = device_uuid.trim();
    if !chat::is_uuid(device) {
        return Err(TransportError::Protocol);
    }
    Ok(format!("{devices}/{device}/recover-key"))
}

fn base(shell_origin: &str) -> Result<String, ChatApiError> {
    bridge::origin_only(shell_origin).ok_or(ChatApiError::InvalidOrigin)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    const SHELL: &str = "https://social.flora-s.net";
    const PEER: &str = "22222222-2222-4222-8222-222222222222";

    #[derive(Default)]
    struct FakeHttp {
        calls: RefCell<Vec<(String, String, Option<String>)>>,
        responses: RefCell<Vec<Result<(u16, String), ()>>>,
    }

    impl FakeHttp {
        fn with(responses: Vec<Result<(u16, String), ()>>) -> Self {
            Self {
                calls: RefCell::new(Vec::new()),
                responses: RefCell::new(responses),
            }
        }
    }

    impl JsonHttp for FakeHttp {
        async fn send<'a>(
            &'a self,
            method: &'a str,
            url: &'a str,
            body: Option<&'a str>,
        ) -> Result<(u16, String), ()> {
            self.calls.borrow_mut().push((
                method.to_string(),
                url.to_string(),
                body.map(str::to_string),
            ));
            self.responses.borrow_mut().remove(0)
        }
    }

    #[test]
    fn urls_are_shell_relative_and_reject_non_uuid_users() {
        assert_eq!(
            state_url(SHELL).expect("state"),
            "https://social.flora-s.net/api/messaging/e2e/state"
        );
        assert_eq!(
            key_backup_url(SHELL).expect("backup"),
            "https://social.flora-s.net/api/messaging/e2e/key-backup"
        );
        assert_eq!(
            my_public_key_url(SHELL).expect("own key"),
            "https://social.flora-s.net/api/auth/me/e2e-public-key"
        );
        assert_eq!(
            user_public_key_url(SHELL, PEER).expect("peer key"),
            format!("https://social.flora-s.net/api/auth/users/{PEER}/e2e-public-key")
        );
        assert_eq!(
            epoch_check_url(SHELL).expect("epoch"),
            "https://social.flora-s.net/api/fscp/epoch-check"
        );
        assert_eq!(
            user_public_key_url(SHELL, "../../me"),
            Err(ChatApiError::InvalidUser)
        );
        assert_eq!(
            state_url("social.flora-s.net"),
            Err(ChatApiError::InvalidOrigin)
        );
    }

    #[test]
    fn port_reads_and_maps_statuses() {
        let http = FakeHttp::with(vec![
            Ok((200, r#"{"state":"active","freeze":false}"#.to_string())),
            Ok((404, r#"{"error":"missing"}"#.to_string())),
            Ok((200, r#"{"publicKeyBase64":"abc"}"#.to_string())),
            Ok((204, String::new())),
            Err(()),
        ]);
        let api = BridgeE2eApi::new(&http, SHELL);
        let state = block_on(api.get_e2e_state()).expect("state");
        assert_eq!(state["state"], "active");

        let missing = block_on(api.get_key_backup()).expect_err("404");
        assert_eq!(missing, TransportError::status(404));

        let peer = block_on(api.try_get_user_e2e_public_key(PEER)).expect("peer");
        assert_eq!(peer.expect("some")["publicKeyBase64"], "abc");

        let uploaded = block_on(api.put_key_backup(&serde_json::json!({}))).expect("204");
        assert_eq!(uploaded, serde_json::Value::Null);

        let network = block_on(api.get_e2e_state()).expect_err("network");
        assert_eq!(network, TransportError::Network);

        let calls = http.calls.borrow();
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "https://social.flora-s.net/api/messaging/e2e/state"
        );
        assert_eq!(
            calls[2].1,
            format!("https://social.flora-s.net/api/auth/users/{PEER}/e2e-public-key")
        );
        assert_eq!(calls[3].0, "PUT");
        assert_eq!(calls[3].2.as_deref(), Some("{}"));
    }

    #[test]
    fn peer_404_is_not_a_failure() {
        let http = FakeHttp::with(vec![Ok((404, String::new()))]);
        let api = BridgeE2eApi::new(&http, SHELL);
        let peer = block_on(api.try_get_user_e2e_public_key(PEER)).expect("peer");
        assert!(peer.is_none());
    }

    #[test]
    fn non_uuid_peer_is_a_protocol_error() {
        let http = FakeHttp::with(vec![]);
        let api = BridgeE2eApi::new(&http, SHELL);
        let error = block_on(api.try_get_user_e2e_public_key("../../me")).expect_err("protocol");
        assert_eq!(error, TransportError::Protocol);
        assert!(http.calls.borrow().is_empty());
    }

    const EPOCH: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
    const DEVICE: &str = "cccccccc-cccc-4ccc-8ccc-cccccccccccc";

    #[test]
    fn device_enrollment_calls_are_epoch_scoped() {
        let http = FakeHttp::with(vec![
            Ok((
                200,
                r#"{"deviceUuid":"cccccccc-cccc-4ccc-8ccc-cccccccccccc"}"#.to_string(),
            )),
            Ok((
                200,
                r#"{"deviceUuid":"cccccccc-cccc-4ccc-8ccc-cccccccccccc"}"#.to_string(),
            )),
            Ok((200, "[]".to_string())),
            Ok((
                200,
                r#"{"deviceUuid":"cccccccc-cccc-4ccc-8ccc-cccccccccccc"}"#.to_string(),
            )),
        ]);
        let api = BridgeE2eApi::new(&http, SHELL);
        let migrated = block_on(
            api.migrate_legacy_device(EPOCH, &serde_json::json!({ "displayName": "Shell" })),
        )
        .expect("migrate");
        assert_eq!(migrated["deviceUuid"], DEVICE);
        let pending =
            block_on(api.add_pending_device(EPOCH, &serde_json::json!({ "displayName": "Shell" })))
                .expect("pending");
        assert_eq!(pending["deviceUuid"], DEVICE);
        let devices = block_on(api.list_devices(EPOCH)).expect("list");
        assert!(devices.as_array().expect("array").is_empty());
        let approved =
            block_on(api.approve_device(EPOCH, DEVICE, &serde_json::json!({}))).expect("approve");
        assert_eq!(approved["deviceUuid"], DEVICE);

        let calls = http.calls.borrow();
        assert_eq!(
            calls[0].1,
            format!("{SHELL}/api/messaging/e2e/epochs/{EPOCH}/devices/migrate-legacy")
        );
        assert_eq!(
            calls[1].1,
            format!("{SHELL}/api/messaging/e2e/epochs/{EPOCH}/devices/pending")
        );
        assert_eq!(calls[2].0, "GET");
        assert_eq!(
            calls[2].1,
            format!("{SHELL}/api/messaging/e2e/epochs/{EPOCH}/devices")
        );
        assert_eq!(
            calls[3].1,
            format!("{SHELL}/api/messaging/e2e/epochs/{EPOCH}/devices/{DEVICE}/approve")
        );
    }

    #[test]
    fn non_uuid_epochs_and_devices_never_reach_the_network() {
        let http = FakeHttp::with(vec![]);
        let api = BridgeE2eApi::new(&http, SHELL);
        assert_eq!(
            block_on(api.list_devices("../../epochs")).unwrap_err(),
            TransportError::Protocol
        );
        assert_eq!(
            block_on(api.migrate_legacy_device("../../epochs", &serde_json::json!({})))
                .unwrap_err(),
            TransportError::Protocol
        );
        assert_eq!(
            block_on(api.approve_device(EPOCH, "../../device", &serde_json::json!({})))
                .unwrap_err(),
            TransportError::Protocol
        );
        assert!(http.calls.borrow().is_empty());
    }

    #[test]
    fn recovery_calls_are_epoch_and_device_scoped() {
        let http = FakeHttp::with(vec![
            Ok((200, r#"{"envelope":{}}"#.to_string())),
            Ok((200, r#"{"recoveryRequestId":"r"}"#.to_string())),
            Ok((
                200,
                r#"{"challengeId":"c","resetRequestId":"r"}"#.to_string(),
            )),
            Ok((204, String::new())),
        ]);
        let api = BridgeE2eApi::new(&http, SHELL);
        let envelope = block_on(api.get_recovery_envelope(EPOCH, DEVICE)).expect("get");
        assert_eq!(envelope["envelope"], serde_json::json!({}));
        let posted = block_on(api.post_recovery_envelope(
            EPOCH,
            DEVICE,
            &serde_json::json!({ "envelope": {} }),
        ))
        .expect("post");
        assert_eq!(posted["recoveryRequestId"], "r");
        let challenge = block_on(api.request_unlock_challenge()).expect("challenge");
        assert_eq!(challenge["challengeId"], "c");
        block_on(api.unlock_complete(&serde_json::json!({}))).expect("complete");

        let calls = http.calls.borrow();
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            format!("{SHELL}/api/messaging/e2e/epochs/{EPOCH}/devices/{DEVICE}/recover-key")
        );
        assert_eq!(calls[1].0, "POST");
        assert_eq!(calls[1].1, calls[0].1);
        assert_eq!(
            calls[2].1,
            format!("{SHELL}/api/messaging/e2e/unlock-complete/challenge")
        );
        assert_eq!(
            calls[3].1,
            format!("{SHELL}/api/messaging/e2e/unlock-complete")
        );
        assert_eq!(calls[3].2.as_deref(), Some("{}"));
    }

    #[test]
    fn recovery_ids_are_validated_before_the_network() {
        let http = FakeHttp::with(vec![]);
        let api = BridgeE2eApi::new(&http, SHELL);
        assert_eq!(
            block_on(api.get_recovery_envelope("../../epochs", DEVICE)).unwrap_err(),
            TransportError::Protocol
        );
        assert_eq!(
            block_on(api.get_recovery_envelope(EPOCH, "../../device")).unwrap_err(),
            TransportError::Protocol
        );
        assert_eq!(
            block_on(api.post_recovery_envelope(EPOCH, "", &serde_json::json!({}))).unwrap_err(),
            TransportError::Protocol
        );
        assert!(http.calls.borrow().is_empty());
    }

    /// Host-side executor for the test futures (no runtime, no threads).
    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::pin::pin;
        use std::task::{Context, Poll, Waker};

        let mut future = pin!(future);
        let waker = Waker::noop();
        let mut context = Context::from_waker(waker);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(output) => return output,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }
}
