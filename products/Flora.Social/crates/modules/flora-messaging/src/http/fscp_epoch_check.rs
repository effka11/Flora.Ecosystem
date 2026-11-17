//! FSCP epoch check — общий handler для shell-internal и native public маршрутов.
//!
//! Оба пути (`/_internal/fscp/epoch-check`, `/fscp/epoch-check`) живут в
//! `protected_router`: Bearer/JWT и session validation навешивает `flora-social`.
//! CSRF для internal-пути — ответственность shell/proxy (ADR-16 rev 20.2).

use axum::Json;
use axum::extract::{Extension, State};
use axum::response::{IntoResponse, Response};
use flora_messaging_contracts::FscpEpochCheckRequest;

use crate::http::{CurrentUser, MessagingState};

pub async fn post_epoch_check(
    State(state): State<MessagingState>,
    Extension(user): Extension<CurrentUser>,
    Json(body): Json<FscpEpochCheckRequest>,
) -> Response {
    match state.epoch_check.check(user.0, body).await {
        Ok(dto) => Json(dto).into_response(),
        Err(error) => crate::http::internal(error.to_string()),
    }
}
