#![forbid(unsafe_code)]
//! `/messages`: the read-only conversation list shell (wave 178).
//!
//! The source page is the FSCP chat; this slice renders only the list surface.
//! The thread, folders, create menu and composer stay with the front-door
//! owner, and the page reads no upstream: it is a static signed-in shell, so
//! the route only checks the live session and resolves fixed content.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use flora_shell::epoch_check::ShellState;
use social_web_view::content::{self, Route};
use social_web_view::i18n::Locale;

use crate::routes::{page_data, page_session, redirect_to_login, respond_content};

/// GET `/messages`: the read-only conversation list shell for a signed-in
/// browser.
pub async fn show(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    let Ok(session) = page_session(&state, &headers).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !session.signed_in {
        return redirect_to_login();
    }
    // The source page is Russian-only, like `/communities`.
    let data = page_data(&session, &state, Route::Messages, Locale::Ru);
    let Ok(content) = content::resolve_messages(&data) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    respond_content(&data, content, &session, &state, StatusCode::OK)
}
