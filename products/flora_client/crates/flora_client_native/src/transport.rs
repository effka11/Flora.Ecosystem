//! Host transport seam of the native FSCP facade.
//!
//! The FSCP orchestration (`flora-client-fscp`) is I/O-free and names its server calls through
//! the [`E2eApi`] port; this module turns that port into a transport seam the *host* implements:
//! the core names an operation from a closed table, the host glue maps it to a URL, attaches the
//! access token and performs the HTTP call. Tokens, origins and cookies never enter the core
//! (`ffi_abi.md` §2.1/§6).
//!
//! [`NativeE2eApi`] is the adapter between the two: each [`E2eApi`] method becomes one
//! [`HostTransport::request`] and the host's status/body answer is mapped back to the transport
//! taxonomy ([`TransportError`]) the orchestration already classifies. This keeps the native host
//! glue free of FSCP semantics and the orchestration free of HTTP.

use std::future::Future;
#[cfg(feature = "fcs2")]
use std::time::{SystemTime, UNIX_EPOCH};

use flora_client::TransportError;
use flora_client_fscp::E2eApi;
#[cfg(feature = "fcs2")]
use flora_client_fscp::v2::{
    DEVICE_REQUEST_PROOF_NONCE_BYTES_V2, DeviceRequestProofHeaderV2, encode_base64url_v2,
};
#[cfg(feature = "fcs2")]
use flora_client_fscp::v2_material::FscpV2DeviceMaterialV2;
use serde_json::Value;

/// One server call of the FSCP e2e surface, as the host glue sees it.
///
/// The vocabulary is closed on purpose: the core names what it needs, the host owns where it
/// lives and how it is authorized. [`Self::as_str`] is the value of the bridge
/// `BridgeTransportOperation` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FscpTransportOperation {
    /// `GET` own messaging e2e state (`/api/messaging/e2e/state`).
    E2eState,
    /// `GET` own key backup (`/api/messaging/e2e/key-backup`); `404` is a restore scenario.
    KeyBackupGet,
    /// `PUT` own key backup.
    KeyBackupPut,
    /// `PUT` own agreement public key (`/api/auth/me/e2e-public-key`).
    AgreementKeyPut,
    /// `GET` another user's agreement public key (`/api/auth/users/{uuid}/e2e-public-key`).
    UserAgreementKey,
    /// `POST` the FSCP epoch check (`/api/fscp/epoch-check`).
    EpochCheck,
    /// `POST` the FCS-2 epoch bootstrap/rotation (`/api/messaging/e2e/epochs`).
    EpochsPost,
}

impl FscpTransportOperation {
    /// The bridge wire name of this operation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::E2eState => "e2eState",
            Self::KeyBackupGet => "keyBackup.get",
            Self::KeyBackupPut => "keyBackup.put",
            Self::AgreementKeyPut => "agreementKey.put",
            Self::UserAgreementKey => "userAgreementKey",
            Self::EpochCheck => "epochCheck",
            Self::EpochsPost => "postEpochs",
        }
    }

    /// Whether a successful answer carries a JSON body the caller parses.
    #[must_use]
    pub const fn expects_body(self) -> bool {
        !matches!(self, Self::KeyBackupPut | Self::AgreementKeyPut)
    }
}

/// One signed per-request device proof plus the exact wire request it covers.
///
/// The host must send exactly `method` + `path_and_query` and attach `header_value` to the
/// `X-Flora-Device-Proof` header; otherwise the server reconstructs a different preimage and
/// rejects the request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostRequestProof {
    /// Uppercase HTTP method the proof signs.
    pub method: String,
    /// Exact relative path and query the host must send.
    pub path_and_query: String,
    /// Serialized `X-Flora-Device-Proof` header value.
    pub header_value: String,
}

/// Build the canonical proof of one core-orchestrated operation, or `None` when the operation
/// has no fixed server URI bound to the device.
///
/// The key-backup routes carry the stored device uuid as the `deviceUuid` query parameter, so
/// the signed `pathAndQuery` is exactly the URL the host then sends.
#[cfg(feature = "fcs2")]
#[must_use]
pub fn device_request_proof_for_operation(
    material: &FscpV2DeviceMaterialV2,
    operation: FscpTransportOperation,
) -> Option<HostRequestProof> {
    let (method, path_and_query) = match operation {
        FscpTransportOperation::EpochsPost => {
            ("POST".to_owned(), "/api/messaging/e2e/epochs".to_owned())
        }
        FscpTransportOperation::KeyBackupGet => (
            "GET".to_owned(),
            format!(
                "/api/messaging/e2e/key-backup?deviceUuid={}",
                material.device_uuid()
            ),
        ),
        FscpTransportOperation::KeyBackupPut => (
            "POST".to_owned(),
            format!(
                "/api/messaging/e2e/key-backup?deviceUuid={}",
                material.device_uuid()
            ),
        ),
        _ => return None,
    };
    let timestamp_unix_seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_secs()).ok())?;
    let mut nonce = [0_u8; DEVICE_REQUEST_PROOF_NONCE_BYTES_V2];
    getrandom::fill(&mut nonce).ok()?;
    let halves = material
        .sign_device_request_proof(&method, &path_and_query, timestamp_unix_seconds, &nonce)
        .ok()?;
    let header = DeviceRequestProofHeaderV2 {
        device_uuid: material.device_uuid().to_string(),
        timestamp_unix_seconds,
        nonce_base64_url: encode_base64url_v2(&nonce),
        ed25519_signature_base64_url: halves.ed25519_base64_url,
        ml_dsa65_signature_base64_url: halves.ml_dsa65_base64_url,
    };
    Some(HostRequestProof {
        method,
        path_and_query,
        header_value: header.to_json(),
    })
}

/// One HTTP answer as the host reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FscpTransportResponse {
    /// HTTP status the server answered with.
    pub status: u16,
    /// Body text; `None` for an empty body.
    pub body: Option<String>,
}

/// Transport-level failure: no HTTP answer exists.
///
/// The three variants are the bridge `BridgeTransportOutcome` values other than `ok`; the host
/// names the failure class and the adapter maps it into [`TransportError`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FscpTransportFailure {
    /// The connection could not be established or the body read failed.
    #[error("host transport network failure")]
    Network,
    /// The host call ran past its deadline.
    #[error("host transport timeout")]
    Timeout,
    /// The host read something that is not an HTTP answer.
    #[error("host transport protocol failure")]
    Protocol,
}

/// The port a host implements to perform one FSCP server call.
///
/// - The host glue owns the origin, the request path, the `Authorization` header and its own
///   timeout; the core passes only the operation, the owner subject (`UserAgreementKey`) and the
///   JSON request body.
/// - `body` is the JSON text the core already built from its contracts; a host must send it
///   unchanged with `Content-Type: application/json`.
/// - A non-2xx HTTP status is a normal [`FscpTransportResponse`], not an error: the FSCP
///   orchestration classifies `404`/`409` itself.
pub trait HostTransport {
    /// Perform one server call.
    fn request(
        &self,
        operation: FscpTransportOperation,
        subject: Option<&str>,
        body: Option<&Value>,
    ) -> impl Future<Output = Result<FscpTransportResponse, FscpTransportFailure>>;

    /// Perform one server call bound to a per-request device proof.
    ///
    /// Hosts that transmit the proof send exactly `proof.path_and_query` with `proof.method`
    /// and attach `proof.header_value` as the device proof header. The default forwards to
    /// [`Self::request`], so hosts without a proof channel keep working for unsigned routes.
    fn request_with_proof(
        &self,
        operation: FscpTransportOperation,
        subject: Option<&str>,
        body: Option<&Value>,
        proof: Option<&HostRequestProof>,
    ) -> impl Future<Output = Result<FscpTransportResponse, FscpTransportFailure>> {
        let _ = proof;
        self.request(operation, subject, body)
    }
}

/// [`E2eApi`] over a [`HostTransport`].
///
/// The mapping is the parity rule of `bootstrap.ts` / `messaging.ts` (`parseJson` and the
/// `404 → None` peer-key read): a non-2xx status is [`TransportError::Status`], an empty `2xx`
/// body is `Value::Null`, and a body that is not JSON is [`TransportError::Protocol`].
pub struct NativeE2eApi<T> {
    transport: T,
}

impl<T> NativeE2eApi<T> {
    /// Wrap a host transport.
    #[must_use]
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    /// Read-only access to the host transport.
    #[must_use]
    pub fn transport(&self) -> &T {
        &self.transport
    }
}

impl<T: HostTransport> NativeE2eApi<T> {
    async fn send(
        &self,
        operation: FscpTransportOperation,
        subject: Option<&str>,
        body: Option<&Value>,
    ) -> Result<Value, TransportError> {
        let response = self
            .transport
            .request(operation, subject, body)
            .await
            .map_err(|failure| match failure {
                FscpTransportFailure::Network => TransportError::Network,
                FscpTransportFailure::Timeout => TransportError::Deadline,
                FscpTransportFailure::Protocol => TransportError::Protocol,
            })?;
        parse_json(response.status, response.body.as_deref())
    }
}

fn parse_json(status: u16, body: Option<&str>) -> Result<Value, TransportError> {
    if !(200..300).contains(&status) {
        return Err(TransportError::status(status));
    }
    let Some(text) = body else {
        return Ok(Value::Null);
    };
    if text.trim().is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(text).map_err(|_| TransportError::Protocol)
}

impl<T: HostTransport> E2eApi for NativeE2eApi<T> {
    async fn get_e2e_state(&self) -> Result<Value, TransportError> {
        self.send(FscpTransportOperation::E2eState, None, None)
            .await
    }

    async fn get_key_backup(&self) -> Result<Value, TransportError> {
        self.send(FscpTransportOperation::KeyBackupGet, None, None)
            .await
    }

    async fn put_my_e2e_public_key(&self, payload: &Value) -> Result<Value, TransportError> {
        self.send(FscpTransportOperation::AgreementKeyPut, None, Some(payload))
            .await
    }

    async fn put_key_backup(&self, payload: &Value) -> Result<Value, TransportError> {
        self.send(FscpTransportOperation::KeyBackupPut, None, Some(payload))
            .await
    }

    async fn try_get_user_e2e_public_key(
        &self,
        owner_norm: &str,
    ) -> Result<Option<Value>, TransportError> {
        let owner = owner_norm.trim().to_lowercase();
        let response = self
            .transport
            .request(FscpTransportOperation::UserAgreementKey, Some(&owner), None)
            .await
            .map_err(|failure| match failure {
                FscpTransportFailure::Network => TransportError::Network,
                FscpTransportFailure::Timeout => TransportError::Deadline,
                FscpTransportFailure::Protocol => TransportError::Protocol,
            })?;
        if response.status == 404 {
            return Ok(None);
        }
        parse_json(response.status, response.body.as_deref()).map(Some)
    }

    async fn check_fscp_epoch(&self, payload: &Value) -> Result<Value, TransportError> {
        self.send(FscpTransportOperation::EpochCheck, None, Some(payload))
            .await
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use serde_json::json;

    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Reply {
        Ok(&'static str),
        Status(u16, &'static str),
        Failed(FscpTransportFailure),
    }

    type Call = (FscpTransportOperation, Option<String>, Option<Value>);

    struct FakeTransport {
        replies: RefCell<Vec<Reply>>,
        calls: RefCell<Vec<Call>>,
    }

    impl FakeTransport {
        fn new(replies: Vec<Reply>) -> Self {
            Self {
                replies: RefCell::new(replies),
                calls: RefCell::new(Vec::new()),
            }
        }
    }

    impl HostTransport for FakeTransport {
        async fn request(
            &self,
            operation: FscpTransportOperation,
            subject: Option<&str>,
            body: Option<&Value>,
        ) -> Result<FscpTransportResponse, FscpTransportFailure> {
            self.calls
                .borrow_mut()
                .push((operation, subject.map(str::to_owned), body.cloned()));
            let reply = self.replies.borrow_mut().remove(0);
            match reply {
                Reply::Ok(body) => Ok(FscpTransportResponse {
                    status: 200,
                    body: Some(body.to_owned()),
                }),
                Reply::Status(status, body) => Ok(FscpTransportResponse {
                    status,
                    body: Some(body.to_owned()),
                }),
                Reply::Failed(failure) => Err(failure),
            }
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

    #[test]
    fn the_operation_table_matches_the_bridge_vocabulary() {
        let names = [
            FscpTransportOperation::E2eState,
            FscpTransportOperation::KeyBackupGet,
            FscpTransportOperation::KeyBackupPut,
            FscpTransportOperation::AgreementKeyPut,
            FscpTransportOperation::UserAgreementKey,
            FscpTransportOperation::EpochCheck,
            FscpTransportOperation::EpochsPost,
        ]
        .map(FscpTransportOperation::as_str);
        assert_eq!(
            names,
            [
                "e2eState",
                "keyBackup.get",
                "keyBackup.put",
                "agreementKey.put",
                "userAgreementKey",
                "epochCheck",
                "postEpochs",
            ]
        );
        assert!(FscpTransportOperation::E2eState.expects_body());
        assert!(!FscpTransportOperation::KeyBackupPut.expects_body());
    }

    #[test]
    fn each_e2e_call_maps_to_one_transport_operation() {
        let transport = FakeTransport::new(vec![
            Reply::Ok(r#"{"state":"ready"}"#),
            Reply::Ok(r#"{"backup":{}}"#),
            Reply::Ok(r#"{"ok":true}"#),
            Reply::Ok(""),
            Reply::Ok(r#"{"publicKey":"peer"}"#),
            Reply::Ok(r#"{"currentEpoch":4,"currentSequence":9,"reUnlockRequired":false}"#),
        ]);
        let api = NativeE2eApi::new(transport);
        block_on(api.get_e2e_state()).expect("state read");
        block_on(api.get_key_backup()).expect("backup read");
        block_on(api.put_my_e2e_public_key(&json!({"publicKey":"mine"}))).expect("key publish");
        block_on(api.put_key_backup(&json!({"revision":3}))).expect("backup upload");
        let peer = block_on(api.try_get_user_e2e_public_key(" 4D0F1E2A ")).expect("peer read");
        assert_eq!(peer, Some(json!({"publicKey": "peer"})));
        block_on(api.check_fscp_epoch(&json!({"lastEpoch":4,"lastSequence":9})))
            .expect("epoch check");
        let calls = api.transport().calls.borrow();
        assert_eq!(
            calls
                .iter()
                .map(|(operation, _, _)| *operation)
                .collect::<Vec<_>>(),
            [
                FscpTransportOperation::E2eState,
                FscpTransportOperation::KeyBackupGet,
                FscpTransportOperation::AgreementKeyPut,
                FscpTransportOperation::KeyBackupPut,
                FscpTransportOperation::UserAgreementKey,
                FscpTransportOperation::EpochCheck,
            ]
        );
        assert_eq!(calls[4].1.as_deref(), Some("4d0f1e2a"));
        assert_eq!(calls[2].2, Some(json!({"publicKey": "mine"})));
        assert_eq!(calls[5].2, Some(json!({"lastEpoch": 4, "lastSequence": 9})));
    }

    #[test]
    fn statuses_and_transport_failures_keep_the_taxonomy() {
        let api = NativeE2eApi::new(FakeTransport::new(vec![
            Reply::Status(404, "{}"),
            Reply::Status(409, "{}"),
            Reply::Failed(FscpTransportFailure::Network),
            Reply::Failed(FscpTransportFailure::Timeout),
            Reply::Failed(FscpTransportFailure::Protocol),
            Reply::Ok("not json"),
        ]));
        assert_eq!(
            block_on(api.get_key_backup()).expect_err("404 is an error for the backup read"),
            TransportError::status(404)
        );
        assert_eq!(
            block_on(api.put_key_backup(&json!({}))).expect_err("a conflict is a status"),
            TransportError::status(409)
        );
        assert_eq!(
            block_on(api.get_e2e_state()).expect_err("network"),
            TransportError::Network
        );
        assert_eq!(
            block_on(api.get_e2e_state()).expect_err("timeout"),
            TransportError::Deadline
        );
        assert_eq!(
            block_on(api.get_e2e_state()).expect_err("protocol"),
            TransportError::Protocol
        );
        assert_eq!(
            block_on(api.get_e2e_state()).expect_err("malformed body"),
            TransportError::Protocol
        );
    }

    #[test]
    fn a_missing_peer_key_is_none_and_the_subject_is_normalized() {
        let api = NativeE2eApi::new(FakeTransport::new(vec![Reply::Status(404, "not found")]));
        assert_eq!(
            block_on(api.try_get_user_e2e_public_key("Owner")).expect("404 is none"),
            None
        );
        let calls = api.transport().calls.borrow();
        assert_eq!(calls[0].1.as_deref(), Some("owner"));
    }
}
