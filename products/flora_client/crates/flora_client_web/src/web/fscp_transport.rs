#![forbid(unsafe_code)]
//! JS transport seam of the wasm FSCP facade (`P6-3a` / `W2c1b-security`, ABI 4).
//!
//! `flora-client-fscp` is I/O-free and names its server calls through the [`E2eApi`] port; this
//! module turns that port into the single seam a *web host* implements. Rust names one operation
//! from a closed table and hands the host a JSON request string; the host owns the origin, the
//! path, the access token, CSRF, cookies and its own timeout, performs the call and answers a JSON
//! string. No URL, header, credential or cookie ever enters Rust (`next_architecture.md` §8.1,
//! `ffi_abi.md` §2.1/§6).
//!
//! # Envelope (frozen)
//!
//! Request:  `{"op": "<name>", "ownerUserUuid"?: string, "payload"?: <json>}`
//!
//! Response: `{"ok": true, "body": <json>}` or
//! `{"ok": false, "error": "network" | "deadline" | "protocol" | {"status": <u16>}}`
//!
//! The seven operation names are [`FscpTransportOperation::as_str`]. A `404` is a normal answer (the
//! orchestration classifies it), so the host reports it as `{"error": {"status": 404}}`, never as a
//! failure of its own. The epoch bootstrap answer carries a §16 `code` inside the error object;
//! [`parse_epoch_reply`] reads that shape without changing the v1 taxonomy.
//!
//! # Fail-closed rules
//!
//! - No callback stored (`fscp_transport_set` never called, or this artifact built without
//!   `bindings`) is [`super::fscp_facade::FscpFacadeErrorCode::TransportNotConfigured`], checked
//!   before the entry reads the sealed store or issues any request.
//! - A response that is not the envelope above — a non-JSON string, a missing `ok`, an unknown
//!   error name, a status outside `u16` — is
//!   [`super::fscp_facade::FscpFacadeErrorCode::TransportResponseInvalid`]. The adapter maps it to
//!   [`TransportError::Protocol`] so the orchestration stops retrying, and records that the seam
//!   itself was broken ([`WebE2eApi::took_invalid_response`]): the entry then
//!   throws the code instead of folding a host-integration fault into a soft `transient_error`
//!   status.
//! - A host callback that throws or rejects its promise is an unusable answer, so it is treated as
//!   an invalid response. A host must classify its own failures into the three names above; an
//!   exception it cannot classify is not retried.

use std::cell::RefCell;
use std::future::Future;

use flora_client::TransportError;
use flora_client_fscp::{E2eApi, normalize_owner};
use serde_json::{Map, Value};

/// The closed operation table of the seam.
///
/// The host maps each name to a path and a method; the core never names a URL. The vocabulary
/// matches the five `E2eApi` server calls plus the epoch check and the epoch bootstrap POST.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FscpTransportOperation {
    /// `GET` own messaging e2e state.
    E2eState,
    /// `GET` own key backup; `404` is a restore scenario.
    KeyBackupGet,
    /// `PUT` own key backup.
    KeyBackupPut,
    /// `PUT` own agreement public key.
    AgreementKeyPut,
    /// `GET` another user's agreement public key; `404` means "none published".
    UserAgreementKey,
    /// `POST` the FSCP epoch check.
    EpochCheck,
    /// `POST .../epochs`: create the first v2 primary epoch (bootstrap) or rotate one.
    EpochsPost,
}

impl FscpTransportOperation {
    /// The wire name of this operation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::E2eState => "getE2eState",
            Self::KeyBackupGet => "getKeyBackup",
            Self::KeyBackupPut => "putKeyBackup",
            Self::AgreementKeyPut => "putMyE2ePublicKey",
            Self::UserAgreementKey => "tryGetUserE2ePublicKey",
            Self::EpochCheck => "checkEpoch",
            Self::EpochsPost => "postEpochs",
        }
    }
}

/// One request as the host sees it, before serialization.
///
/// `owner_user_uuid` is present only for [`FscpTransportOperation::UserAgreementKey`] and is already
/// normalised (`trim().to_lowercase()`, the TS rule). `payload` is present for the three calls that
/// carry a body; the map is inserted in the frozen field order, so the JSON text is stable.
#[derive(Debug, Clone, PartialEq)]
pub struct FscpTransportRequest<'a> {
    /// Operation the host must perform.
    pub operation: FscpTransportOperation,
    /// Normalised owner subject of a peer-key read.
    pub owner_user_uuid: Option<&'a str>,
    /// JSON body of a write or of the epoch check.
    pub payload: Option<&'a Value>,
}

impl FscpTransportRequest<'_> {
    /// Serialize the request envelope.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut map = Map::new();
        map.insert(
            "op".to_owned(),
            Value::String(self.operation.as_str().to_owned()),
        );
        if let Some(owner) = self.owner_user_uuid {
            map.insert("ownerUserUuid".to_owned(), Value::String(owner.to_owned()));
        }
        if let Some(payload) = self.payload {
            map.insert("payload".to_owned(), payload.clone());
        }
        Value::Object(map).to_string()
    }
}

/// The one host callback: a request envelope in, a response envelope out.
///
/// The host glue is free to be a promise over `fetch`, a server-rendered bridge call or a test
/// double; this crate only sees the two strings.
pub trait JsTransport {
    /// Perform one exchange.
    ///
    /// A host that cannot perform the call resolves with the failure envelope
    /// (`{"ok": false, "error": "network"}` or `"deadline"`/`"protocol"`), never with an empty
    /// string: the empty string is an invalid response and stops the orchestration.
    fn send(&self, request_json: String) -> impl Future<Output = String>;
}

/// One parsed response envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FscpTransportReply {
    /// `{"ok": true, "body": <json>}`; an absent body is [`Value::Null`], like an empty `2xx` body.
    Ok(Value),
    /// `{"ok": false, "error": ...}` mapped onto the transport taxonomy.
    Failure(TransportError),
}

/// Parse the response envelope; `None` when it is not the frozen shape.
///
/// This is the one place the seam's error vocabulary is read: `"network"`, `"deadline"`,
/// `"protocol"` and `{"status": <u16>}`. Everything else — unparsable text, a non-object root, a
/// missing or non-boolean `ok`, an unknown error name, a non-integer or out-of-range status — is an
/// invalid response.
#[must_use]
pub fn parse_transport_reply(raw: &str) -> Option<FscpTransportReply> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let envelope = value.as_object()?;
    if envelope.get("ok")?.as_bool()? {
        let body = envelope.get("body").cloned().unwrap_or(Value::Null);
        return Some(FscpTransportReply::Ok(body));
    }
    match envelope.get("error")? {
        Value::String(name) => {
            let error = match name.as_str() {
                "network" => TransportError::Network,
                "deadline" => TransportError::Deadline,
                "protocol" => TransportError::Protocol,
                _ => return None,
            };
            Some(FscpTransportReply::Failure(error))
        }
        Value::Object(failure) => {
            let status = u16::try_from(failure.get("status")?.as_u64()?).ok()?;
            Some(FscpTransportReply::Failure(TransportError::status(status)))
        }
        _ => None,
    }
}

/// One parsed `POST .../epochs` answer.
///
/// The epochs endpoint reports a §16 refusal as a `code` inside the error object, a field the v1
/// envelope taxonomy cannot carry. This type and [`parse_epoch_reply`] are separate so
/// [`parse_transport_reply`] keeps its frozen v1 meaning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FscpV2EpochReply {
    /// `{"ok": true, ...}`: the epoch was created, or the exact replay returned its stored result.
    Accepted,
    /// `{"ok": false, "error": {"status": <u16>, "code": <string>}}`: a classified refusal.
    Rejected {
        /// §16 `code` of the refusal, not yet classified.
        code: String,
    },
}

/// Parse a `POST .../epochs` response envelope; `None` when it is not that shape.
///
/// `Accepted` is any `{"ok": true, ...}` answer. `Rejected` requires the error object with a
/// `u16` `status` and a string `code`; an error without a `code` is not an epoch refusal, so the
/// caller falls back to [`parse_transport_reply`] (a `409`-style answer becomes a status failure).
/// Everything else — unparsable text, a non-object root, a missing or non-boolean `ok`, a missing
/// or out-of-range status, a non-string code — is `None`.
#[must_use]
pub fn parse_epoch_reply(raw: &str) -> Option<FscpV2EpochReply> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let envelope = value.as_object()?;
    if envelope.get("ok")?.as_bool()? {
        return Some(FscpV2EpochReply::Accepted);
    }
    let failure = envelope.get("error")?.as_object()?;
    u16::try_from(failure.get("status")?.as_u64()?).ok()?;
    let code = failure.get("code")?.as_str()?.to_owned();
    Some(FscpV2EpochReply::Rejected { code })
}

/// [`E2eApi`] over one [`JsTransport`].
///
/// Each port method becomes exactly one exchange. The mapping is the parity rule of `bootstrap.ts` /
/// `messaging.ts`: a failure envelope becomes the matching [`TransportError`], a non-`2xx` status is
/// [`TransportError::Status`], and the peer-key read reports `404` as `Ok(None)`.
///
/// The adapter also remembers whether any exchange of this call chain answered something that is
/// not the envelope ([`Self::took_invalid_response`]). The facade entries inspect that flag after
/// the orchestration returns, because a host-integration fault must surface as a facade code, not
/// as a soft `transient_error` status the orchestration would otherwise report.
pub struct WebE2eApi<T> {
    transport: T,
    invalid_response: RefCell<bool>,
}

impl<T> WebE2eApi<T> {
    /// Wrap one host transport.
    #[must_use]
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            invalid_response: RefCell::new(false),
        }
    }

    /// Read-only access to the host transport.
    #[must_use]
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// Whether an exchange of this call chain answered something that is not the frozen envelope.
    #[must_use]
    pub fn took_invalid_response(&self) -> bool {
        *self.invalid_response.borrow()
    }
}

impl<T: JsTransport> WebE2eApi<T> {
    async fn send(
        &self,
        operation: FscpTransportOperation,
        owner_user_uuid: Option<&str>,
        payload: Option<&Value>,
    ) -> Result<Value, TransportError> {
        let request = FscpTransportRequest {
            operation,
            owner_user_uuid,
            payload,
        };
        let raw = self.transport.send(request.to_json()).await;
        match parse_transport_reply(&raw) {
            Some(FscpTransportReply::Ok(body)) => Ok(body),
            Some(FscpTransportReply::Failure(error)) => Err(error),
            None => {
                *self.invalid_response.borrow_mut() = true;
                Err(TransportError::Protocol)
            }
        }
    }
}

impl<T: JsTransport> E2eApi for WebE2eApi<T> {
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
        let owner = normalize_owner(owner_norm);
        match self
            .send(FscpTransportOperation::UserAgreementKey, Some(&owner), None)
            .await
        {
            Ok(body) => Ok(Some(body)),
            Err(TransportError::Status { status: 404 }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn check_fscp_epoch(&self, payload: &Value) -> Result<Value, TransportError> {
        self.send(FscpTransportOperation::EpochCheck, None, Some(payload))
            .await
    }
}

// The host callback of this JS realm; `None` is a fail-closed seam (facade code 33).
#[cfg(feature = "bindings")]
thread_local! {
    /// The stored host callback.
    static FSCP_TRANSPORT: RefCell<Option<js_sys::Function>> = const { RefCell::new(None) };
}

/// Store the host callback of this JS realm, replacing any previous one.
///
/// Called once by the host wrapper (`setTransport` in
/// `packages/flora_client_core/src/fscp/wasm.ts`). The callback takes one request JSON string and
/// resolves with one response JSON string.
#[cfg(feature = "bindings")]
pub fn set_transport(callback: js_sys::Function) {
    FSCP_TRANSPORT.with(|slot| *slot.borrow_mut() = Some(callback));
}

/// The stored host callback, when the host configured one.
#[cfg(feature = "bindings")]
#[must_use]
pub fn configured_transport() -> Option<js_sys::Function> {
    FSCP_TRANSPORT.with(|slot| slot.borrow().clone())
}

/// [`JsTransport`] over one JS callback.
///
/// The type exists in every profile so the entry signatures stay uniform; only a `bindings` build
/// can obtain a callback (`configured_api` returns `None` everywhere else), so a host build can
/// never reach a JS call.
#[derive(Clone, Debug)]
pub struct WasmJsTransport {
    callback: js_sys::Function,
}

impl WasmJsTransport {
    /// Wrap one JS callback.
    #[must_use]
    pub fn new(callback: js_sys::Function) -> Self {
        Self { callback }
    }
}

impl JsTransport for WasmJsTransport {
    async fn send(&self, request_json: String) -> String {
        let Ok(outcome) = self.callback.call1(
            &wasm_bindgen::JsValue::UNDEFINED,
            &wasm_bindgen::JsValue::from_str(&request_json),
        ) else {
            return String::new();
        };
        let Ok(promise) = wasm_bindgen::JsCast::dyn_into::<js_sys::Promise>(outcome) else {
            return String::new();
        };
        match wasm_bindgen_futures::JsFuture::from(promise).await {
            Ok(value) => value.as_string().unwrap_or_default(),
            Err(_) => String::new(),
        }
    }
}

/// The [`E2eApi`] of one call chain over the configured host callback.
///
/// `None` when the host never called the setter: every transport-bound entry then fails closed with
/// the `TransportNotConfigured` code before it touches the store.
#[cfg(feature = "bindings")]
#[must_use]
pub fn configured_api() -> Option<WebE2eApi<WasmJsTransport>> {
    configured_transport().map(|callback| WebE2eApi::new(WasmJsTransport::new(callback)))
}

/// A profile without `bindings` has no JS seam to reach.
#[cfg(not(feature = "bindings"))]
#[must_use]
pub fn configured_api() -> Option<WebE2eApi<WasmJsTransport>> {
    None
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    use serde_json::json;

    use super::*;

    /// Host double: records the request strings and answers the canned replies in order.
    struct FakeHost {
        replies: RefCell<Vec<String>>,
        requests: RefCell<Vec<String>>,
    }

    impl FakeHost {
        fn new(replies: Vec<String>) -> Self {
            Self {
                replies: RefCell::new(replies),
                requests: RefCell::new(Vec::new()),
            }
        }

        fn requests(&self) -> Vec<String> {
            self.requests.borrow().clone()
        }
    }

    impl JsTransport for FakeHost {
        async fn send(&self, request_json: String) -> String {
            self.requests.borrow_mut().push(request_json);
            self.replies.borrow_mut().remove(0)
        }
    }

    fn ok_body(body: Value) -> String {
        json!({ "ok": true, "body": body }).to_string()
    }

    fn status_error(status: u16) -> String {
        json!({ "ok": false, "error": { "status": status } }).to_string()
    }

    fn failure(name: &str) -> String {
        json!({ "ok": false, "error": name }).to_string()
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = pin!(future);
        let mut context = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
                return output;
            }
        }
    }

    #[test]
    fn the_operation_table_is_frozen() {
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
                "getE2eState",
                "getKeyBackup",
                "putKeyBackup",
                "putMyE2ePublicKey",
                "tryGetUserE2ePublicKey",
                "checkEpoch",
                "postEpochs",
            ]
        );
    }

    #[test]
    fn each_port_call_maps_onto_one_request_envelope() {
        let host = FakeHost::new(vec![
            ok_body(json!({"state": "ready"})),
            ok_body(json!({"backup": {}})),
            ok_body(json!({"stored": true})),
            ok_body(json!({"deviceUuid": "d"})),
            ok_body(json!({"publicKeyBase64": "peer"})),
            ok_body(json!({"currentEpoch": 1})),
        ]);
        let api = WebE2eApi::new(host);
        block_on(api.get_e2e_state()).expect("state read");
        block_on(api.get_key_backup()).expect("backup read");
        block_on(api.put_key_backup(&json!({"keyBackup": {}}))).expect("backup write");
        block_on(api.put_my_e2e_public_key(&json!({"publicKeyBase64": "mine"}))).expect("publish");
        let peer = block_on(api.try_get_user_e2e_public_key("  4D0F1E2A ")).expect("peer read");
        assert_eq!(peer, Some(json!({"publicKeyBase64": "peer"})));
        block_on(api.check_fscp_epoch(&json!({"epoch": 1}))).expect("epoch check");

        assert_eq!(
            api.transport().requests(),
            [
                "{\"op\":\"getE2eState\"}",
                "{\"op\":\"getKeyBackup\"}",
                "{\"op\":\"putKeyBackup\",\"payload\":{\"keyBackup\":{}}}",
                "{\"op\":\"putMyE2ePublicKey\",\"payload\":{\"publicKeyBase64\":\"mine\"}}",
                "{\"op\":\"tryGetUserE2ePublicKey\",\"ownerUserUuid\":\"4d0f1e2a\"}",
                "{\"op\":\"checkEpoch\",\"payload\":{\"epoch\":1}}",
            ]
        );
        assert!(!api.took_invalid_response());
    }

    #[test]
    fn the_error_names_map_onto_the_transport_taxonomy() {
        assert_eq!(
            parse_transport_reply(&failure("network")),
            Some(FscpTransportReply::Failure(TransportError::Network))
        );
        assert_eq!(
            parse_transport_reply(&failure("deadline")),
            Some(FscpTransportReply::Failure(TransportError::Deadline))
        );
        assert_eq!(
            parse_transport_reply(&failure("protocol")),
            Some(FscpTransportReply::Failure(TransportError::Protocol))
        );
        assert_eq!(
            parse_transport_reply(&status_error(404)),
            Some(FscpTransportReply::Failure(TransportError::status(404)))
        );
        assert_eq!(
            parse_transport_reply("{\"ok\":true,\"body\":{\"state\":\"ready\"}}"),
            Some(FscpTransportReply::Ok(json!({"state": "ready"})))
        );
        // An absent body is the empty-body answer of a `2xx` call.
        assert_eq!(
            parse_transport_reply("{\"ok\":true}"),
            Some(FscpTransportReply::Ok(Value::Null))
        );
    }

    #[test]
    fn malformed_replies_are_invalid_not_failures() {
        for raw in [
            "",
            "not json",
            "[]",
            "null",
            "{}",
            "{\"ok\":\"true\",\"body\":null}",
            "{\"ok\":false}",
            "{\"ok\":false,\"error\":\"boom\"}",
            "{\"ok\":false,\"error\":{\"status\":-1}}",
            "{\"ok\":false,\"error\":{\"status\":70000}}",
            "{\"ok\":false,\"error\":{\"status\":404.5}}",
            "{\"ok\":false,\"error\":[404]}",
        ] {
            assert!(parse_transport_reply(raw).is_none(), "{raw}");
        }
    }

    #[test]
    fn an_invalid_reply_stops_the_chain_as_a_protocol_failure() {
        let api = WebE2eApi::new(FakeHost::new(vec!["not json".to_owned()]));
        assert_eq!(
            block_on(api.get_e2e_state()).expect_err("invalid reply"),
            TransportError::Protocol
        );
        assert!(api.took_invalid_response());

        let clean = WebE2eApi::new(FakeHost::new(vec![failure("network")]));
        assert_eq!(
            block_on(clean.get_e2e_state()).expect_err("network"),
            TransportError::Network
        );
        assert!(!clean.took_invalid_response());
    }

    #[test]
    fn a_missing_peer_key_is_none_and_the_subject_is_normalised() {
        let api = WebE2eApi::new(FakeHost::new(vec![status_error(404)]));
        assert_eq!(
            block_on(api.try_get_user_e2e_public_key("Owner")).expect("404 is none"),
            None
        );
        assert_eq!(
            api.transport().requests(),
            ["{\"op\":\"tryGetUserE2ePublicKey\",\"ownerUserUuid\":\"owner\"}"]
        );

        let failing = WebE2eApi::new(FakeHost::new(vec![status_error(500)]));
        assert_eq!(
            block_on(failing.try_get_user_e2e_public_key("owner")).expect_err("500"),
            TransportError::status(500)
        );
    }
}
