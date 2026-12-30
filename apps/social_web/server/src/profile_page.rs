#![forbid(unsafe_code)]
//! `/profile/{username}` and `/profile` handlers backed by `flora-api`.
//!
//! The public profile is readable anonymously with an optional Bearer token
//! that personalizes follow/message state, presence and post engagement. A
//! stale shell session is dropped and the same public page is rendered
//! anonymously; an unknown username is a localized `404`, and a transport or
//! contract fault fails closed with the retry page (`503`) while keeping the
//! session.
//!
//! The own profile requires a live shell session: the access token resolves
//! `/api/auth/me` and the wall of that viewer, then renders the private
//! `noindex,nofollow` view without a canonical URL.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_client_api_contracts::{MeResponse, PostVideoDto, PostVideoStatus};
use flora_shell::auth_upstream::ViewerOutcome;
use flora_shell::epoch_check::ShellState;
use flora_shell::form_token::{FormAdmission, FormTokenBinding, FormTokenRequest};
use flora_shell::no_js_form::{
    FORM_TOKEN_FIELD, FormFieldKind, FormFieldSpec, FormSchema, submitted_field,
    verify_submission_request, verify_submission_timing,
};
use flora_shell::profile_upstream::{
    PROFILE_POSTS_TAKE_DEFAULT, ProfileOutcome, ProfilePostDto, ProfileUpstream, PublicProfileDto,
};
use flora_shell::render::ERROR_CACHE_CONTROL;
use flora_shell::session_guard::{self, AccessTokenOutcome};
use flora_shell::{
    AccountOutcome, FormRateDecision, access_token, issue_form_token, verify_form_token,
};
use social_web_view::content::{
    self, ErrorKind, PostVideo, PostVideoState, ProfileIdentity, ProfilePostSource,
    ProfileSetupErrorKind, ProfileSetupRender, Route,
};
use social_web_view::i18n::Locale;

use crate::routes::{
    PageSession, locale, page_data, page_session, redirect_to_login, respond, respond_content,
    session_cookie,
};

/// GET `/profile/{username}`: the public profile page.
pub async fn show_public(
    State(state): State<ShellState>,
    headers: HeaderMap,
    Path(username): Path<String>,
) -> Response {
    let Some(profile) = state.profile.clone() else {
        return not_found();
    };
    let Ok(mut session) = page_session(&state, &headers).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let page_locale = locale(&headers);
    let mut token: Option<String> = None;
    let mut session_id: Option<String> = None;
    if session.signed_in
        && let Some(id) = session_cookie(&state, &headers)
    {
        match session_guard::access_token(&state, &id).await {
            AccessTokenOutcome::Token(value) => {
                token = Some(value);
                session_id = Some(id);
            }
            // A public profile stays readable: the dead session is dropped and
            // the page continues anonymously.
            AccessTokenOutcome::Unauthenticated => {
                state.sessions.remove_session(&id);
                let Ok(anonymous) = page_session(&state, &headers).await else {
                    return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                };
                session = anonymous;
            }
            AccessTokenOutcome::Unavailable => {
                return respond_error(
                    &session,
                    &state,
                    page_locale,
                    ErrorKind::Unavailable,
                    StatusCode::SERVICE_UNAVAILABLE,
                );
            }
        }
    }
    // The signed-in viewer's own slug opens the private `/profile` screen (source
    // `isSameProfileSlug` + `router.replace("/profile")`), so the public wall is
    // never rendered for the viewer themselves.
    if let Some(account) = session.account.as_ref()
        && is_own_profile_slug(&account.username, &username)
    {
        return redirect_to_own_profile();
    }

    let mut anonymous_retry = false;
    loop {
        match read_public(&profile, &username, token.as_deref()).await {
            PublicRead::Loaded { profile, posts } => {
                return respond_public(&session, &state, page_locale, username, profile, posts);
            }
            PublicRead::NotFound => {
                return respond_error(
                    &session,
                    &state,
                    page_locale,
                    ErrorKind::ProfileNotFound,
                    StatusCode::NOT_FOUND,
                );
            }
            PublicRead::Unauthenticated if token.is_some() && !anonymous_retry => {
                anonymous_retry = true;
                if let Some(id) = session_id.take() {
                    state.sessions.remove_session(&id);
                }
                let Ok(anonymous) = page_session(&state, &headers).await else {
                    return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                };
                session = anonymous;
                token = None;
            }
            PublicRead::Unauthenticated | PublicRead::Unavailable => {
                return respond_error(
                    &session,
                    &state,
                    page_locale,
                    ErrorKind::Unavailable,
                    StatusCode::SERVICE_UNAVAILABLE,
                );
            }
        }
    }
}

/// GET `/profile/{username}` with the shell's per-IP fixed-window limit.
///
/// Each public profile read costs two upstream calls, so a scraping burst is
/// bounded here before any session or upstream work. A missing `ConnectInfo`
/// (in-process tests) counts as the loopback peer.
pub async fn show_public_limited(
    State(state): State<ShellState>,
    headers: HeaderMap,
    Path(username): Path<String>,
    request: Request,
) -> Response {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |info| info.0.ip());
    let client = flora_shell::headers::client_ip(&headers, peer);
    if !state.profile_rate.allow(client) {
        let page_locale = locale(&headers);
        // Render the 429 with anonymous chrome: a rejected burst must not trigger
        // any session resolution, `auth.me` or unread upstream calls.
        let anonymous = crate::routes::PageSession {
            account: None,
            csrf_cookie: None,
            signed_in: false,
        };
        let mut response = respond_error(
            &anonymous,
            &state,
            page_locale,
            ErrorKind::Unavailable,
            StatusCode::TOO_MANY_REQUESTS,
        );
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        return response;
    }
    show_public(State(state), headers, Path(username)).await
}

/// GET `/profile`: the signed-in viewer's own profile and wall.
pub async fn show_own(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    let Some(profile_upstream) = state.profile.clone() else {
        return not_found();
    };
    let Ok(session) = page_session(&state, &headers).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !session.signed_in {
        return redirect_to_login();
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return redirect_to_login();
    };
    let page_locale = locale(&headers);
    let token = match session_guard::access_token(&state, &session_id).await {
        AccessTokenOutcome::Token(token) => token,
        AccessTokenOutcome::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            return redirect_to_login();
        }
        AccessTokenOutcome::Unavailable => {
            return respond_error(
                &session,
                &state,
                page_locale,
                ErrorKind::Unavailable,
                StatusCode::SERVICE_UNAVAILABLE,
            );
        }
    };
    let Some(auth) = state.auth.clone() else {
        return respond_error(
            &session,
            &state,
            page_locale,
            ErrorKind::Unavailable,
            StatusCode::SERVICE_UNAVAILABLE,
        );
    };
    let viewer = match auth.me(&token).await {
        Ok(ViewerOutcome::Viewer(me)) => *me,
        Ok(ViewerOutcome::Unauthenticated) => {
            state.sessions.remove_session(&session_id);
            return redirect_to_login();
        }
        Ok(ViewerOutcome::Unavailable) | Err(_) => {
            return respond_error(
                &session,
                &state,
                page_locale,
                ErrorKind::Unavailable,
                StatusCode::SERVICE_UNAVAILABLE,
            );
        }
    };
    if !viewer.account_blocked && viewer.display_name.trim().is_empty() {
        let display_name = viewer.display_name.clone();
        let username = viewer.username.clone();
        return render_profile_setup_page(
            &state,
            &session,
            &session_id,
            page_locale,
            identity_from_me(viewer),
            display_name,
            username,
            None,
            StatusCode::OK,
            None,
        );
    }
    let posts = match profile_upstream
        .posts(
            &viewer.username,
            0,
            PROFILE_POSTS_TAKE_DEFAULT,
            Some(&token),
        )
        .await
    {
        Ok(ProfileOutcome::Loaded(posts)) => posts,
        // A profile without a wall page is an empty wall, not a profile miss.
        Ok(ProfileOutcome::NotFound) => Vec::new(),
        Ok(ProfileOutcome::Unauthenticated) => {
            state.sessions.remove_session(&session_id);
            return redirect_to_login();
        }
        Ok(ProfileOutcome::Unavailable) | Err(_) => {
            return respond_error(
                &session,
                &state,
                page_locale,
                ErrorKind::Unavailable,
                StatusCode::SERVICE_UNAVAILABLE,
            );
        }
    };
    let data = page_data(&session, &state, Route::ProfileOwn, page_locale);
    let now = crate::feed_page::current_unix_seconds();
    let posts = posts
        .into_iter()
        .map(|post| profile_post_from_dto(post, now))
        .collect();
    let Ok(content) = content::resolve_profile_own(&data, identity_from_me(viewer), posts) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    respond_content(&data, content, &session, &state, StatusCode::OK)
}

/// Form id of the profile completion form.
pub const PROFILE_SETUP_FORM_ID: &str = "profile-setup";
/// Route scope bound into the profile completion form token.
pub const PROFILE_SETUP_ROUTE_SCOPE: &str = "profile-setup";
/// Same-origin action of the profile completion form.
pub const PROFILE_SETUP_ACTION: &str = "/profile";
/// Where a completed profile setup lands.
pub const PROFILE_SETUP_SUCCESS_LOCATION: &str = "/feed";

const PROFILE_SETUP_RATE_LIMIT_ACTION: &str = "profile-setup";
const PROFILE_SETUP_SUCCESS_DIGEST: &str = "profile-setup:redirect:/feed";
const PROFILE_SETUP_LOGIN_DIGEST: &str = "profile-setup:redirect:/login";
const PROFILE_SETUP_REJECTED_DIGEST: &str = "profile-setup:rejected";
const PROFILE_SETUP_NAME_DIGEST: &str = "profile-setup:invalid:name";
const PROFILE_SETUP_NAME_LONG_DIGEST: &str = "profile-setup:invalid:name_length";
const PROFILE_SETUP_USERNAME_DIGEST: &str = "profile-setup:invalid:username";
const PROFILE_SETUP_UNAVAILABLE_DIGEST: &str = "profile-setup:unavailable";

/// POST `/profile`: completes the signed-in profile (display name + username).
///
/// The submission order matches `/settings`: same-origin → form rate limit →
/// token verify → request/timing verify → idempotency lookup → atomic consume →
/// upstream execute → store result.
pub async fn submit_own(
    State(state): State<ShellState>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let page_locale = locale(&headers);
    let Ok(session) = page_session(&state, &headers).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !session.signed_in {
        return redirect_to_login();
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return redirect_to_login();
    };
    if session
        .account
        .as_ref()
        .is_some_and(|account| account.account_blocked)
    {
        return redirect_to("/profile");
    }
    let now = flora_shell::service_jwt::unix_now();
    let (default_name, default_username) = session_values(&session);
    if !flora_shell::headers::is_same_origin_request(&state.policy, &headers) {
        return render_profile_setup_page(
            &state,
            &session,
            &session_id,
            page_locale,
            identity_from_session(&session),
            default_name,
            default_username,
            Some(ProfileSetupErrorKind::FormExpired),
            StatusCode::FORBIDDEN,
            None,
        );
    }
    let (Some(auth), Some(forms)) = (state.auth.clone(), state.forms.clone()) else {
        return respond_error(
            &session,
            &state,
            page_locale,
            ErrorKind::Unavailable,
            StatusCode::SERVICE_UNAVAILABLE,
        );
    };
    let ip = flora_shell::headers::client_ip(&headers, client.ip());
    match forms
        .check_rate(ip, PROFILE_SETUP_RATE_LIMIT_ACTION, now)
        .await
    {
        FormRateDecision::Allow => {}
        FormRateDecision::Limited {
            retry_after_seconds,
        } => {
            return render_profile_setup_page(
                &state,
                &session,
                &session_id,
                page_locale,
                identity_from_session(&session),
                default_name,
                default_username,
                Some(ProfileSetupErrorKind::RateLimited),
                StatusCode::TOO_MANY_REQUESTS,
                Some(retry_after_seconds),
            );
        }
        FormRateDecision::Unavailable => {
            return respond_error(
                &session,
                &state,
                page_locale,
                ErrorKind::Unavailable,
                StatusCode::SERVICE_UNAVAILABLE,
            );
        }
    }
    let raw_token = match submitted_field(&body, FORM_TOKEN_FIELD) {
        Ok(Some(token)) => token,
        Ok(None) => {
            return render_profile_setup_page(
                &state,
                &session,
                &session_id,
                page_locale,
                identity_from_session(&session),
                default_name,
                default_username,
                Some(ProfileSetupErrorKind::FormExpired),
                StatusCode::FORBIDDEN,
                None,
            );
        }
        Err(rejection) => {
            return render_profile_setup_page(
                &state,
                &session,
                &session_id,
                page_locale,
                identity_from_session(&session),
                default_name,
                default_username,
                Some(ProfileSetupErrorKind::FormExpired),
                rejection.status(),
                None,
            );
        }
    };
    let schema = setup_schema();
    let binding = setup_binding(&state, &schema, &session_id);
    let Ok(token) = verify_form_token(&state.keys, &raw_token, now, &binding) else {
        return render_profile_setup_page(
            &state,
            &session,
            &session_id,
            page_locale,
            identity_from_session(&session),
            default_name,
            default_username,
            Some(ProfileSetupErrorKind::FormExpired),
            StatusCode::FORBIDDEN,
            None,
        );
    };
    let fields = match verify_submission_request(&state.policy, &schema, &token, &headers, &body) {
        Ok(fields) => fields.fields,
        Err(rejection) => {
            return render_profile_setup_page(
                &state,
                &session,
                &session_id,
                page_locale,
                identity_from_session(&session),
                default_name,
                default_username,
                Some(ProfileSetupErrorKind::FormExpired),
                rejection.status(),
                None,
            );
        }
    };
    if verify_submission_timing(&token, now, state.policy.form_min_fill_seconds).is_err() {
        return render_profile_setup_page(
            &state,
            &session,
            &session_id,
            page_locale,
            identity_from_session(&session),
            default_name,
            default_username,
            Some(ProfileSetupErrorKind::FormExpired),
            StatusCode::FORBIDDEN,
            None,
        );
    }
    let admission = match forms.begin(&token, now).await {
        Ok(admission) => admission,
        Err(error) => {
            return render_profile_setup_page(
                &state,
                &session,
                &session_id,
                page_locale,
                identity_from_session(&session),
                default_name,
                default_username,
                Some(ProfileSetupErrorKind::Unavailable),
                error.status(),
                None,
            );
        }
    };
    let handle = match admission {
        FormAdmission::Proceed(handle) => handle,
        FormAdmission::Cached(record) => {
            return profile_setup_cached_response(
                &state,
                &session,
                &session_id,
                page_locale,
                record.status,
                &record.digest,
            );
        }
        FormAdmission::InFlight {
            retry_after_seconds,
        } => {
            return render_profile_setup_page(
                &state,
                &session,
                &session_id,
                page_locale,
                identity_from_session(&session),
                default_name,
                default_username,
                Some(ProfileSetupErrorKind::Unavailable),
                StatusCode::CONFLICT,
                Some(retry_after_seconds),
            );
        }
        FormAdmission::AfterWindow { policy } => {
            return render_profile_setup_page(
                &state,
                &session,
                &session_id,
                page_locale,
                identity_from_session(&session),
                default_name,
                default_username,
                Some(ProfileSetupErrorKind::FormExpired),
                policy.status(),
                None,
            );
        }
    };

    let display_name = fields
        .get("display_name")
        .map(|value| value.trim().to_string())
        .unwrap_or_default();
    let username = normalize_setup_username(
        fields
            .get("username")
            .map(String::as_str)
            .unwrap_or_default(),
    );
    if display_name.is_empty() {
        let _ = forms
            .complete(
                &handle,
                StatusCode::BAD_REQUEST.as_u16(),
                PROFILE_SETUP_NAME_DIGEST,
                now,
            )
            .await;
        return render_profile_setup_page(
            &state,
            &session,
            &session_id,
            page_locale,
            identity_from_session(&session),
            display_name,
            username,
            Some(ProfileSetupErrorKind::NameRequired),
            StatusCode::BAD_REQUEST,
            None,
        );
    }
    if display_name.chars().count() > 100 {
        let _ = forms
            .complete(
                &handle,
                StatusCode::BAD_REQUEST.as_u16(),
                PROFILE_SETUP_NAME_LONG_DIGEST,
                now,
            )
            .await;
        return render_profile_setup_page(
            &state,
            &session,
            &session_id,
            page_locale,
            identity_from_session(&session),
            display_name,
            username,
            Some(ProfileSetupErrorKind::NameTooLong),
            StatusCode::BAD_REQUEST,
            None,
        );
    }
    if !valid_setup_username(&username) {
        let _ = forms
            .complete(
                &handle,
                StatusCode::BAD_REQUEST.as_u16(),
                PROFILE_SETUP_USERNAME_DIGEST,
                now,
            )
            .await;
        return render_profile_setup_page(
            &state,
            &session,
            &session_id,
            page_locale,
            identity_from_session(&session),
            display_name,
            username,
            Some(ProfileSetupErrorKind::UsernameInvalid),
            StatusCode::BAD_REQUEST,
            None,
        );
    }
    let outcome = match access_token(&state, &session_id).await {
        AccessTokenOutcome::Token(token) => {
            let update = flora_shell::ProfileUpdate {
                display_name: &display_name,
                username: &username,
                status: None,
                birth_date: None,
            };
            auth.update_profile(&token, &update).await
        }
        AccessTokenOutcome::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            let _ = forms
                .complete(
                    &handle,
                    StatusCode::SEE_OTHER.as_u16(),
                    PROFILE_SETUP_LOGIN_DIGEST,
                    now,
                )
                .await;
            return redirect_to_login();
        }
        AccessTokenOutcome::Unavailable => {
            let _ = forms
                .complete(
                    &handle,
                    StatusCode::SERVICE_UNAVAILABLE.as_u16(),
                    PROFILE_SETUP_UNAVAILABLE_DIGEST,
                    now,
                )
                .await;
            return render_profile_setup_page(
                &state,
                &session,
                &session_id,
                page_locale,
                identity_from_session(&session),
                display_name,
                username,
                Some(ProfileSetupErrorKind::Unavailable),
                StatusCode::SERVICE_UNAVAILABLE,
                None,
            );
        }
    };
    match outcome {
        Ok(AccountOutcome::Done) => {
            let _ = forms
                .complete(
                    &handle,
                    StatusCode::SEE_OTHER.as_u16(),
                    PROFILE_SETUP_SUCCESS_DIGEST,
                    now,
                )
                .await;
            redirect_to(PROFILE_SETUP_SUCCESS_LOCATION)
        }
        Ok(AccountOutcome::Rejected) => {
            let _ = forms
                .complete(
                    &handle,
                    StatusCode::BAD_REQUEST.as_u16(),
                    PROFILE_SETUP_REJECTED_DIGEST,
                    now,
                )
                .await;
            render_profile_setup_page(
                &state,
                &session,
                &session_id,
                page_locale,
                identity_from_session(&session),
                display_name,
                username,
                Some(ProfileSetupErrorKind::UsernameTaken),
                StatusCode::BAD_REQUEST,
                None,
            )
        }
        Ok(AccountOutcome::Unauthenticated) => {
            state.sessions.remove_session(&session_id);
            let _ = forms
                .complete(
                    &handle,
                    StatusCode::SEE_OTHER.as_u16(),
                    PROFILE_SETUP_LOGIN_DIGEST,
                    now,
                )
                .await;
            redirect_to_login()
        }
        Ok(AccountOutcome::Unavailable) | Err(_) => {
            let _ = forms
                .complete(
                    &handle,
                    StatusCode::SERVICE_UNAVAILABLE.as_u16(),
                    PROFILE_SETUP_UNAVAILABLE_DIGEST,
                    now,
                )
                .await;
            render_profile_setup_page(
                &state,
                &session,
                &session_id,
                page_locale,
                identity_from_session(&session),
                display_name,
                username,
                Some(ProfileSetupErrorKind::Unavailable),
                StatusCode::SERVICE_UNAVAILABLE,
                None,
            )
        }
    }
}

fn setup_schema() -> FormSchema {
    FormSchema::new(
        PROFILE_SETUP_FORM_ID,
        PROFILE_SETUP_ROUTE_SCOPE,
        PROFILE_SETUP_ACTION,
        vec![
            FormFieldSpec::new("display_name", FormFieldKind::Text, true),
            FormFieldSpec::new("username", FormFieldKind::Text, true),
        ],
    )
}

fn setup_binding(state: &ShellState, schema: &FormSchema, session_id: &str) -> FormTokenBinding {
    FormTokenBinding {
        form_id: schema.form_id.clone(),
        route_scope: PROFILE_SETUP_ROUTE_SCOPE.to_string(),
        origin: state.policy.public_origin.clone(),
        session_id: Some(session_id.to_string()),
        account_id: None,
    }
}

fn normalize_setup_username(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('@')
        .trim()
        .to_ascii_lowercase()
}

pub(crate) fn valid_setup_username(username: &str) -> bool {
    (3..=50).contains(&username.len())
        && username
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        && !username.bytes().all(|byte| byte == b'_')
}

fn session_values(session: &PageSession) -> (String, String) {
    session
        .account
        .as_ref()
        .map(|account| (account.display_name.clone(), account.username.clone()))
        .unwrap_or_default()
}

fn identity_from_session(session: &PageSession) -> ProfileIdentity {
    let account = session.account.as_ref();
    ProfileIdentity {
        user_uuid: account
            .map(|state| state.user_uuid.clone())
            .unwrap_or_default(),
        username: account
            .map(|state| state.username.clone())
            .unwrap_or_default(),
        display_name: account
            .map(|state| state.display_name.clone())
            .unwrap_or_default(),
        status: account
            .map(|state| state.status.clone())
            .unwrap_or_default(),
        avatar_uuid: account.and_then(|state| state.avatar_uuid.clone()),
        followers_count: 0,
        following_count: 0,
        is_following: false,
        can_message: false,
        is_online: false,
        account_blocked: account.is_some_and(|state| state.account_blocked),
    }
}

#[allow(clippy::too_many_arguments)]
fn render_profile_setup_page(
    state: &ShellState,
    session: &PageSession,
    session_id: &str,
    page_locale: Locale,
    viewer: ProfileIdentity,
    display_name: String,
    username: String,
    error: Option<ProfileSetupErrorKind>,
    status: StatusCode,
    retry_after_seconds: Option<u32>,
) -> Response {
    let csrf_token = session
        .account
        .as_ref()
        .map(|account| account.csrf_token.clone())
        .unwrap_or_default();
    let now = flora_shell::service_jwt::unix_now();
    let schema = setup_schema();
    let Ok((form_token, _)) = issue_form_token(
        &state.keys,
        &FormTokenRequest {
            binding: setup_binding(state, &schema, session_id),
            ttl_seconds: state.policy.form_token_ttl_seconds,
        },
        now,
    ) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let data = page_data(session, state, Route::ProfileOwn, page_locale);
    let Ok(content) = content::resolve_profile_setup(
        &data,
        viewer,
        ProfileSetupRender {
            csrf_token,
            display_name,
            username,
            error,
            form_id: schema.form_id,
            form_token,
        },
    ) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let mut response = respond_content(&data, content, session, state, status);
    if let Some(retry) = retry_after_seconds
        && let Ok(value) = HeaderValue::from_str(&retry.to_string())
    {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
}

fn profile_setup_cached_response(
    state: &ShellState,
    session: &PageSession,
    session_id: &str,
    page_locale: Locale,
    status: u16,
    digest: &str,
) -> Response {
    let (name, username) = session_values(session);
    let viewer = identity_from_session(session);
    let render = |error: ProfileSetupErrorKind, status: StatusCode| {
        render_profile_setup_page(
            state,
            session,
            session_id,
            page_locale,
            viewer.clone(),
            name.clone(),
            username.clone(),
            Some(error),
            status,
            None,
        )
    };
    match (status, digest) {
        (303, PROFILE_SETUP_SUCCESS_DIGEST) => redirect_to(PROFILE_SETUP_SUCCESS_LOCATION),
        (303, PROFILE_SETUP_LOGIN_DIGEST) => redirect_to_login(),
        (400, PROFILE_SETUP_NAME_DIGEST) => {
            render(ProfileSetupErrorKind::NameRequired, StatusCode::BAD_REQUEST)
        }
        (400, PROFILE_SETUP_NAME_LONG_DIGEST) => {
            render(ProfileSetupErrorKind::NameTooLong, StatusCode::BAD_REQUEST)
        }
        (400, PROFILE_SETUP_USERNAME_DIGEST) => render(
            ProfileSetupErrorKind::UsernameInvalid,
            StatusCode::BAD_REQUEST,
        ),
        (400, PROFILE_SETUP_REJECTED_DIGEST) => render(
            ProfileSetupErrorKind::UsernameTaken,
            StatusCode::BAD_REQUEST,
        ),
        (503, PROFILE_SETUP_UNAVAILABLE_DIGEST) => render(
            ProfileSetupErrorKind::Unavailable,
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        _ => redirect_to_login(),
    }
}

fn redirect_to(location: &'static str) -> Response {
    let mut response = StatusCode::SEE_OTHER.into_response();
    let headers = response.headers_mut();
    headers.insert(header::LOCATION, HeaderValue::from_static(location));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::VARY, HeaderValue::from_static("Cookie"));
    response
}

/// One public profile read: the header and the first wall page.
enum PublicRead {
    /// Header and wall parsed from the closed contracts.
    Loaded {
        profile: PublicProfileDto,
        posts: Vec<ProfilePostDto>,
    },
    /// The username is absent.
    NotFound,
    /// The optional token was rejected.
    Unauthenticated,
    /// A transport, status or contract fault.
    Unavailable,
}

async fn read_public(
    profile: &Arc<dyn ProfileUpstream>,
    username: &str,
    token: Option<&str>,
) -> PublicRead {
    match profile.profile(username, token).await {
        Ok(ProfileOutcome::Loaded(header)) => {
            match profile
                .posts(username, 0, PROFILE_POSTS_TAKE_DEFAULT, token)
                .await
            {
                Ok(ProfileOutcome::Loaded(posts)) => PublicRead::Loaded {
                    profile: header,
                    posts,
                },
                Ok(ProfileOutcome::NotFound) => PublicRead::Loaded {
                    profile: header,
                    posts: Vec::new(),
                },
                Ok(ProfileOutcome::Unauthenticated) => PublicRead::Unauthenticated,
                Ok(ProfileOutcome::Unavailable) | Err(_) => PublicRead::Unavailable,
            }
        }
        Ok(ProfileOutcome::NotFound) => PublicRead::NotFound,
        Ok(ProfileOutcome::Unauthenticated) => PublicRead::Unauthenticated,
        Ok(ProfileOutcome::Unavailable) | Err(_) => PublicRead::Unavailable,
    }
}

fn respond_public(
    session: &PageSession,
    state: &ShellState,
    page_locale: Locale,
    username: String,
    profile: PublicProfileDto,
    posts: Vec<ProfilePostDto>,
) -> Response {
    let data = page_data(session, state, Route::Profile { username }, page_locale);
    let now = crate::feed_page::current_unix_seconds();
    let posts = posts
        .into_iter()
        .map(|post| profile_post_from_dto(post, now))
        .collect();
    let Ok(content) = content::resolve_profile_public(&data, identity_from_public(profile), posts)
    else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    respond_content(&data, content, session, state, StatusCode::OK)
}

fn respond_error(
    session: &PageSession,
    state: &ShellState,
    page_locale: Locale,
    kind: ErrorKind,
    status: StatusCode,
) -> Response {
    let data = page_data(session, state, Route::Error { kind }, page_locale);
    respond(data, session, state, status)
}

fn identity_from_public(profile: PublicProfileDto) -> ProfileIdentity {
    ProfileIdentity {
        user_uuid: profile.user_uuid,
        username: profile.username,
        display_name: profile.display_name,
        status: profile.status,
        avatar_uuid: profile.avatar_uuid,
        followers_count: profile.followers_count,
        following_count: profile.following_count,
        is_following: profile.is_following_by_me,
        can_message: profile.can_message_by_me,
        is_online: profile.is_online,
        account_blocked: profile.account_blocked,
    }
}

fn identity_from_me(me: MeResponse) -> ProfileIdentity {
    ProfileIdentity {
        user_uuid: me.user_uuid,
        username: me.username,
        display_name: me.display_name,
        status: me.status,
        avatar_uuid: me.avatar_uuid,
        followers_count: u64::try_from(me.followers_count).unwrap_or(0),
        following_count: u64::try_from(me.following_count).unwrap_or(0),
        is_following: false,
        can_message: false,
        is_online: false,
        account_blocked: me.account_blocked,
    }
}

/// Redirects the signed-in viewer's own profile slug to `/profile` without
/// caching the verdict.
fn redirect_to_own_profile() -> Response {
    let mut response = StatusCode::SEE_OTHER.into_response();
    let headers = response.headers_mut();
    headers.insert(header::LOCATION, HeaderValue::from_static("/profile"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::VARY, HeaderValue::from_static("Cookie"));
    response
}

/// Source `isSameProfileSlug`: trim and drop leading `@`, compare
/// case-insensitively.
fn is_own_profile_slug(viewer: &str, slug: &str) -> bool {
    let left = viewer.trim().trim_start_matches('@');
    let right = slug.trim().trim_start_matches('@');
    !left.is_empty() && !right.is_empty() && left.to_lowercase() == right.to_lowercase()
}

fn profile_post_from_dto(post: ProfilePostDto, now: i64) -> social_web_view::content::ProfilePost {
    content::profile_post_card(profile_post_source(post, now))
}

fn profile_post_source(post: ProfilePostDto, now: i64) -> ProfilePostSource {
    let time_label = crate::feed_page::relative_time_label(&post.created_at, now);
    ProfilePostSource {
        post_uuid: post.post_uuid,
        content: post.content,
        created_at: post.created_at,
        time_label,
        image_uuids: post.image_uuids,
        video: post.video.map(profile_video_from_dto),
        likes_count: post.likes_count,
        comments_count: post.comments_count,
        reposts_count: post.reposts_count,
        views_count: post.views_count,
        liked: post.liked,
        reposted: post.reposted,
    }
}

fn profile_video_from_dto(video: PostVideoDto) -> PostVideo {
    PostVideo {
        video_uuid: video.video_uuid,
        state: match video.status {
            PostVideoStatus::Processing => PostVideoState::Processing,
            PostVideoStatus::Ready => PostVideoState::Ready,
            PostVideoStatus::Failed => PostVideoState::Failed,
        },
        width: video.width,
        height: video.height,
        duration_ms: video.duration_ms,
    }
}

fn not_found() -> Response {
    let mut response = StatusCode::NOT_FOUND.into_response();
    if let Ok(value) = HeaderValue::from_str(ERROR_CACHE_CONTROL) {
        response.headers_mut().insert(header::CACHE_CONTROL, value);
    }
    response
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use ed25519_dalek::SigningKey;
    use flora_client_api_contracts::{LoginRequest, PostVideoDto, RefreshRequest};
    use flora_shell::auth_upstream::{AuthUpstream, AuthUpstreamError};
    use flora_shell::epoch_check::BoxFuture;
    use flora_shell::profile_upstream::ProfileUpstreamError;
    use flora_shell::session_guard::session_is_live;
    use flora_shell::{
        MemorySessions, ReqwestEpochUpstream, SessionTokens, ShellPolicy, UpstreamKeyRing,
        service_jwt::unix_now,
    };

    use super::*;

    const SESSION: &str = "__Host-flora_refresh=session-1";
    const USERNAME: &str = "anna_moroz";

    #[derive(Clone)]
    enum StubProfile {
        Loaded,
        NotFound,
        Unauthenticated,
        Unavailable,
        Error,
    }

    struct StubProfileUpstream {
        profile: StubProfile,
        posts: StubProfile,
        seen: Arc<Mutex<Vec<(String, Option<String>, String)>>>,
    }

    impl ProfileUpstream for StubProfileUpstream {
        fn profile<'a>(
            &'a self,
            username: &'a str,
            access_token: Option<&'a str>,
        ) -> BoxFuture<'a, Result<ProfileOutcome<PublicProfileDto>, ProfileUpstreamError>> {
            let header = match (&self.profile, access_token) {
                // Without a token the public route stays readable even when the
                // tokenized stub rejects the caller.
                (StubProfile::Unauthenticated, None) => StubProfile::Loaded,
                (other, _) => other.clone(),
            };
            Box::pin(async move {
                self.seen.lock().expect("seen").push((
                    "profile".to_string(),
                    access_token.map(str::to_string),
                    username.to_string(),
                ));
                match header {
                    StubProfile::Loaded => Ok(ProfileOutcome::Loaded(public_profile())),
                    StubProfile::NotFound => Ok(ProfileOutcome::NotFound),
                    StubProfile::Unauthenticated => Ok(ProfileOutcome::Unauthenticated),
                    StubProfile::Unavailable => Ok(ProfileOutcome::Unavailable),
                    StubProfile::Error => Err(ProfileUpstreamError::Client),
                }
            })
        }

        fn posts<'a>(
            &'a self,
            username: &'a str,
            skip: u32,
            take: u16,
            access_token: Option<&'a str>,
        ) -> BoxFuture<'a, Result<ProfileOutcome<Vec<ProfilePostDto>>, ProfileUpstreamError>>
        {
            let posts = self.posts.clone();
            Box::pin(async move {
                self.seen.lock().expect("seen").push((
                    format!("posts:{skip}:{take}"),
                    access_token.map(str::to_string),
                    username.to_string(),
                ));
                match posts {
                    StubProfile::Loaded => Ok(ProfileOutcome::Loaded(vec![profile_post()])),
                    StubProfile::NotFound => Ok(ProfileOutcome::NotFound),
                    StubProfile::Unauthenticated => Ok(ProfileOutcome::Unauthenticated),
                    StubProfile::Unavailable => Ok(ProfileOutcome::Unavailable),
                    StubProfile::Error => Err(ProfileUpstreamError::Client),
                }
            })
        }
    }

    struct StubAuth {
        me: Option<ViewerOutcome>,
        update: AccountOutcome,
        updates: Mutex<Vec<String>>,
    }

    impl AuthUpstream for StubAuth {
        fn login<'a>(
            &'a self,
            _request: &'a LoginRequest,
        ) -> BoxFuture<'a, Result<flora_shell::LoginOutcome, AuthUpstreamError>> {
            Box::pin(async { Ok(flora_shell::LoginOutcome::Unavailable) })
        }

        fn refresh<'a>(
            &'a self,
            _request: &'a RefreshRequest,
        ) -> BoxFuture<'a, Result<flora_shell::RefreshOutcome, AuthUpstreamError>> {
            Box::pin(async { Ok(flora_shell::RefreshOutcome::Unavailable) })
        }

        fn logout<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<(), AuthUpstreamError>> {
            Box::pin(async { Ok(()) })
        }

        fn me<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<ViewerOutcome, AuthUpstreamError>> {
            let outcome = self.me.clone();
            Box::pin(async move { Ok(outcome.unwrap_or(ViewerOutcome::Unavailable)) })
        }

        fn update_profile<'a>(
            &'a self,
            _access_token: &'a str,
            update: &'a flora_shell::ProfileUpdate<'a>,
        ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
            self.updates
                .lock()
                .expect("updates")
                .push(format!("{}:{}", update.display_name, update.username));
            let outcome = self.update;
            Box::pin(async move { Ok(outcome) })
        }
    }

    fn stub_auth(me: Option<ViewerOutcome>, update: AccountOutcome) -> StubAuth {
        StubAuth {
            me,
            update,
            updates: Mutex::new(Vec::new()),
        }
    }

    fn public_profile() -> PublicProfileDto {
        PublicProfileDto {
            user_uuid: "0191a000-0000-7000-8000-0000000000a1".to_string(),
            username: USERNAME.to_string(),
            display_name: "Anna Moroz".to_string(),
            status: "Writing about grids".to_string(),
            avatar_uuid: Some("0191a000-0000-7000-8000-0000000000b1".to_string()),
            followers_count: 42,
            following_count: 7,
            is_following_by_me: true,
            can_message_by_me: true,
            is_online: true,
            last_seen_at: Some("2026-11-17T09:00:00Z".to_string()),
            account_blocked: false,
        }
    }

    fn viewer() -> MeResponse {
        MeResponse {
            account_blocked: false,
            account_blocked_until: None,
            avatar_uuid: Some("0191a000-0000-7000-8000-0000000000b1".to_string()),
            birth_date: None,
            display_name: "Anna Moroz".to_string(),
            email: String::new(),
            followers_count: 42,
            following_count: 7,
            gender: None,
            phone: String::new(),
            status: "Writing about grids".to_string(),
            user_uuid: "0191a000-0000-7000-8000-0000000000a1".to_string(),
            username: USERNAME.to_string(),
        }
    }

    fn profile_post() -> ProfilePostDto {
        ProfilePostDto {
            post_uuid: "0191a000-0000-7000-8000-000000000001".to_string(),
            content: "First wall post".to_string(),
            created_at: "2026-11-17T09:00:00Z".to_string(),
            image_uuids: Vec::new(),
            video: None,
            comments_count: 2,
            likes_count: 5,
            reposts_count: 1,
            views_count: 40,
            liked: true,
            reposted: false,
            has_commented: false,
        }
    }

    fn base_state() -> ShellState {
        let sessions = Arc::new(MemorySessions::new());
        sessions.insert_with_id(
            "session-1",
            SessionTokens {
                access_token: "access-1".to_string(),
                refresh_token: "refresh-1".to_string(),
                expires_at: unix_now() + 600,
            },
        );
        ShellState::new(
            ShellPolicy::social(),
            sessions,
            Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base")),
            Arc::new(
                UpstreamKeyRing::new("kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
            ),
        )
    }

    fn state_with(
        profile: StubProfile,
        posts: StubProfile,
    ) -> (
        ShellState,
        Arc<Mutex<Vec<(String, Option<String>, String)>>>,
    ) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let upstream = Arc::new(StubProfileUpstream {
            profile,
            posts,
            seen: Arc::clone(&seen),
        });
        let state = base_state()
            .with_profile(upstream)
            .with_auth(Arc::new(stub_auth(
                Some(ViewerOutcome::Viewer(Box::new(viewer()))),
                AccountOutcome::Done,
            )));
        (state, seen)
    }

    fn headers(cookie: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(cookie) = cookie {
            headers.insert(
                header::COOKIE,
                HeaderValue::from_str(cookie).expect("cookie"),
            );
        }
        headers
    }

    fn header_value(response: &Response, name: header::HeaderName) -> Option<&str> {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
    }

    async fn body_text(response: Response) -> String {
        let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .expect("body");
        String::from_utf8(body.to_vec()).expect("utf8")
    }

    #[tokio::test]
    async fn a_profile_read_is_rate_limited_per_client_ip() {
        let (mut state, seen) = state_with(StubProfile::Loaded, StubProfile::Loaded);
        state.profile_rate = Arc::new(flora_shell::epoch_check::RateLimiter::new(1));
        let request = || {
            axum::http::Request::builder()
                .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 4000))))
                .body(axum::body::Body::empty())
                .expect("request")
        };
        let first = show_public_limited(
            State(state.clone()),
            headers(None),
            Path(USERNAME.to_string()),
            request(),
        )
        .await;
        assert_eq!(first.status(), StatusCode::OK);
        let upstream_after_first = seen.lock().expect("seen").len();
        let second = show_public_limited(
            State(state),
            headers(None),
            Path(USERNAME.to_string()),
            request(),
        )
        .await;
        assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(header_value(&second, header::RETRY_AFTER), Some("60"));
        assert_eq!(
            seen.lock().expect("seen").len(),
            upstream_after_first,
            "a rate-limited profile read must not call upstream"
        );
    }

    #[tokio::test]
    async fn a_public_profile_renders_real_avatars_counters_posts_and_is_indexable() {
        let (state, seen) = state_with(StubProfile::Loaded, StubProfile::Loaded);
        let response = show_public(State(state), headers(None), Path(USERNAME.to_string())).await;
        assert_eq!(response.status(), StatusCode::OK);
        let html = body_text(response).await;
        assert!(
            html.contains("<title>Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}Anna Moroz</title>")
        );
        assert!(html.contains("href=\"https://social.flora-s.net/profile/anna_moroz\""));
        assert!(html.contains("content=\"index,follow\""));
        assert!(html.contains("Writing about grids"));
        assert!(html.contains("@anna_moroz"));
        assert!(
            html.contains("src=\"/api/auth/avatar/0191a000-0000-7000-8000-0000000000b1?fmt=png\"")
        );
        assert!(html.contains("flora-profile__online-badge--visible"));
        assert!(html.contains("42"));
        assert!(html.contains("7"));
        assert!(html.contains("First wall post"));
        assert!(html.contains("flora-profile-post__action--liked"));
        assert!(html.contains("flora-profile__action"));
        assert!(html.contains("Отписаться") || html.contains("Unfollow"));
        assert!(!html.contains(" style=\""));
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].0, "profile");
        assert_eq!(seen[0].1, None);
        assert_eq!(seen[0].2, USERNAME);
        assert_eq!(seen[1].0, "posts:0:20");
        assert_eq!(seen[1].1, None);
    }

    #[tokio::test]
    async fn a_signed_in_public_profile_uses_the_bearer_token_and_personalizes_actions() {
        let (state, seen) = state_with(StubProfile::Loaded, StubProfile::Loaded);
        let response = show_public(
            State(state),
            headers(Some(SESSION)),
            Path("other_user".to_string()),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let html = body_text(response).await;
        assert!(html.contains("Отписаться") || html.contains("Unfollow"));
        assert!(html.contains("flora-profile__online-badge--visible"));
        assert!(html.contains("data-flora-follow=\"anna_moroz\""));
        assert!(html.contains("data-flora-csrf=\""));
        assert!(html.contains("data-flora-label-follow="));
        assert!(html.contains("data-flora-label-unfollow="));
        let seen = seen.lock().expect("seen");
        assert_eq!(seen[0].1.as_deref(), Some("access-1"));
        assert_eq!(seen[1].1.as_deref(), Some("access-1"));
    }

    #[tokio::test]
    async fn the_signed_in_viewers_own_profile_slug_redirects_to_the_own_profile() {
        let (state, seen) = state_with(StubProfile::Loaded, StubProfile::Loaded);
        for slug in [USERNAME, "Anna_Moroz", "@anna_moroz"] {
            let response = show_public(
                State(state.clone()),
                headers(Some(SESSION)),
                Path(slug.to_string()),
            )
            .await;
            assert_eq!(response.status(), StatusCode::SEE_OTHER, "{slug}");
            assert_eq!(header_value(&response, header::LOCATION), Some("/profile"));
            assert_eq!(
                header_value(&response, header::CACHE_CONTROL),
                Some("no-store")
            );
        }
        assert!(
            seen.lock().expect("seen").is_empty(),
            "the own slug redirects before any upstream profile read"
        );
    }

    #[tokio::test]
    async fn an_unknown_profile_is_a_localized_404() {
        let (state, _seen) = state_with(StubProfile::NotFound, StubProfile::Loaded);
        let response = show_public(State(state), headers(None), Path("nobody".to_string())).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("no-store")
        );
        let html = body_text(response).await;
        assert!(html.contains("Profile not found"));
        assert!(html.contains("noindex,nofollow"));
    }

    #[tokio::test]
    async fn an_unavailable_public_profile_renders_the_retry_page_and_keeps_the_session() {
        for (profile, posts) in [
            (StubProfile::Unavailable, StubProfile::Loaded),
            (StubProfile::Error, StubProfile::Loaded),
            (StubProfile::Loaded, StubProfile::Unavailable),
            (StubProfile::Loaded, StubProfile::Error),
        ] {
            let (state, _seen) = state_with(profile, posts);
            let response = show_public(
                State(state.clone()),
                headers(Some(SESSION)),
                Path("other_user".to_string()),
            )
            .await;
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(
                header_value(&response, header::CACHE_CONTROL),
                Some("no-store")
            );
            let html = body_text(response).await;
            assert!(html.contains("Service temporarily unavailable"));
            assert!(session_is_live(&state, "session-1"));
        }
    }

    #[tokio::test]
    async fn a_rejected_token_drops_the_session_and_renders_the_profile_anonymously() {
        let (state, seen) = state_with(StubProfile::Unauthenticated, StubProfile::Loaded);
        let response = show_public(
            State(state.clone()),
            headers(Some(SESSION)),
            Path("other_user".to_string()),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(!session_is_live(&state, "session-1"));
        let html = body_text(response).await;
        assert!(html.contains("Anna Moroz"));
        let seen = seen.lock().expect("seen");
        assert_eq!(
            seen.len(),
            3,
            "one rejected authenticated profile read, then an anonymous header and posts read"
        );
        assert_eq!(seen[0].0, "profile");
        assert_eq!(seen[0].1.as_deref(), Some("access-1"));
        assert_eq!(seen[1].0, "profile");
        assert_eq!(seen[1].1, None);
        assert_eq!(seen[2].0, "posts:0:20");
        assert_eq!(seen[2].1, None);
    }

    #[tokio::test]
    async fn an_unconfigured_profile_upstream_unmounts_the_route() {
        let state = base_state();
        let response = show_public(State(state), headers(None), Path(USERNAME.to_string())).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("no-store")
        );
    }

    #[tokio::test]
    async fn the_own_profile_requires_a_session_and_renders_the_viewer_wall() {
        let (state, seen) = state_with(StubProfile::Loaded, StubProfile::Loaded);
        let response = show_own(State(state.clone()), headers(None)).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/login"));

        let response = show_own(State(state), headers(Some(SESSION))).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("private, no-store")
        );
        let html = body_text(response).await;
        assert!(
            html.contains("<title>Flora\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}Profile</title>")
        );
        assert!(html.contains("noindex,nofollow"));
        assert!(!html.contains("<link rel=\"canonical\""));
        assert!(html.contains("Anna Moroz"));
        assert!(html.contains("First wall post"));
        assert!(html.contains("href=\"/profile/anna_moroz\""));
        assert!(html.contains("flora-profile-post__more"));
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, "posts:0:20");
        assert_eq!(seen[0].1.as_deref(), Some("access-1"));
        assert_eq!(seen[0].2, USERNAME);
    }

    #[tokio::test]
    async fn a_profile_post_keeps_media_time_and_views() {
        let now = 1_795_597_200;
        let source = profile_post_source(
            ProfilePostDto {
                post_uuid: "post-1".to_string(),
                content: String::new(),
                created_at: "2026-11-24T09:00:00Z".to_string(),
                image_uuids: vec!["img-1".to_string()],
                video: Some(PostVideoDto {
                    video_uuid: "vid-1".to_string(),
                    status: PostVideoStatus::Ready,
                    width: 640,
                    height: 360,
                    duration_ms: 1200,
                }),
                comments_count: 0,
                likes_count: 0,
                reposts_count: 0,
                views_count: 2,
                liked: false,
                reposted: false,
                has_commented: false,
            },
            now,
        );
        assert_eq!(source.time_label, "1 д");
        assert_eq!(source.image_uuids, vec!["img-1".to_string()]);
        assert_eq!(source.views_count, 2);
        let video = source.video.as_ref().expect("video");
        assert_eq!(video.video_uuid, "vid-1");
        assert_eq!(video.state, PostVideoState::Ready);
        assert_eq!(video.width, 640);
        assert_eq!(video.height, 360);
        assert_eq!(video.duration_ms, 1200);
    }

    #[tokio::test]
    async fn an_expired_own_profile_token_drops_the_session_and_redirects_to_login() {
        let (state, _seen) = state_with(StubProfile::Loaded, StubProfile::Unauthenticated);
        let response = show_own(State(state.clone()), headers(Some(SESSION))).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
        assert!(!session_is_live(&state, "session-1"));
    }

    #[tokio::test]
    async fn an_unavailable_viewer_renders_the_retry_page_for_the_own_profile() {
        let state = base_state()
            .with_profile(Arc::new(StubProfileUpstream {
                profile: StubProfile::Loaded,
                posts: StubProfile::Loaded,
                seen: Arc::new(Mutex::new(Vec::new())),
            }))
            .with_auth(Arc::new(stub_auth(None, AccountOutcome::Done)));
        let response = show_own(State(state.clone()), headers(Some(SESSION))).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let html = body_text(response).await;
        assert!(html.contains("Service temporarily unavailable"));
        assert!(session_is_live(&state, "session-1"));
    }

    const TEST_COOKIE: &str = "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-value";

    fn empty_viewer() -> MeResponse {
        let mut me = viewer();
        me.display_name.clear();
        me
    }

    type SeenCalls = Arc<Mutex<Vec<(String, Option<String>, String)>>>;

    fn stub_update_state(
        me: MeResponse,
        update: AccountOutcome,
    ) -> (ShellState, Arc<StubAuth>, SeenCalls) {
        let mut policy = ShellPolicy::social();
        policy.form_min_fill_seconds = 0;
        let sessions = Arc::new(MemorySessions::new());
        sessions.insert_with_id(
            "session-1",
            SessionTokens {
                access_token: "access-1".to_string(),
                refresh_token: "refresh-1".to_string(),
                expires_at: unix_now() + 600,
            },
        );
        let keys = Arc::new(
            UpstreamKeyRing::new("kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
        );
        let forms = flora_shell::memory_form_runtime(policy.form_rate_limit).expect("forms");
        let seen: SeenCalls = Arc::new(Mutex::new(Vec::new()));
        let profile = Arc::new(StubProfileUpstream {
            profile: StubProfile::Loaded,
            posts: StubProfile::Loaded,
            seen: Arc::clone(&seen),
        });
        let auth = Arc::new(stub_auth(Some(ViewerOutcome::Viewer(Box::new(me))), update));
        let state = ShellState::new(
            policy,
            sessions,
            Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base")),
            keys,
        )
        .with_profile(profile)
        .with_auth(auth.clone())
        .with_forms(forms);
        (state, auth, seen)
    }

    fn cookie_headers() -> HeaderMap {
        let mut map = headers(Some(TEST_COOKIE));
        map.insert(header::ACCEPT_LANGUAGE, HeaderValue::from_static("en"));
        map
    }

    fn post_headers() -> HeaderMap {
        let mut map = cookie_headers();
        map.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://social.flora-s.net"),
        );
        map.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/x-www-form-urlencoded"),
        );
        map
    }

    fn hidden_input(html: &str, name: &str) -> String {
        let marker = format!("name=\"{name}\"");
        let start = html
            .find(&marker)
            .unwrap_or_else(|| panic!("missing {name}"))
            + marker.len();
        let value = "value=\"";
        let start = html[start..]
            .find(value)
            .unwrap_or_else(|| panic!("missing value for {name}"))
            + start
            + value.len();
        let end = html[start..].find('"').expect("value end");
        html[start..start + end].to_string()
    }

    fn setup_form_body(html: &str, name: &str, username: &str) -> String {
        let start = html.find("action=\"/profile\"").expect("setup form action");
        let form = &html[start..];
        let token = hidden_input(form, "__flora_form_token");
        let csrf = hidden_input(form, "__flora_csrf");
        let encode = |value: &str| {
            value
                .replace('%', "%25")
                .replace(' ', "+")
                .replace('@', "%40")
                .replace('!', "%21")
        };
        [
            ("__flora_form_id", "profile-setup".to_string()),
            ("__flora_form_token", token),
            ("__flora_csrf", csrf),
            ("__flora_website", String::new()),
            ("display_name", encode(name)),
            ("username", encode(username)),
        ]
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&")
    }

    async fn submit(state: &ShellState, body: String, headers: &HeaderMap) -> Response {
        submit_own(
            State(state.clone()),
            ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 4000))),
            headers.clone(),
            Bytes::from(body),
        )
        .await
    }

    #[tokio::test]
    async fn an_empty_display_name_renders_the_profile_setup_form_without_reading_the_wall() {
        let (state, auth, seen) = stub_update_state(empty_viewer(), AccountOutcome::Done);
        let response = show_own(State(state), cookie_headers()).await;
        assert_eq!(response.status(), StatusCode::OK);
        let html = body_text(response).await;
        assert!(html.contains("flora-profile__setup"), "setup surface");
        assert!(
            !html.contains("data-profile-status-measure"),
            "no wall card"
        );
        assert!(html.contains("Complete your profile"));
        assert!(html.contains("action=\"/profile\""));
        assert!(html.contains("name=\"display_name\""));
        assert!(html.contains("name=\"username\""));
        assert!(html.contains("value=\"anna_moroz\""), "username prefilled");
        assert!(html.contains("name=\"__flora_form_token\""));
        assert!(html.contains("name=\"__flora_website\""));
        assert!(seen.lock().expect("seen").is_empty(), "no wall read");
        assert!(auth.updates.lock().expect("updates").is_empty());
    }

    #[tokio::test]
    async fn a_profile_setup_post_updates_the_profile_and_redirects_to_the_feed() {
        let (state, auth, _seen) = stub_update_state(empty_viewer(), AccountOutcome::Done);
        let page = show_own(State(state.clone()), cookie_headers()).await;
        assert_eq!(page.status(), StatusCode::OK);
        let html = body_text(page).await;
        let body = setup_form_body(&html, "  Anna Moroz  ", "@Anna_Moroz");
        let response = submit(&state, body.clone(), &post_headers()).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/feed"));
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("no-store")
        );
        assert_eq!(
            *auth.updates.lock().expect("updates"),
            vec!["Anna Moroz:anna_moroz".to_string()]
        );
        // A replay of the same consumed submission lands on the same redirect.
        let replay = submit(&state, body, &post_headers()).await;
        assert_eq!(replay.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&replay, header::LOCATION), Some("/feed"));
        assert_eq!(auth.updates.lock().expect("updates").len(), 1);
    }

    #[tokio::test]
    async fn a_profile_setup_post_validates_the_display_name_and_username() {
        let (state, auth, _seen) = stub_update_state(empty_viewer(), AccountOutcome::Done);
        let page = show_own(State(state.clone()), cookie_headers()).await;
        let html = body_text(page).await;
        let response = submit(
            &state,
            setup_form_body(&html, "   ", "anna_moroz"),
            &post_headers(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let html = body_text(response).await;
        assert!(html.contains("Enter a name"));
        let response = submit(
            &state,
            setup_form_body(&html, &"A".repeat(101), "anna_moroz"),
            &post_headers(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let html = body_text(response).await;
        assert!(html.contains("Display name: up to 100 characters"));
        let response = submit(
            &state,
            setup_form_body(&html, "Anna", "Bad!"),
            &post_headers(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let html = body_text(response).await;
        assert!(html.contains("lowercase latin letters, digits and _"));
        assert!(auth.updates.lock().expect("updates").is_empty());
    }

    #[tokio::test]
    async fn a_rejected_profile_update_shows_the_username_taken_error() {
        let (state, auth, _seen) = stub_update_state(empty_viewer(), AccountOutcome::Rejected);
        let page = show_own(State(state.clone()), cookie_headers()).await;
        let html = body_text(page).await;
        let response = submit(
            &state,
            setup_form_body(&html, "Anna", "taken_name"),
            &post_headers(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let html = body_text(response).await;
        assert!(html.contains("This username is taken or reserved."));
        assert_eq!(auth.updates.lock().expect("updates").len(), 1);
    }

    #[tokio::test]
    async fn an_unauthenticated_profile_update_drops_the_session_and_redirects_to_login() {
        let (state, _auth, _seen) =
            stub_update_state(empty_viewer(), AccountOutcome::Unauthenticated);
        let page = show_own(State(state.clone()), cookie_headers()).await;
        let html = body_text(page).await;
        let response = submit(
            &state,
            setup_form_body(&html, "Anna", "anna_moroz"),
            &post_headers(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
        assert!(!session_is_live(&state, "session-1"));
    }
}
