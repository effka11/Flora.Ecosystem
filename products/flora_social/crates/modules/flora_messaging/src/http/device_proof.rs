//! Per-request FCS-2 device proof gate (`fscp_v2.md` §3.4; feature `fcs2`).
//!
//! The middleware verifies the `X-Flora-Device-Proof` header against the request method and
//! exact `pathAndQuery` before protected handlers run and inserts [`DeviceProofContext`] with
//! the cryptographically verified device. Three policy classes depend on the account settings:
//!
//! - chat content (conversations, messages, groups, chat list, media assets): while chat
//!   protection is on, an untrusted device cannot read or send messages;
//! - history/key backup: while history protection (which chat protection implies) is on, the
//!   backup service only accepts a verified, trusted device;
//! - trust grants (approve, auto-approve consent, D2D recovery envelope): while any protection is
//!   on, the request must carry a valid proof so handlers can bind it to the approving/source
//!   device and refuse an untrusted device approving another one.
//!
//! Accounts without a v2 primary epoch have no device registry to prove against and keep the
//! legacy authenticated-session behavior. With both settings off the gate passes through.

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use time::OffsetDateTime;

use crate::application::fscp_v2::proof::{
    DEVICE_PROOF_HEADER, DeviceProofReject, FscpV2DeviceProofService, VerifiedV2Device,
};
use crate::http::CurrentUser;

/// Request extension inserted by the gate when a protected route carried a valid proof.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DeviceProofContext {
    /// Device whose registered signing keys produced the verified proof.
    pub(crate) verified: Option<VerifiedV2Device>,
    /// The route required a proof and the account has a v2 primary epoch; handlers fail closed
    /// if the verified device is missing.
    pub(crate) enforced: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RouteClass {
    None,
    HistoryBackup,
    ChatContent,
    TrustGrant,
}

/// Install the device proof gate on the module router (after `with_state`).
pub(crate) fn gate(router: Router, service: Arc<FscpV2DeviceProofService>) -> Router {
    router.layer(axum::middleware::from_fn_with_state(
        service,
        device_proof_gate,
    ))
}

async fn device_proof_gate(
    State(service): State<Arc<FscpV2DeviceProofService>>,
    mut request: Request<Body>,
    next: Next,
) -> Response {
    let Some(user_uuid) = request.extensions().get::<CurrentUser>().map(|user| user.0) else {
        return next.run(request).await;
    };
    let method = request.method().as_str().to_owned();
    let path = request.uri().path().to_owned();
    let Some(path_and_query) = request
        .uri()
        .path_and_query()
        .map(|value| value.as_str().to_owned())
    else {
        return next.run(request).await;
    };
    let class = classify(&method, &path);
    if class == RouteClass::None {
        return next.run(request).await;
    }

    let protection = match class {
        RouteClass::ChatContent => service.requires_chat_protection(user_uuid).await,
        RouteClass::HistoryBackup | RouteClass::TrustGrant => {
            service.requires_history_protection(user_uuid).await
        }
        RouteClass::None => unreachable!("handled above"),
    };
    let protected = match protection {
        Ok(protected) => protected,
        Err(reject) => return rejection_response(reject),
    };
    if !protected {
        return next.run(request).await;
    }
    let has_registry = match service.has_primary_epoch(user_uuid).await {
        Ok(has_registry) => has_registry,
        Err(reject) => return rejection_response(reject),
    };
    if !has_registry {
        return next.run(request).await;
    }

    let header = match single_proof_header(request.headers()) {
        Ok(value) => value,
        Err(reject) => return rejection_response(reject),
    };
    let verified = match service
        .verify(
            user_uuid,
            &method,
            &path_and_query,
            &header,
            OffsetDateTime::now_utc(),
        )
        .await
    {
        Ok(verified) => verified,
        Err(reject) => return rejection_response(reject),
    };
    if matches!(class, RouteClass::ChatContent | RouteClass::HistoryBackup) {
        match service.is_trusted(user_uuid, verified.device_uuid).await {
            Ok(true) => {}
            Ok(false) => return rejection_response(DeviceProofReject::NotTrusted),
            Err(reject) => return rejection_response(reject),
        }
    }

    request.extensions_mut().insert(DeviceProofContext {
        verified: Some(verified),
        enforced: true,
    });
    next.run(request).await
}

fn single_proof_header(headers: &HeaderMap) -> Result<String, DeviceProofReject> {
    let mut values = headers.get_all(DEVICE_PROOF_HEADER).iter();
    let Some(first) = values.next() else {
        return Err(DeviceProofReject::Missing);
    };
    if values.next().is_some() {
        return Err(DeviceProofReject::Malformed);
    }
    first
        .to_str()
        .map(str::trim)
        .ok()
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or(DeviceProofReject::Malformed)
}

/// Map one proof refusal to its HTTP response without leaking internal details.
pub(crate) fn rejection_response(reject: DeviceProofReject) -> Response {
    match reject {
        DeviceProofReject::Internal(detail) => {
            tracing::error!(error = %detail, "device proof verification failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
            )
                .into_response()
        }
        other => {
            let status = StatusCode::from_u16(other.status()).unwrap_or(StatusCode::FORBIDDEN);
            (
                status,
                Json(serde_json::json!({ "error": other.message() })),
            )
                .into_response()
        }
    }
}

fn classify(method: &str, path: &str) -> RouteClass {
    if path == "/api/messaging/e2e/key-backup" || path == "/api/messaging/e2e/history-backup" {
        return RouteClass::HistoryBackup;
    }
    if is_trust_grant(method, path) {
        return RouteClass::TrustGrant;
    }
    if is_chat_content(path) {
        return RouteClass::ChatContent;
    }
    RouteClass::None
}

fn is_trust_grant(method: &str, path: &str) -> bool {
    if epoch_device_action(path, "approve") {
        return method == "POST";
    }
    if epoch_device_action(path, "auto-approve-consent") {
        return method == "POST";
    }
    if epoch_device_action(path, "recover-key") {
        return method == "POST" || method == "GET";
    }
    false
}

/// True for `/api/messaging/e2e/epochs/{keyEpochId}/devices/{deviceUuid}/{action}`.
fn epoch_device_action(path: &str, action: &str) -> bool {
    let Some(rest) = path.strip_prefix("/api/messaging/e2e/epochs/") else {
        return false;
    };
    let parts: Vec<&str> = rest.split('/').collect();
    parts.len() == 4
        && !parts[0].is_empty()
        && parts[1] == "devices"
        && !parts[2].is_empty()
        && parts[3] == action
}

fn is_chat_content(path: &str) -> bool {
    path_is_within(path, "/api/messaging/conversations")
        || path_is_within(path, "/api/messaging/groups")
        || path == "/api/messaging/unread-count"
        || path == "/api/messaging/group-archive-flags"
        || path == "/api/messaging/chat-list-overlay"
        || path_is_within(path, "/api/messaging/chat-folders")
        || path_is_within(path, "/api/messaging/push-preview-targets")
        || path_is_within(path, "/api/messaging/image-assets")
        || path_is_within(path, "/api/messaging/voice-assets")
        || path_is_within(path, "/api/messaging/video-assets")
        || path == "/api/messaging/media-assets"
        || path_is_within(path, "/api/auth/conversations")
        || path == "/api/auth/messages"
        || path_is_within(path, "/api/auth/messages")
}

fn path_is_within(path: &str, base: &str) -> bool {
    path == base
        || path
            .strip_prefix(base)
            .is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use axum::extract::Extension;
    use axum::routing::{get, post};
    use flora_auth_contracts::{
        BoxFuture as AuthBoxFuture, DeviceApprovalPolicy, TrustedDeviceVerifier,
    };
    use http_body_util::BodyExt;
    use tower::util::ServiceExt;
    use uuid::Uuid;

    use super::*;
    use crate::application::fscp_v2::{ProofTestFixture, empty_test_store};
    use crate::http::CurrentUser;

    const TEST_USER: Uuid = uuid::uuid!("a1a1a1a1-a1a1-4a1a-8a1a-a1a1a1a1a1a1");
    const TEST_EPOCH: Uuid = uuid::uuid!("b1b1b1b1-b1b1-4b1b-8b1b-b1b1b1b1b1b1");
    const ACTIVE: Uuid = uuid::uuid!("c1c1c1c1-c1c1-4c1c-8c1c-c1c1c1c1c1c1");
    const PENDING: Uuid = uuid::uuid!("d1d1d1d1-d1d1-4d1d-8d1d-d1d1d1d1d1d1");

    struct Policy {
        history: bool,
        chat: bool,
    }

    impl DeviceApprovalPolicy for Policy {
        fn requires_new_device_approval<'a>(
            &'a self,
            _user_uuid: Uuid,
        ) -> AuthBoxFuture<'a, Result<bool, String>> {
            let value = self.history || self.chat;
            Box::pin(async move { Ok(value) })
        }

        fn requires_chat_protection<'a>(
            &'a self,
            _user_uuid: Uuid,
        ) -> AuthBoxFuture<'a, Result<bool, String>> {
            let value = self.chat;
            Box::pin(async move { Ok(value) })
        }
    }

    struct TrustedOnly(Uuid);

    impl TrustedDeviceVerifier for TrustedOnly {
        fn is_trusted_device<'a>(
            &'a self,
            _user_uuid: Uuid,
            device_uuid: Uuid,
        ) -> AuthBoxFuture<'a, Result<bool, String>> {
            let trusted = device_uuid == self.0;
            Box::pin(async move { Ok(trusted) })
        }
    }

    fn service(
        fixture: &ProofTestFixture,
        history: bool,
        chat: bool,
    ) -> Arc<FscpV2DeviceProofService> {
        let policy: Arc<dyn DeviceApprovalPolicy> = Arc::new(Policy { history, chat });
        let trust: Arc<dyn TrustedDeviceVerifier> =
            Arc::new(TrustedOnly(fixture.active_device_uuid));
        Arc::new(FscpV2DeviceProofService::new(
            fixture.store(),
            Some(policy),
            Some(trust),
        ))
    }

    async fn echo_proof(proof: Option<Extension<DeviceProofContext>>) -> Json<serde_json::Value> {
        let (enforced, device) = match proof {
            Some(Extension(context)) => (
                context.enforced,
                context
                    .verified
                    .map(|verified| verified.device_uuid.to_string()),
            ),
            None => (false, None),
        };
        Json(serde_json::json!({ "enforced": enforced, "deviceUuid": device }))
    }

    fn app(service: Arc<FscpV2DeviceProofService>) -> Router {
        Router::new()
            .route(
                "/api/messaging/conversations",
                get(|| async { "list" }).post(|| async { "created" }),
            )
            .route(
                "/api/messaging/conversations/{conversation_uuid}/messages",
                get(|| async { "messages" }).post(|| async { "sent" }),
            )
            .route(
                "/api/messaging/e2e/key-backup",
                get(echo_proof).post(echo_proof),
            )
            .route(
                "/api/messaging/e2e/history-backup",
                get(echo_proof).post(echo_proof),
            )
            .route(
                "/api/messaging/e2e/epochs/{key_epoch_id}/devices/{device_uuid}/approve",
                post(echo_proof),
            )
            .route(
                "/api/messaging/e2e/epochs/{key_epoch_id}/devices/{device_uuid}/auto-approve-consent",
                post(echo_proof),
            )
            .route(
                "/api/messaging/e2e/epochs/{key_epoch_id}/devices/{device_uuid}/recover-key",
                get(echo_proof).post(echo_proof),
            )
            .route("/api/messaging/e2e/epochs", post(|| async { "epochs" }))
            .route("/api/messaging/e2e/state", get(|| async { "state" }))
            .route("/api/auth/messages", post(|| async { "legacy" }))
            .layer(axum::middleware::from_fn_with_state(
                service,
                device_proof_gate,
            ))
    }

    async fn call(
        router: &Router,
        method: &str,
        uri: &str,
        user: Option<Uuid>,
        proof: Option<&str>,
    ) -> (StatusCode, String) {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(proof) = proof {
            builder = builder.header(DEVICE_PROOF_HEADER, proof);
        }
        let mut request = builder.body(Body::empty()).expect("request");
        if let Some(user) = user {
            request.extensions_mut().insert(CurrentUser(user));
        }
        let response = router.clone().oneshot(request).await.expect("response");
        let status = response.status();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        (status, String::from_utf8(bytes.to_vec()).expect("utf8"))
    }

    #[tokio::test]
    async fn chat_protection_requires_proof_and_trust_for_chat_surfaces() {
        let fixture = ProofTestFixture::new(TEST_USER, TEST_EPOCH, ACTIVE, PENDING);
        let router = app(service(&fixture, true, true));
        let timestamp = OffsetDateTime::now_utc().unix_timestamp();
        let path = "/api/messaging/conversations";

        let (status, body) = call(&router, "GET", path, Some(TEST_USER), None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("Device proof is required."));

        let proof = fixture.proof_header(PENDING, "GET", path, timestamp, 10);
        let (status, body) = call(&router, "GET", path, Some(TEST_USER), Some(&proof)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("not trusted"));

        let proof = fixture.proof_header(ACTIVE, "GET", path, timestamp, 11);
        let (status, body) = call(&router, "GET", path, Some(TEST_USER), Some(&proof)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "list");

        let messages = format!("/api/messaging/conversations/{}/messages", Uuid::now_v7());
        let (status, _) = call(&router, "POST", &messages, Some(TEST_USER), None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = call(&router, "POST", "/api/auth/messages", Some(TEST_USER), None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let (status, body) = call(
            &router,
            "GET",
            "/api/messaging/e2e/state",
            Some(TEST_USER),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "state");
    }

    #[tokio::test]
    async fn history_protection_gates_backups_and_keeps_chat_readable() {
        let fixture = ProofTestFixture::new(TEST_USER, TEST_EPOCH, ACTIVE, PENDING);
        let router = app(service(&fixture, true, false));
        let timestamp = OffsetDateTime::now_utc().unix_timestamp();

        let (status, body) = call(
            &router,
            "GET",
            "/api/messaging/conversations",
            Some(TEST_USER),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "list");

        let path = "/api/messaging/e2e/key-backup";
        let (status, body) = call(&router, "GET", path, Some(TEST_USER), None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("Device proof is required."));

        let pending_path = format!("{path}?deviceUuid={PENDING}");
        let proof = fixture.proof_header(PENDING, "GET", &pending_path, timestamp, 12);
        let (status, body) =
            call(&router, "GET", &pending_path, Some(TEST_USER), Some(&proof)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("not trusted"));

        let active_path = format!("/api/messaging/e2e/key-backup?deviceUuid={ACTIVE}");
        let proof = fixture.proof_header(ACTIVE, "GET", &active_path, timestamp, 13);
        let (status, body) =
            call(&router, "GET", &active_path, Some(TEST_USER), Some(&proof)).await;
        assert_eq!(status, StatusCode::OK);
        let parsed: serde_json::Value = serde_json::from_str(&body).expect("json");
        assert_eq!(parsed["enforced"], true);
        assert_eq!(parsed["deviceUuid"], ACTIVE.to_string());
    }

    #[tokio::test]
    async fn trust_grant_routes_need_proof_only_while_protection_is_on() {
        let fixture = ProofTestFixture::new(TEST_USER, TEST_EPOCH, ACTIVE, PENDING);
        let timestamp = OffsetDateTime::now_utc().unix_timestamp();
        let protected = app(service(&fixture, true, false));

        let approve_path =
            format!("/api/messaging/e2e/epochs/{TEST_EPOCH}/devices/{PENDING}/approve");
        let (status, _) = call(&protected, "POST", &approve_path, Some(TEST_USER), None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let consent_path = format!(
            "/api/messaging/e2e/epochs/{TEST_EPOCH}/devices/{PENDING}/auto-approve-consent"
        );
        let proof = fixture.proof_header(PENDING, "POST", &consent_path, timestamp, 14);
        let (status, body) = call(
            &protected,
            "POST",
            &consent_path,
            Some(TEST_USER),
            Some(&proof),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let parsed: serde_json::Value = serde_json::from_str(&body).expect("json");
        assert_eq!(parsed["enforced"], true);

        let recover_path =
            format!("/api/messaging/e2e/epochs/{TEST_EPOCH}/devices/{PENDING}/recover-key");
        let (status, _) = call(&protected, "GET", &recover_path, Some(TEST_USER), None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let open = app(service(&fixture, false, false));
        let (status, body) = call(&open, "POST", &approve_path, Some(TEST_USER), None).await;
        assert_eq!(status, StatusCode::OK);
        let parsed: serde_json::Value = serde_json::from_str(&body).expect("json");
        assert_eq!(parsed["enforced"], false);
    }

    #[tokio::test]
    async fn device_proof_is_bound_to_method_path_and_nonce() {
        let fixture = ProofTestFixture::new(TEST_USER, TEST_EPOCH, ACTIVE, PENDING);
        let router = app(service(&fixture, true, true));
        let timestamp = OffsetDateTime::now_utc().unix_timestamp();
        let path = "/api/messaging/conversations";

        let proof = fixture.proof_header(ACTIVE, "GET", path, timestamp, 15);
        let (status, _) = call(&router, "POST", path, Some(TEST_USER), Some(&proof)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let (status, body) = call(&router, "GET", path, Some(TEST_USER), Some(&proof)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "list");
        let (status, body) = call(&router, "GET", path, Some(TEST_USER), Some(&proof)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("already used"));

        // No `CurrentUser`: the JWT layer upstream is responsible for authentication.
        let (status, _) = call(&router, "GET", path, None, None).await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn chat_protection_without_a_v2_primary_epoch_keeps_legacy_access() {
        let policy: Arc<dyn DeviceApprovalPolicy> = Arc::new(Policy {
            history: true,
            chat: true,
        });
        let trust: Arc<dyn TrustedDeviceVerifier> = Arc::new(TrustedOnly(ACTIVE));
        let service = Arc::new(FscpV2DeviceProofService::new(
            empty_test_store(),
            Some(policy),
            Some(trust),
        ));
        let router = app(service);
        let (status, body) = call(
            &router,
            "GET",
            "/api/messaging/conversations",
            Some(TEST_USER),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "list");
    }
}
