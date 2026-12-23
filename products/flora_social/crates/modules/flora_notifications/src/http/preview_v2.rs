//! Preview v2 HTTP surface (`fscp_v2.md` §14; feature `fcs2`).
//!
//! `POST` validates and stores a `fscpnp2:` envelope. Validation failures are
//! not HTTP errors: §14.1 step 5 keeps the generic push and never blocks the
//! referenced message, so a rejected preview answers `200` with
//! `previewAccepted: false`.
//!
//! `GET` returns opaque stored envelopes for one referenced wire so a native
//! recipient (woken by the generic push) can verify and display locally. Web
//! devices publish `previewKey: null` and get an empty list (D28/D39).

use axum::Json;
use axum::Router;
use axum::extract::{Extension, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use flora_notifications_contracts::{PendingPreviewsV2Dto, PreviewV2SubmitRequestDto};
use serde::Deserialize;
use std::sync::Arc;
use uuid::Uuid;

use super::CurrentUser;
use crate::application::{PreviewV2Service, submit_result};

/// Preview v2 routes with their own state; merged into the module router before
/// the account-status write gate so POST stays gated like the other writes.
pub fn preview_v2_router(service: Arc<PreviewV2Service>) -> Router {
    Router::new()
        .route(
            "/api/auth/notifications/message-previews",
            get(list_previews).post(submit_preview),
        )
        .with_state(service)
}

pub async fn submit_preview(
    State(service): State<Arc<PreviewV2Service>>,
    Extension(user): Extension<CurrentUser>,
    Json(body): Json<PreviewV2SubmitRequestDto>,
) -> Response {
    match service.submit(user.0, &body.envelope).await {
        Ok(outcome) => Json(submit_result(outcome)).into_response(),
        Err(error) => internal(error, "preview v2 submit"),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewQuery {
    pub wire_message_uuid: Uuid,
}

pub async fn list_previews(
    State(service): State<Arc<PreviewV2Service>>,
    Extension(user): Extension<CurrentUser>,
    Query(query): Query<PreviewQuery>,
) -> Response {
    match service.pending(user.0, query.wire_message_uuid).await {
        Ok(items) => Json(PendingPreviewsV2Dto { items }).into_response(),
        Err(error) => internal(error, "preview v2 list"),
    }
}

fn internal(error: String, context: &'static str) -> Response {
    tracing::error!(%error, context, "notifications http failed");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(serde_json::json!({ "error": "Внутренняя ошибка сервера." })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Method, Request, StatusCode};
    use http_body_util::BodyExt;
    use time::OffsetDateTime;
    use tower::util::ServiceExt;

    use super::*;
    use crate::application::{PreviewStoreFuture, PreviewV2Row, PreviewV2Store, PreviewV2Write};

    struct EmptyStore;

    impl PreviewV2Store for EmptyStore {
        fn upsert(&self, _write: PreviewV2Write) -> PreviewStoreFuture<'_, Result<(), String>> {
            Box::pin(async { Ok(()) })
        }

        fn previews_for(
            &self,
            _recipient_user_uuid: Uuid,
            _wire_message_uuid: Uuid,
        ) -> PreviewStoreFuture<'_, Result<Vec<PreviewV2Row>, String>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn delete_expired(
            &self,
            _now: OffsetDateTime,
        ) -> PreviewStoreFuture<'_, Result<u64, String>> {
            Box::pin(async { Ok(0) })
        }
    }

    fn router() -> Router {
        preview_v2_router(Arc::new(PreviewV2Service::new(Arc::new(EmptyStore))))
    }

    fn with_user(method: Method, uri: &str, body: Body) -> Request<Body> {
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .body(body)
            .expect("request");
        request
            .extensions_mut()
            .insert(CurrentUser(Uuid::from_u128(0x0f1ce)));
        request
    }

    #[tokio::test]
    async fn malformed_preview_is_generic_push_not_an_http_error() {
        let response = router()
            .oneshot(with_user(
                Method::POST,
                "/api/auth/notifications/message-previews",
                Body::from(r#"{"envelope":"fscpnp2:%%%"}"#),
            ))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(json["previewAccepted"], false);
        assert_eq!(json["genericPush"], true);
    }

    #[tokio::test]
    async fn preview_list_is_empty_without_ports() {
        let response = router()
            .oneshot(with_user(
                Method::GET,
                "/api/auth/notifications/message-previews?wireMessageUuid=9d2b6e41-7c83-4a05-8f16-3b5d9a2e7c04",
                Body::empty(),
            ))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(json["items"], serde_json::json!([]));
    }

    #[tokio::test]
    async fn preview_routes_require_a_wire_message_uuid() {
        let response = router()
            .oneshot(with_user(
                Method::GET,
                "/api/auth/notifications/message-previews",
                Body::empty(),
            ))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
}
