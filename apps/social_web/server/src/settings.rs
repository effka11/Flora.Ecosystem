#![forbid(unsafe_code)]
//! `/settings` SSR security page and its 2FA form actions.
//!
//! The page is SSR-only: the forms carry single-use tokens bound to the shell
//! session, and a successful enrolment carries a one-time TOTP secret, so the
//! document never enters a hydration payload. The shell stays the single
//! browser edge: the access token travels to `flora-api` through
//! [`flora_shell::AuthUpstream`], never from the browser.
//!
//! The submission order is the P0-D11 contract used by `/login` and the
//! composer: same-origin → form rate limit → token verify → request/timing
//! verify → idempotency lookup → atomic consume → upstream execute → store
//! result.

use std::net::SocketAddr;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_client_api_contracts::{
    DisableTwoFactorRequest, TwoFactorCodeRequest, TwoFactorPasswordRequest,
};
use flora_shell::auth_upstream::{SecurityOutcome, SecurityStatus};
use flora_shell::form_token::{
    FormAdmission, FormSubmissionHandle, FormTokenBinding, FormTokenRequest,
};
use flora_shell::no_js_form::{
    FORM_TOKEN_FIELD, FormFieldKind, FormFieldSpec, FormRejection, FormSchema, submitted_field,
    verify_submission_request, verify_submission_timing,
};
use flora_shell::render::{
    COOKIE_VARY, ERROR_CACHE_CONTROL, PRIVATE_CACHE_CONTROL, render_response_with_body,
};
use flora_shell::{
    AccessTokenOutcome, AccountOutcome, AuthUpstream, EmailChangeStartOutcome, FormFlowPort,
    FormRateDecision, ProfileUpdate, SetupOutcome, ShellState, access_token, issue_form_token,
    valid_account_email, valid_dev_hint, valid_flow_token, verify_form_token,
};
use social_web_view::content::{
    EmailChangeRender, EnrollmentRender, ErrorKind, PageData, Route, SETTINGS_HREF,
    SettingsErrorKind, SettingsFormRender, SettingsNotice, SettingsRender, SettingsSecurityStatus,
    Theme, resolve,
};
use social_web_view::hydration::HydrationAttributes;
use social_web_view::i18n::Locale;

use crate::profile_page::valid_setup_username;
use crate::routes::{
    PageSession, locale, page_data, page_session, redirect_to_login, respond, session_cookie,
};
use crate::view;

/// Same-origin action of the settings security forms.
pub const SETTINGS_ACTION: &str = SETTINGS_HREF;
/// Route scope bound into the settings form tokens.
pub const SETTINGS_ROUTE_SCOPE: &str = "settings";
/// Form id of the 2FA setup (password) form.
pub const SETTINGS_SETUP_FORM_ID: &str = "settings-2fa-setup";
/// Form id of the 2FA enable (TOTP code) form.
pub const SETTINGS_ENABLE_FORM_ID: &str = "settings-2fa-enable";
/// Form id of the 2FA disable (password + TOTP code) form.
pub const SETTINGS_DISABLE_FORM_ID: &str = "settings-2fa-disable";
/// Form id of the password change form.
pub const SETTINGS_PASSWORD_FORM_ID: &str = "settings-password";
/// Form id of the email change start form.
pub const SETTINGS_EMAIL_FORM_ID: &str = "settings-email";
/// Form id of the email change confirmation form.
pub const SETTINGS_EMAIL_CONFIRM_FORM_ID: &str = "settings-email-confirm";
/// Form id of the phone change form.
pub const SETTINGS_PHONE_FORM_ID: &str = "settings-phone";
/// Form id of the account deletion form.
pub const SETTINGS_DELETE_FORM_ID: &str = "settings-delete";
/// Form id of the account-tab profile edit form.
pub const SETTINGS_PROFILE_FORM_ID: &str = "settings-profile";
/// Hidden field carrying the opaque email-change token.
pub const SETTINGS_FLOW_FIELD: &str = "flow_token";

/// Rate-limit bucket shared by all settings submissions.
const SETTINGS_RATE_LIMIT_ACTION: &str = "settings";

const ENABLED_LOCATION: &str = "/settings?status=enabled";
const DISABLED_LOCATION: &str = "/settings?status=disabled";
const PASSWORD_LOCATION: &str = "/settings?status=password";
const EMAIL_LOCATION: &str = "/settings?status=email";
const PHONE_LOCATION: &str = "/settings?status=phone";
const PROFILE_LOCATION: &str = "/settings?status=profile";

const ENROLLMENT_DIGEST: &str = "settings:enrollment";
const ENABLED_DIGEST: &str = "settings:redirect:enabled";
const DISABLED_DIGEST: &str = "settings:redirect:disabled";
const PASSWORD_DONE_DIGEST: &str = "settings:redirect:password";
const EMAIL_DONE_DIGEST: &str = "settings:redirect:email";
const PHONE_DONE_DIGEST: &str = "settings:redirect:phone";
const LOGIN_DIGEST: &str = "settings:redirect:/login";
const REJECTED_DIGEST: &str = "settings:rejected";
const UNAVAILABLE_DIGEST: &str = "settings:unavailable";
const PASSWORD_REJECTED_DIGEST: &str = "settings:password:rejected";
const PASSWORD_WEAK_DIGEST: &str = "settings:password:weak";
const PASSWORD_MISMATCH_DIGEST: &str = "settings:password:mismatch";
const PASSWORD_UNAVAILABLE_DIGEST: &str = "settings:password:unavailable";
const EMAIL_REJECTED_DIGEST: &str = "settings:email:rejected";
const EMAIL_TAKEN_DIGEST: &str = "settings:email:taken";
const EMAIL_UNAVAILABLE_DIGEST: &str = "settings:email:unavailable";
const EMAIL_CONFIRM_STEP_PREFIX: &str = "settings:email:confirm:";
const EMAIL_CONFIRM_REJECTED_PREFIX: &str = "settings:email-confirm:rejected:";
const EMAIL_CONFIRM_UNAVAILABLE_PREFIX: &str = "settings:email-confirm:unavailable:";
const EMAIL_CONFIRM_INVALID_DIGEST: &str = "settings:email-confirm:invalid";
const PHONE_REJECTED_DIGEST: &str = "settings:phone:rejected";
const PHONE_UNAVAILABLE_DIGEST: &str = "settings:phone:unavailable";
const DELETE_REJECTED_DIGEST: &str = "settings:delete:rejected";
const DELETE_UNAVAILABLE_DIGEST: &str = "settings:delete:unavailable";
const PROFILE_DONE_DIGEST: &str = "settings:redirect:profile";
const PROFILE_REJECTED_DIGEST: &str = "settings:profile:rejected";
const PROFILE_UNAVAILABLE_DIGEST: &str = "settings:profile:unavailable";

/// Declared security forms; the token binding selects which one a submission
/// carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsFormKind {
    Setup,
    Enable,
    Disable,
    Password,
    Email,
    EmailConfirm,
    Phone,
    Delete,
    Profile,
}

impl SettingsFormKind {
    const ALL: [Self; 9] = [
        Self::Setup,
        Self::Enable,
        Self::Disable,
        Self::Password,
        Self::Email,
        Self::EmailConfirm,
        Self::Phone,
        Self::Delete,
        Self::Profile,
    ];

    const fn form_id(self) -> &'static str {
        match self {
            Self::Setup => SETTINGS_SETUP_FORM_ID,
            Self::Enable => SETTINGS_ENABLE_FORM_ID,
            Self::Disable => SETTINGS_DISABLE_FORM_ID,
            Self::Password => SETTINGS_PASSWORD_FORM_ID,
            Self::Email => SETTINGS_EMAIL_FORM_ID,
            Self::EmailConfirm => SETTINGS_EMAIL_CONFIRM_FORM_ID,
            Self::Phone => SETTINGS_PHONE_FORM_ID,
            Self::Delete => SETTINGS_DELETE_FORM_ID,
            Self::Profile => SETTINGS_PROFILE_FORM_ID,
        }
    }

    const fn is_account_form(self) -> bool {
        matches!(
            self,
            Self::Password
                | Self::Email
                | Self::EmailConfirm
                | Self::Phone
                | Self::Delete
                | Self::Profile
        )
    }
}

/// GET `/settings`: the authenticated security page.
pub async fn show(
    State(state): State<ShellState>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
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
    match read_security(&state, &session_id).await {
        // The closed status read proves the session and the upstream contract;
        // its flags select the badges and the 2FA state shown in the view.
        SecurityRead::Status(status) => {
            let notice = query.as_deref().and_then(settings_notice);
            let email = session
                .account
                .as_ref()
                .map(|account| account.email.clone())
                .unwrap_or_default();
            let phone = session
                .account
                .as_ref()
                .map(|account| account.phone.clone())
                .unwrap_or_default();
            render_with_security(
                &state,
                &session,
                &session_id,
                page_locale,
                None,
                notice,
                None,
                StatusCode::OK,
                None,
                Some(view_security_status(&status, &email, &phone)),
            )
        }
        SecurityRead::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            redirect_to_login()
        }
        // A transient security-status failure keeps the session: the localized
        // error page links back to the same route.
        SecurityRead::Unavailable => {
            let data = page_data(
                &session,
                &state,
                Route::Error {
                    kind: ErrorKind::Unavailable,
                },
                page_locale,
            );
            respond(data, &session, &state, StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

/// POST `/settings`: setup, enable or disable two-factor authentication.
pub async fn submit(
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
    let now = flora_shell::service_jwt::unix_now();
    if !flora_shell::headers::is_same_origin_request(&state.policy, &headers) {
        return render(
            &state,
            &session,
            &session_id,
            page_locale,
            Some(SettingsErrorKind::FormExpired),
            None,
            None,
            StatusCode::FORBIDDEN,
            None,
        );
    }
    let (Some(auth), Some(forms)) = (state.auth.clone(), state.forms.clone()) else {
        let data = page_data(
            &session,
            &state,
            Route::Error {
                kind: ErrorKind::Unavailable,
            },
            page_locale,
        );
        return respond(data, &session, &state, StatusCode::SERVICE_UNAVAILABLE);
    };
    let ip = flora_shell::headers::client_ip(&headers, client.ip());
    match forms.check_rate(ip, SETTINGS_RATE_LIMIT_ACTION, now).await {
        FormRateDecision::Allow => {}
        FormRateDecision::Limited {
            retry_after_seconds,
        } => {
            return render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(SettingsErrorKind::RateLimited),
                None,
                None,
                StatusCode::TOO_MANY_REQUESTS,
                Some(retry_after_seconds),
            );
        }
        FormRateDecision::Unavailable => {
            return render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(SettingsErrorKind::Unavailable),
                None,
                None,
                StatusCode::SERVICE_UNAVAILABLE,
                None,
            );
        }
    }

    let raw_token = match submitted_field(&body, FORM_TOKEN_FIELD) {
        Ok(Some(token)) => token,
        Ok(None) => {
            return render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(SettingsErrorKind::FormExpired),
                None,
                None,
                StatusCode::FORBIDDEN,
                None,
            );
        }
        Err(rejection) => {
            return render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(SettingsErrorKind::FormExpired),
                None,
                None,
                rejection.status(),
                None,
            );
        }
    };
    let flow_token = match submitted_field(&body, SETTINGS_FLOW_FIELD) {
        Ok(Some(value)) if valid_flow_token(&value) => Some(value),
        _ => None,
    };
    let Some((kind, schema, token)) =
        verified_form(&state, &raw_token, now, &session_id, flow_token.as_deref())
    else {
        return render(
            &state,
            &session,
            &session_id,
            page_locale,
            Some(SettingsErrorKind::FormExpired),
            None,
            None,
            StatusCode::FORBIDDEN,
            None,
        );
    };
    let fields = match verify_submission_request(&state.policy, &schema, &token, &headers, &body) {
        Ok(fields) => fields.fields,
        Err(rejection) => {
            return form_rejection_response(&state, &session, &session_id, page_locale, &rejection);
        }
    };
    if verify_submission_timing(&token, now, state.policy.form_min_fill_seconds).is_err() {
        return render(
            &state,
            &session,
            &session_id,
            page_locale,
            Some(SettingsErrorKind::FormExpired),
            None,
            None,
            StatusCode::FORBIDDEN,
            None,
        );
    }

    let admission = match forms.begin(&token, now).await {
        Ok(admission) => admission,
        Err(error) => {
            return render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(SettingsErrorKind::Unavailable),
                None,
                None,
                error.status(),
                None,
            );
        }
    };
    let handle = match admission {
        FormAdmission::Proceed(handle) => handle,
        FormAdmission::Cached(record) => {
            return cached_response(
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
            return render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(SettingsErrorKind::Unavailable),
                None,
                None,
                StatusCode::CONFLICT,
                Some(retry_after_seconds),
            );
        }
        FormAdmission::AfterWindow { policy } => {
            return render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(SettingsErrorKind::FormExpired),
                None,
                None,
                policy.status(),
                None,
            );
        }
    };

    if kind.is_account_form() {
        return submit_account_form(
            &state,
            &session,
            &session_id,
            page_locale,
            forms.as_ref(),
            auth.as_ref(),
            kind,
            &handle,
            &fields,
            flow_token.as_deref(),
            now,
        )
        .await;
    }

    let password = fields.get("password").cloned().unwrap_or_default();
    let code = fields.get("code").cloned().unwrap_or_default();
    let missing = match kind {
        SettingsFormKind::Setup => password.trim().is_empty(),
        SettingsFormKind::Enable => code.trim().is_empty(),
        SettingsFormKind::Disable => password.trim().is_empty() || code.trim().is_empty(),
        SettingsFormKind::Password
        | SettingsFormKind::Email
        | SettingsFormKind::EmailConfirm
        | SettingsFormKind::Phone
        | SettingsFormKind::Delete
        | SettingsFormKind::Profile => false,
    };
    if missing {
        let _ = forms
            .complete(
                &handle,
                StatusCode::BAD_REQUEST.as_u16(),
                REJECTED_DIGEST,
                now,
            )
            .await;
        return render(
            &state,
            &session,
            &session_id,
            page_locale,
            Some(SettingsErrorKind::InvalidConfirmation),
            None,
            None,
            StatusCode::BAD_REQUEST,
            None,
        );
    }

    let mutation = execute(&state, auth.as_ref(), &session_id, kind, &password, &code).await;

    match mutation {
        Mutation::Enrolled {
            secret,
            otpauth_uri,
        } => {
            // The secret is shown exactly once; a replay within the idempotency
            // window gets the clean page without it.
            let _ = forms
                .complete(&handle, StatusCode::OK.as_u16(), ENROLLMENT_DIGEST, now)
                .await;
            render(
                &state,
                &session,
                &session_id,
                page_locale,
                None,
                None,
                Some(EnrollmentRender {
                    secret,
                    otpauth_uri,
                }),
                StatusCode::OK,
                None,
            )
        }
        Mutation::Enabled => {
            let _ = forms
                .complete(&handle, StatusCode::SEE_OTHER.as_u16(), ENABLED_DIGEST, now)
                .await;
            redirect(ENABLED_LOCATION)
        }
        Mutation::Disabled => {
            let _ = forms
                .complete(
                    &handle,
                    StatusCode::SEE_OTHER.as_u16(),
                    DISABLED_DIGEST,
                    now,
                )
                .await;
            redirect(DISABLED_LOCATION)
        }
        Mutation::Rejected => {
            let _ = forms
                .complete(
                    &handle,
                    StatusCode::BAD_REQUEST.as_u16(),
                    REJECTED_DIGEST,
                    now,
                )
                .await;
            render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(SettingsErrorKind::InvalidConfirmation),
                None,
                None,
                StatusCode::BAD_REQUEST,
                None,
            )
        }
        Mutation::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            let _ = forms
                .complete(&handle, StatusCode::SEE_OTHER.as_u16(), LOGIN_DIGEST, now)
                .await;
            redirect_to_login()
        }
        Mutation::Unavailable => {
            let _ = forms
                .complete(
                    &handle,
                    StatusCode::SERVICE_UNAVAILABLE.as_u16(),
                    UNAVAILABLE_DIGEST,
                    now,
                )
                .await;
            render(
                &state,
                &session,
                &session_id,
                page_locale,
                Some(SettingsErrorKind::Unavailable),
                None,
                None,
                StatusCode::SERVICE_UNAVAILABLE,
                None,
            )
        }
    }
}

/// One settings mutation result; the one-time setup secret never enters
/// `Debug` through this enum.
enum Mutation {
    Enrolled { secret: String, otpauth_uri: String },
    Enabled,
    Disabled,
    Rejected,
    Unauthenticated,
    Unavailable,
}

async fn execute(
    state: &ShellState,
    auth: &dyn AuthUpstream,
    session_id: &str,
    kind: SettingsFormKind,
    password: &str,
    code: &str,
) -> Mutation {
    let access_token = match access_token(state, session_id).await {
        AccessTokenOutcome::Token(access_token) => access_token,
        AccessTokenOutcome::Unauthenticated => return Mutation::Unauthenticated,
        AccessTokenOutcome::Unavailable => return Mutation::Unavailable,
    };
    match kind {
        SettingsFormKind::Setup => {
            let request = TwoFactorPasswordRequest {
                password: Some(password.to_string()),
            };
            match auth.begin_two_factor_setup(&access_token, &request).await {
                Ok(SetupOutcome::Setup(setup)) => Mutation::Enrolled {
                    secret: setup.secret,
                    otpauth_uri: setup.otp_auth_uri,
                },
                Ok(SetupOutcome::Rejected) => Mutation::Rejected,
                Ok(SetupOutcome::Unauthenticated) => Mutation::Unauthenticated,
                Ok(SetupOutcome::Unavailable) | Err(_) => Mutation::Unavailable,
            }
        }
        SettingsFormKind::Enable => {
            let request = TwoFactorCodeRequest {
                code: Some(code.to_string()),
            };
            match auth.enable_two_factor(&access_token, &request).await {
                Ok(AccountOutcome::Done) => Mutation::Enabled,
                Ok(AccountOutcome::Rejected) => Mutation::Rejected,
                Ok(AccountOutcome::Unauthenticated) => Mutation::Unauthenticated,
                Ok(AccountOutcome::Unavailable) | Err(_) => Mutation::Unavailable,
            }
        }
        SettingsFormKind::Disable => {
            let request = DisableTwoFactorRequest {
                password: Some(password.to_string()),
                code: Some(code.to_string()),
            };
            match auth.disable_two_factor(&access_token, &request).await {
                Ok(AccountOutcome::Done) => Mutation::Disabled,
                Ok(AccountOutcome::Rejected) => Mutation::Rejected,
                Ok(AccountOutcome::Unauthenticated) => Mutation::Unauthenticated,
                Ok(AccountOutcome::Unavailable) | Err(_) => Mutation::Unavailable,
            }
        }
        SettingsFormKind::Password
        | SettingsFormKind::Email
        | SettingsFormKind::EmailConfirm
        | SettingsFormKind::Phone
        | SettingsFormKind::Delete
        | SettingsFormKind::Profile => Mutation::Unavailable,
    }
}

enum AccessTokenState {
    Token(String),
    Unauthenticated,
    Unavailable,
}

async fn account_access_token(state: &ShellState, session_id: &str) -> AccessTokenState {
    match access_token(state, session_id).await {
        AccessTokenOutcome::Token(token) => AccessTokenState::Token(token),
        AccessTokenOutcome::Unauthenticated => AccessTokenState::Unauthenticated,
        AccessTokenOutcome::Unavailable => AccessTokenState::Unavailable,
    }
}

#[allow(clippy::too_many_arguments)]
async fn submit_account_form(
    state: &ShellState,
    session: &PageSession,
    session_id: &str,
    page_locale: Locale,
    forms: &dyn FormFlowPort,
    auth: &dyn AuthUpstream,
    kind: SettingsFormKind,
    handle: &FormSubmissionHandle,
    fields: &std::collections::BTreeMap<String, String>,
    flow_token: Option<&str>,
    now: i64,
) -> Response {
    let text = |name: &str| fields.get(name).cloned().unwrap_or_default();
    match kind {
        SettingsFormKind::Password => {
            let current = text("current_password");
            let new_password = text("new_password");
            let confirm = text("confirm_password");
            if current.trim().is_empty() {
                return finish_error(
                    state,
                    session,
                    session_id,
                    page_locale,
                    forms,
                    handle,
                    now,
                    SettingsErrorKind::PasswordRejected,
                    PASSWORD_REJECTED_DIGEST,
                    StatusCode::BAD_REQUEST,
                )
                .await;
            }
            if new_password.chars().count() < 8 {
                return finish_error(
                    state,
                    session,
                    session_id,
                    page_locale,
                    forms,
                    handle,
                    now,
                    SettingsErrorKind::PasswordWeak,
                    PASSWORD_WEAK_DIGEST,
                    StatusCode::BAD_REQUEST,
                )
                .await;
            }
            if new_password != confirm {
                return finish_error(
                    state,
                    session,
                    session_id,
                    page_locale,
                    forms,
                    handle,
                    now,
                    SettingsErrorKind::PasswordMismatch,
                    PASSWORD_MISMATCH_DIGEST,
                    StatusCode::BAD_REQUEST,
                )
                .await;
            }
            let token = match account_access_token(state, session_id).await {
                AccessTokenState::Token(token) => token,
                AccessTokenState::Unauthenticated => {
                    return finish_unauthenticated(state, session_id, forms, handle, now).await;
                }
                AccessTokenState::Unavailable => {
                    return finish_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        SettingsErrorKind::Unavailable,
                        PASSWORD_UNAVAILABLE_DIGEST,
                        StatusCode::SERVICE_UNAVAILABLE,
                    )
                    .await;
                }
            };
            match auth.change_password(&token, &current, &new_password).await {
                Ok(AccountOutcome::Done) => {
                    let _ = forms
                        .complete(
                            handle,
                            StatusCode::SEE_OTHER.as_u16(),
                            PASSWORD_DONE_DIGEST,
                            now,
                        )
                        .await;
                    redirect(PASSWORD_LOCATION)
                }
                Ok(AccountOutcome::Rejected) => {
                    finish_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        SettingsErrorKind::PasswordRejected,
                        PASSWORD_REJECTED_DIGEST,
                        StatusCode::BAD_REQUEST,
                    )
                    .await
                }
                Ok(AccountOutcome::Unauthenticated) => {
                    finish_unauthenticated(state, session_id, forms, handle, now).await
                }
                Ok(AccountOutcome::Unavailable) | Err(_) => {
                    finish_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        SettingsErrorKind::Unavailable,
                        PASSWORD_UNAVAILABLE_DIGEST,
                        StatusCode::SERVICE_UNAVAILABLE,
                    )
                    .await
                }
            }
        }
        SettingsFormKind::Email => {
            let new_email = text("new_email").trim().to_lowercase();
            let password = text("password");
            if !valid_account_email(&new_email) || password.trim().is_empty() {
                return finish_error(
                    state,
                    session,
                    session_id,
                    page_locale,
                    forms,
                    handle,
                    now,
                    SettingsErrorKind::EmailRejected,
                    EMAIL_REJECTED_DIGEST,
                    StatusCode::BAD_REQUEST,
                )
                .await;
            }
            let token = match account_access_token(state, session_id).await {
                AccessTokenState::Token(token) => token,
                AccessTokenState::Unauthenticated => {
                    return finish_unauthenticated(state, session_id, forms, handle, now).await;
                }
                AccessTokenState::Unavailable => {
                    return finish_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        SettingsErrorKind::Unavailable,
                        EMAIL_UNAVAILABLE_DIGEST,
                        StatusCode::SERVICE_UNAVAILABLE,
                    )
                    .await;
                }
            };
            match auth.begin_email_change(&token, &password, &new_email).await {
                Ok(EmailChangeStartOutcome::Started {
                    change_token,
                    dev_verification_code,
                }) => {
                    if !valid_flow_token(&change_token) {
                        return finish_error(
                            state,
                            session,
                            session_id,
                            page_locale,
                            forms,
                            handle,
                            now,
                            SettingsErrorKind::Unavailable,
                            EMAIL_UNAVAILABLE_DIGEST,
                            StatusCode::SERVICE_UNAVAILABLE,
                        )
                        .await;
                    }
                    let digest = format!("{EMAIL_CONFIRM_STEP_PREFIX}{change_token}");
                    let _ = forms
                        .complete(handle, StatusCode::OK.as_u16(), &digest, now)
                        .await;
                    let dev_code = valid_dev_hint(dev_verification_code);
                    render_email_confirm(
                        state,
                        session,
                        session_id,
                        page_locale,
                        Some(new_email),
                        &change_token,
                        dev_code.as_deref(),
                        None,
                        StatusCode::OK,
                        None,
                    )
                }
                Ok(EmailChangeStartOutcome::EmailTaken) => {
                    finish_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        SettingsErrorKind::EmailTaken,
                        EMAIL_TAKEN_DIGEST,
                        StatusCode::CONFLICT,
                    )
                    .await
                }
                Ok(EmailChangeStartOutcome::Rejected) => {
                    finish_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        SettingsErrorKind::EmailRejected,
                        EMAIL_REJECTED_DIGEST,
                        StatusCode::BAD_REQUEST,
                    )
                    .await
                }
                Ok(EmailChangeStartOutcome::Unauthenticated) => {
                    finish_unauthenticated(state, session_id, forms, handle, now).await
                }
                Ok(EmailChangeStartOutcome::Unavailable) | Err(_) => {
                    finish_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        SettingsErrorKind::Unavailable,
                        EMAIL_UNAVAILABLE_DIGEST,
                        StatusCode::SERVICE_UNAVAILABLE,
                    )
                    .await
                }
            }
        }
        SettingsFormKind::EmailConfirm => {
            let Some(flow) = flow_token else {
                return finish_error(
                    state,
                    session,
                    session_id,
                    page_locale,
                    forms,
                    handle,
                    now,
                    SettingsErrorKind::EmailCodeRejected,
                    EMAIL_CONFIRM_INVALID_DIGEST,
                    StatusCode::BAD_REQUEST,
                )
                .await;
            };
            let code = text("code").trim().to_string();
            if code.is_empty() {
                return finish_email_confirm_error(
                    state,
                    session,
                    session_id,
                    page_locale,
                    forms,
                    handle,
                    now,
                    flow,
                    SettingsErrorKind::EmailCodeRejected,
                    EMAIL_CONFIRM_REJECTED_PREFIX,
                    StatusCode::BAD_REQUEST,
                )
                .await;
            }
            let token = match account_access_token(state, session_id).await {
                AccessTokenState::Token(token) => token,
                AccessTokenState::Unauthenticated => {
                    return finish_unauthenticated(state, session_id, forms, handle, now).await;
                }
                AccessTokenState::Unavailable => {
                    return finish_email_confirm_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        flow,
                        SettingsErrorKind::Unavailable,
                        EMAIL_CONFIRM_UNAVAILABLE_PREFIX,
                        StatusCode::SERVICE_UNAVAILABLE,
                    )
                    .await;
                }
            };
            match auth.confirm_email_change(&token, flow, &code).await {
                Ok(AccountOutcome::Done) => {
                    let _ = forms
                        .complete(
                            handle,
                            StatusCode::SEE_OTHER.as_u16(),
                            EMAIL_DONE_DIGEST,
                            now,
                        )
                        .await;
                    redirect(EMAIL_LOCATION)
                }
                Ok(AccountOutcome::Rejected) => {
                    finish_email_confirm_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        flow,
                        SettingsErrorKind::EmailCodeRejected,
                        EMAIL_CONFIRM_REJECTED_PREFIX,
                        StatusCode::BAD_REQUEST,
                    )
                    .await
                }
                Ok(AccountOutcome::Unauthenticated) => {
                    finish_unauthenticated(state, session_id, forms, handle, now).await
                }
                Ok(AccountOutcome::Unavailable) | Err(_) => {
                    finish_email_confirm_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        flow,
                        SettingsErrorKind::Unavailable,
                        EMAIL_CONFIRM_UNAVAILABLE_PREFIX,
                        StatusCode::SERVICE_UNAVAILABLE,
                    )
                    .await
                }
            }
        }
        SettingsFormKind::Phone => {
            let password = text("password");
            let phone = text("phone").trim().to_string();
            if password.trim().is_empty() || phone.is_empty() {
                return finish_error(
                    state,
                    session,
                    session_id,
                    page_locale,
                    forms,
                    handle,
                    now,
                    SettingsErrorKind::PhoneRejected,
                    PHONE_REJECTED_DIGEST,
                    StatusCode::BAD_REQUEST,
                )
                .await;
            }
            let token = match account_access_token(state, session_id).await {
                AccessTokenState::Token(token) => token,
                AccessTokenState::Unauthenticated => {
                    return finish_unauthenticated(state, session_id, forms, handle, now).await;
                }
                AccessTokenState::Unavailable => {
                    return finish_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        SettingsErrorKind::Unavailable,
                        PHONE_UNAVAILABLE_DIGEST,
                        StatusCode::SERVICE_UNAVAILABLE,
                    )
                    .await;
                }
            };
            match auth.change_phone(&token, &password, &phone).await {
                Ok(AccountOutcome::Done) => {
                    let _ = forms
                        .complete(
                            handle,
                            StatusCode::SEE_OTHER.as_u16(),
                            PHONE_DONE_DIGEST,
                            now,
                        )
                        .await;
                    redirect(PHONE_LOCATION)
                }
                Ok(AccountOutcome::Rejected) => {
                    finish_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        SettingsErrorKind::PhoneRejected,
                        PHONE_REJECTED_DIGEST,
                        StatusCode::BAD_REQUEST,
                    )
                    .await
                }
                Ok(AccountOutcome::Unauthenticated) => {
                    finish_unauthenticated(state, session_id, forms, handle, now).await
                }
                Ok(AccountOutcome::Unavailable) | Err(_) => {
                    finish_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        SettingsErrorKind::Unavailable,
                        PHONE_UNAVAILABLE_DIGEST,
                        StatusCode::SERVICE_UNAVAILABLE,
                    )
                    .await
                }
            }
        }
        SettingsFormKind::Delete => {
            let password = text("password");
            let confirmed = fields.get("confirm").map(String::as_str) == Some("1");
            if password.trim().is_empty() || !confirmed {
                return finish_error(
                    state,
                    session,
                    session_id,
                    page_locale,
                    forms,
                    handle,
                    now,
                    SettingsErrorKind::DeleteRejected,
                    DELETE_REJECTED_DIGEST,
                    StatusCode::BAD_REQUEST,
                )
                .await;
            }
            let token = match account_access_token(state, session_id).await {
                AccessTokenState::Token(token) => token,
                AccessTokenState::Unauthenticated => {
                    return finish_unauthenticated(state, session_id, forms, handle, now).await;
                }
                AccessTokenState::Unavailable => {
                    return finish_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        SettingsErrorKind::Unavailable,
                        DELETE_UNAVAILABLE_DIGEST,
                        StatusCode::SERVICE_UNAVAILABLE,
                    )
                    .await;
                }
            };
            match auth.delete_account(&token, &password).await {
                Ok(AccountOutcome::Done) => {
                    let _ = forms
                        .complete(handle, StatusCode::SEE_OTHER.as_u16(), LOGIN_DIGEST, now)
                        .await;
                    state.sessions.remove_session(session_id);
                    redirect_to_login()
                }
                Ok(AccountOutcome::Rejected) => {
                    finish_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        SettingsErrorKind::DeleteRejected,
                        DELETE_REJECTED_DIGEST,
                        StatusCode::BAD_REQUEST,
                    )
                    .await
                }
                Ok(AccountOutcome::Unauthenticated) => {
                    finish_unauthenticated(state, session_id, forms, handle, now).await
                }
                Ok(AccountOutcome::Unavailable) | Err(_) => {
                    finish_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        SettingsErrorKind::Unavailable,
                        DELETE_UNAVAILABLE_DIGEST,
                        StatusCode::SERVICE_UNAVAILABLE,
                    )
                    .await
                }
            }
        }
        SettingsFormKind::Profile => {
            let display_name = text("display_name").trim().to_string();
            let username = text("username")
                .trim()
                .trim_start_matches('@')
                .to_ascii_lowercase();
            let status = text("status").trim().to_string();
            let birth_input = text("birth_date");
            let invalid = display_name.is_empty()
                || display_name.chars().count() > 100
                || !valid_setup_username(&username)
                || status.chars().count() > 150;
            let birth_date = match birth_date_to_iso(&birth_input) {
                Ok(value) if !invalid => value,
                _ => {
                    return finish_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        SettingsErrorKind::ProfileRejected,
                        PROFILE_REJECTED_DIGEST,
                        StatusCode::BAD_REQUEST,
                    )
                    .await;
                }
            };
            let token = match account_access_token(state, session_id).await {
                AccessTokenState::Token(token) => token,
                AccessTokenState::Unauthenticated => {
                    return finish_unauthenticated(state, session_id, forms, handle, now).await;
                }
                AccessTokenState::Unavailable => {
                    return finish_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        SettingsErrorKind::Unavailable,
                        PROFILE_UNAVAILABLE_DIGEST,
                        StatusCode::SERVICE_UNAVAILABLE,
                    )
                    .await;
                }
            };
            let update = ProfileUpdate {
                display_name: &display_name,
                username: &username,
                status: Some(&status),
                birth_date: Some(&birth_date),
            };
            match auth.update_profile(&token, &update).await {
                Ok(AccountOutcome::Done) => {
                    let _ = forms
                        .complete(
                            handle,
                            StatusCode::SEE_OTHER.as_u16(),
                            PROFILE_DONE_DIGEST,
                            now,
                        )
                        .await;
                    redirect(PROFILE_LOCATION)
                }
                Ok(AccountOutcome::Rejected) => {
                    finish_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        SettingsErrorKind::ProfileRejected,
                        PROFILE_REJECTED_DIGEST,
                        StatusCode::BAD_REQUEST,
                    )
                    .await
                }
                Ok(AccountOutcome::Unauthenticated) => {
                    finish_unauthenticated(state, session_id, forms, handle, now).await
                }
                Ok(AccountOutcome::Unavailable) | Err(_) => {
                    finish_error(
                        state,
                        session,
                        session_id,
                        page_locale,
                        forms,
                        handle,
                        now,
                        SettingsErrorKind::Unavailable,
                        PROFILE_UNAVAILABLE_DIGEST,
                        StatusCode::SERVICE_UNAVAILABLE,
                    )
                    .await
                }
            }
        }
        SettingsFormKind::Setup | SettingsFormKind::Enable | SettingsFormKind::Disable => {
            finish_error(
                state,
                session,
                session_id,
                page_locale,
                forms,
                handle,
                now,
                SettingsErrorKind::InvalidConfirmation,
                REJECTED_DIGEST,
                StatusCode::BAD_REQUEST,
            )
            .await
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn finish_error(
    state: &ShellState,
    session: &PageSession,
    session_id: &str,
    page_locale: Locale,
    forms: &dyn FormFlowPort,
    handle: &FormSubmissionHandle,
    now: i64,
    error: SettingsErrorKind,
    digest: &str,
    status: StatusCode,
) -> Response {
    let _ = forms.complete(handle, status.as_u16(), digest, now).await;
    render(
        state,
        session,
        session_id,
        page_locale,
        Some(error),
        None,
        None,
        status,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
async fn finish_email_confirm_error(
    state: &ShellState,
    session: &PageSession,
    session_id: &str,
    page_locale: Locale,
    forms: &dyn FormFlowPort,
    handle: &FormSubmissionHandle,
    now: i64,
    flow: &str,
    error: SettingsErrorKind,
    prefix: &str,
    status: StatusCode,
) -> Response {
    let digest = format!("{prefix}{flow}");
    let _ = forms.complete(handle, status.as_u16(), &digest, now).await;
    render_email_confirm(
        state,
        session,
        session_id,
        page_locale,
        None,
        flow,
        None,
        Some(error),
        status,
        None,
    )
}

async fn finish_unauthenticated(
    state: &ShellState,
    session_id: &str,
    forms: &dyn FormFlowPort,
    handle: &FormSubmissionHandle,
    now: i64,
) -> Response {
    state.sessions.remove_session(session_id);
    let _ = forms
        .complete(handle, StatusCode::SEE_OTHER.as_u16(), LOGIN_DIGEST, now)
        .await;
    redirect_to_login()
}

/// One security status read: the access-token guard and the upstream share one
/// verdict.
enum SecurityRead {
    Status(SecurityStatus),
    Unauthenticated,
    Unavailable,
}

async fn read_security(state: &ShellState, session_id: &str) -> SecurityRead {
    let Some(auth) = state.auth.clone() else {
        return SecurityRead::Unavailable;
    };
    match access_token(state, session_id).await {
        AccessTokenOutcome::Token(token) => match auth.security_status(&token).await {
            Ok(SecurityOutcome::Status(status)) => SecurityRead::Status(status),
            Ok(SecurityOutcome::Unauthenticated) => SecurityRead::Unauthenticated,
            Ok(SecurityOutcome::Unavailable) | Err(_) => SecurityRead::Unavailable,
        },
        AccessTokenOutcome::Unauthenticated => SecurityRead::Unauthenticated,
        AccessTokenOutcome::Unavailable => SecurityRead::Unavailable,
    }
}

fn view_security_status(
    status: &SecurityStatus,
    email: &str,
    phone: &str,
) -> SettingsSecurityStatus {
    SettingsSecurityStatus {
        two_factor_enabled: status.two_factor_enabled,
        email_verified: status.email_verified,
        phone_verified: status.phone_verified,
        email: email.to_string(),
        phone: phone.to_string(),
    }
}

/// Parses the account form's `DD.MM.YYYY` birth date (or an empty value)
/// into the ISO date `flora_users` expects (`""` clears the stored date).
fn birth_date_to_iso(raw: &str) -> Result<String, ()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let mut digits = String::with_capacity(8);
    for ch in trimmed.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if !matches!(ch, '.' | '-' | '/' | ' ') {
            return Err(());
        }
    }
    if digits.len() != 8 {
        return Err(());
    }
    let day: u8 = digits[0..2].parse().map_err(|_| ())?;
    let month_number: u8 = digits[2..4].parse().map_err(|_| ())?;
    let year: i32 = digits[4..8].parse().map_err(|_| ())?;
    let month = time::Month::try_from(month_number).map_err(|_| ())?;
    let date = time::Date::from_calendar_date(year, month, day).map_err(|_| ())?;
    if year < 1900 || date > time::OffsetDateTime::now_utc().date() {
        return Err(());
    }
    Ok(format!("{year:04}-{month_number:02}-{day:02}"))
}

fn settings_notice(query: &str) -> Option<SettingsNotice> {
    query.split('&').find_map(|pair| {
        pair.strip_prefix("status=")
            .and_then(SettingsNotice::from_status)
    })
}

fn verified_form(
    state: &ShellState,
    raw_token: &str,
    now: i64,
    session_id: &str,
    flow_token: Option<&str>,
) -> Option<(SettingsFormKind, FormSchema, flora_shell::VerifiedFormToken)> {
    for kind in SettingsFormKind::ALL {
        if kind == SettingsFormKind::EmailConfirm && flow_token.is_none() {
            continue;
        }
        let used_flow = (kind == SettingsFormKind::EmailConfirm)
            .then_some(flow_token)
            .flatten();
        let schema = schema(kind, used_flow);
        let binding = binding(state, &schema, session_id, used_flow);
        if let Ok(token) = verify_form_token(&state.keys, raw_token, now, &binding) {
            return Some((kind, schema, token));
        }
    }
    None
}

fn schema(kind: SettingsFormKind, flow_token: Option<&str>) -> FormSchema {
    let fields = match kind {
        SettingsFormKind::Setup => vec![FormFieldSpec::new("password", FormFieldKind::Text, true)],
        SettingsFormKind::Enable => vec![FormFieldSpec::new("code", FormFieldKind::Text, true)],
        SettingsFormKind::Disable => vec![
            FormFieldSpec::new("password", FormFieldKind::Text, true),
            FormFieldSpec::new("code", FormFieldKind::Text, true),
        ],
        SettingsFormKind::Password => vec![
            FormFieldSpec::new("current_password", FormFieldKind::Text, true),
            FormFieldSpec::new("new_password", FormFieldKind::Text, true),
            FormFieldSpec::new("confirm_password", FormFieldKind::Text, true),
        ],
        SettingsFormKind::Email => vec![
            FormFieldSpec::new("new_email", FormFieldKind::Email, true),
            FormFieldSpec::new("password", FormFieldKind::Text, true),
        ],
        SettingsFormKind::EmailConfirm => vec![
            FormFieldSpec::hidden(SETTINGS_FLOW_FIELD, flow_token.unwrap_or_default()),
            FormFieldSpec::new("code", FormFieldKind::Text, true),
        ],
        SettingsFormKind::Phone => vec![
            FormFieldSpec::new("password", FormFieldKind::Text, true),
            FormFieldSpec::new("phone", FormFieldKind::Text, true),
        ],
        SettingsFormKind::Delete => vec![
            FormFieldSpec::new("password", FormFieldKind::Text, true),
            FormFieldSpec::new("confirm", FormFieldKind::Checkbox, false),
        ],
        SettingsFormKind::Profile => vec![
            FormFieldSpec::new("display_name", FormFieldKind::Text, true),
            FormFieldSpec::new("username", FormFieldKind::Text, true),
            FormFieldSpec::new("status", FormFieldKind::Text, false),
            FormFieldSpec::new("birth_date", FormFieldKind::Text, false),
        ],
    };
    FormSchema::new(
        kind.form_id(),
        SETTINGS_ROUTE_SCOPE,
        SETTINGS_ACTION,
        fields,
    )
}

fn binding(
    state: &ShellState,
    schema: &FormSchema,
    session_id: &str,
    flow_token: Option<&str>,
) -> FormTokenBinding {
    FormTokenBinding {
        form_id: schema.form_id.clone(),
        route_scope: SETTINGS_ROUTE_SCOPE.to_string(),
        origin: state.policy.public_origin.clone(),
        session_id: Some(session_id.to_string()),
        account_id: flow_token.map(str::to_string),
    }
}

fn form_rejection_response(
    state: &ShellState,
    session: &PageSession,
    session_id: &str,
    page_locale: Locale,
    rejection: &FormRejection,
) -> Response {
    render(
        state,
        session,
        session_id,
        page_locale,
        Some(SettingsErrorKind::FormExpired),
        None,
        None,
        rejection.status(),
        None,
    )
}

fn cached_response(
    state: &ShellState,
    session: &PageSession,
    session_id: &str,
    page_locale: Locale,
    status: u16,
    digest: &str,
) -> Response {
    let status_code = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    if status_code == StatusCode::SEE_OTHER {
        match digest {
            ENABLED_DIGEST => return redirect(ENABLED_LOCATION),
            DISABLED_DIGEST => return redirect(DISABLED_LOCATION),
            PASSWORD_DONE_DIGEST => return redirect(PASSWORD_LOCATION),
            EMAIL_DONE_DIGEST => return redirect(EMAIL_LOCATION),
            PHONE_DONE_DIGEST => return redirect(PHONE_LOCATION),
            PROFILE_DONE_DIGEST => return redirect(PROFILE_LOCATION),
            LOGIN_DIGEST => return redirect_to_login(),
            _ => {}
        }
    }
    if let Some(flow) = digest.strip_prefix(EMAIL_CONFIRM_STEP_PREFIX) {
        return render_email_confirm(
            state,
            session,
            session_id,
            page_locale,
            None,
            flow,
            None,
            None,
            StatusCode::OK,
            None,
        );
    }
    if let Some(flow) = digest.strip_prefix(EMAIL_CONFIRM_REJECTED_PREFIX) {
        return render_email_confirm(
            state,
            session,
            session_id,
            page_locale,
            None,
            flow,
            None,
            Some(SettingsErrorKind::EmailCodeRejected),
            StatusCode::BAD_REQUEST,
            None,
        );
    }
    if let Some(flow) = digest.strip_prefix(EMAIL_CONFIRM_UNAVAILABLE_PREFIX) {
        return render_email_confirm(
            state,
            session,
            session_id,
            page_locale,
            None,
            flow,
            None,
            Some(SettingsErrorKind::Unavailable),
            StatusCode::SERVICE_UNAVAILABLE,
            None,
        );
    }
    if digest == ENROLLMENT_DIGEST {
        return render(
            state,
            session,
            session_id,
            page_locale,
            None,
            None,
            None,
            StatusCode::OK,
            None,
        );
    }
    let (error, status) = match digest {
        REJECTED_DIGEST => (
            SettingsErrorKind::InvalidConfirmation,
            StatusCode::BAD_REQUEST,
        ),
        UNAVAILABLE_DIGEST => (
            SettingsErrorKind::Unavailable,
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        PASSWORD_REJECTED_DIGEST => (SettingsErrorKind::PasswordRejected, StatusCode::BAD_REQUEST),
        PASSWORD_WEAK_DIGEST => (SettingsErrorKind::PasswordWeak, StatusCode::BAD_REQUEST),
        PASSWORD_MISMATCH_DIGEST => (SettingsErrorKind::PasswordMismatch, StatusCode::BAD_REQUEST),
        PASSWORD_UNAVAILABLE_DIGEST => (
            SettingsErrorKind::Unavailable,
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        EMAIL_REJECTED_DIGEST => (SettingsErrorKind::EmailRejected, StatusCode::BAD_REQUEST),
        EMAIL_TAKEN_DIGEST => (SettingsErrorKind::EmailTaken, StatusCode::CONFLICT),
        EMAIL_UNAVAILABLE_DIGEST => (
            SettingsErrorKind::Unavailable,
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        EMAIL_CONFIRM_INVALID_DIGEST => (
            SettingsErrorKind::EmailCodeRejected,
            StatusCode::BAD_REQUEST,
        ),
        PHONE_REJECTED_DIGEST => (SettingsErrorKind::PhoneRejected, StatusCode::BAD_REQUEST),
        PHONE_UNAVAILABLE_DIGEST => (
            SettingsErrorKind::Unavailable,
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        DELETE_REJECTED_DIGEST => (SettingsErrorKind::DeleteRejected, StatusCode::BAD_REQUEST),
        DELETE_UNAVAILABLE_DIGEST => (
            SettingsErrorKind::Unavailable,
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        PROFILE_REJECTED_DIGEST => (SettingsErrorKind::ProfileRejected, StatusCode::BAD_REQUEST),
        PROFILE_UNAVAILABLE_DIGEST => (
            SettingsErrorKind::Unavailable,
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        _ => match status_code {
            StatusCode::BAD_REQUEST => (
                SettingsErrorKind::InvalidConfirmation,
                StatusCode::BAD_REQUEST,
            ),
            StatusCode::SERVICE_UNAVAILABLE => (
                SettingsErrorKind::Unavailable,
                StatusCode::SERVICE_UNAVAILABLE,
            ),
            _ => return redirect_to_login(),
        },
    };
    render(
        state,
        session,
        session_id,
        page_locale,
        Some(error),
        None,
        None,
        status,
        None,
    )
}

fn redirect(location: &'static str) -> Response {
    let mut response = StatusCode::SEE_OTHER.into_response();
    let headers = response.headers_mut();
    headers.insert(header::LOCATION, HeaderValue::from_static(location));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::VARY, HeaderValue::from_static(COOKIE_VARY));
    response
}

#[allow(clippy::too_many_arguments)]
fn render(
    state: &ShellState,
    session: &PageSession,
    session_id: &str,
    page_locale: Locale,
    error: Option<SettingsErrorKind>,
    notice: Option<SettingsNotice>,
    enrollment: Option<EnrollmentRender>,
    status: StatusCode,
    retry_after_seconds: Option<u32>,
) -> Response {
    render_with_security(
        state,
        session,
        session_id,
        page_locale,
        error,
        notice,
        enrollment,
        status,
        retry_after_seconds,
        None,
    )
}

struct EmailChangePending {
    new_email: Option<String>,
    change_token: String,
    dev_code: Option<String>,
}

#[allow(clippy::too_many_arguments)]
fn render_with_security(
    state: &ShellState,
    session: &PageSession,
    session_id: &str,
    page_locale: Locale,
    error: Option<SettingsErrorKind>,
    notice: Option<SettingsNotice>,
    enrollment: Option<EnrollmentRender>,
    status: StatusCode,
    retry_after_seconds: Option<u32>,
    security: Option<SettingsSecurityStatus>,
) -> Response {
    render_full(
        state,
        session,
        session_id,
        page_locale,
        error,
        notice,
        enrollment,
        None,
        security,
        status,
        retry_after_seconds,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_email_confirm(
    state: &ShellState,
    session: &PageSession,
    session_id: &str,
    page_locale: Locale,
    new_email: Option<String>,
    change_token: &str,
    dev_code: Option<&str>,
    error: Option<SettingsErrorKind>,
    status: StatusCode,
    retry_after_seconds: Option<u32>,
) -> Response {
    let pending = EmailChangePending {
        new_email,
        change_token: change_token.to_string(),
        dev_code: dev_code.map(str::to_string),
    };
    render_full(
        state,
        session,
        session_id,
        page_locale,
        error,
        None,
        None,
        Some(pending),
        None,
        status,
        retry_after_seconds,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_full(
    state: &ShellState,
    session: &PageSession,
    session_id: &str,
    page_locale: Locale,
    error: Option<SettingsErrorKind>,
    notice: Option<SettingsNotice>,
    enrollment: Option<EnrollmentRender>,
    email_change: Option<EmailChangePending>,
    security: Option<SettingsSecurityStatus>,
    status: StatusCode,
    retry_after_seconds: Option<u32>,
) -> Response {
    let Some(account) = &session.account else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let now = flora_shell::service_jwt::unix_now();
    let Ok(setup) = issue_form(state, session_id, SettingsFormKind::Setup, None, now) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let enable = if enrollment.is_some() {
        match issue_form(state, session_id, SettingsFormKind::Enable, None, now) {
            Ok(form) => Some(form),
            Err(()) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    } else {
        None
    };
    let Ok(disable) = issue_form(state, session_id, SettingsFormKind::Disable, None, now) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let Ok(password) = issue_form(state, session_id, SettingsFormKind::Password, None, now) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let Ok(email) = issue_form(state, session_id, SettingsFormKind::Email, None, now) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let Ok(phone) = issue_form(state, session_id, SettingsFormKind::Phone, None, now) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let Ok(delete) = issue_form(state, session_id, SettingsFormKind::Delete, None, now) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let Ok(profile_form) = issue_form(state, session_id, SettingsFormKind::Profile, None, now)
    else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let email_change = match email_change {
        Some(pending) => {
            let Ok(confirm) = issue_form(
                state,
                session_id,
                SettingsFormKind::EmailConfirm,
                Some(&pending.change_token),
                now,
            ) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            Some(EmailChangeRender {
                new_email: pending.new_email,
                change_token: pending.change_token,
                dev_code: pending.dev_code,
                confirm,
            })
        }
        None => None,
    };

    let mut data = PageData::new(
        Route::Settings,
        page_locale,
        state.policy.public_origin.clone(),
        Theme::Dark,
    );
    data.account = session.account.clone();
    data.settings = Some(SettingsRender {
        action: SETTINGS_ACTION.to_string(),
        csrf_token: account.csrf_token.clone(),
        error,
        notice,
        enrollment,
        setup,
        enable,
        disable,
        password,
        email,
        email_change,
        phone,
        delete,
        profile_form,
        security,
    });
    let Ok(content) = resolve(&data) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    // The forms carry single-use tokens and the enrolment carries a one-time
    // secret: the page must not invite hydration.
    let hydration = HydrationAttributes::ssr_only();
    let Ok(mut page) = view::page(&content) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if !account.account_blocked {
        page.push_head(crate::notifications::live_script_head_tag());
    }
    let body = view::body(&content, &hydration);
    let Ok(mut response) = render_response_with_body(&page, &body, &state.policy, status) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    *response.status_mut() = status;
    let headers = response.headers_mut();
    let cache_control = if status == StatusCode::OK {
        PRIVATE_CACHE_CONTROL
    } else {
        ERROR_CACHE_CONTROL
    };
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(cache_control),
    );
    headers.insert(header::VARY, HeaderValue::from_static(COOKIE_VARY));
    if let Some(retry_after) = retry_after_seconds
        && let Ok(value) = HeaderValue::from_str(&retry_after.to_string())
    {
        headers.insert(header::RETRY_AFTER, value);
    }
    if let Some(cookie) = &session.csrf_cookie
        && let Ok(value) = HeaderValue::from_str(cookie)
    {
        headers.append(header::SET_COOKIE, value);
    }
    response
}

fn issue_form(
    state: &ShellState,
    session_id: &str,
    kind: SettingsFormKind,
    flow_token: Option<&str>,
    now: i64,
) -> Result<SettingsFormRender, ()> {
    let schema = schema(kind, flow_token);
    let (form_token, _) = issue_form_token(
        &state.keys,
        &FormTokenRequest {
            binding: binding(state, &schema, session_id, flow_token),
            ttl_seconds: state.policy.form_token_ttl_seconds,
        },
        now,
    )
    .map_err(|_| ())?;
    Ok(SettingsFormRender {
        form_id: schema.form_id,
        form_token,
    })
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddr};
    use std::sync::{Arc, Mutex};

    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use axum::http::{Request, header};
    use axum::routing::get;
    use axum::{Extension, Router};
    use ed25519_dalek::SigningKey;
    use flora_client_api_contracts::{
        LoginRequest, MeResponse, RefreshRequest, TwoFactorSetupResponse,
    };
    use flora_shell::auth_upstream::ViewerOutcome;
    use flora_shell::{
        AuthUpstreamError, FormFuture, FormRateLimitConfig, LoginOutcome, MemorySessions,
        RefreshOutcome, ReqwestEpochUpstream, SessionTokens, ShellPolicy, UpstreamKeyRing,
        service_jwt::unix_now,
    };
    use tower::ServiceExt;

    use super::*;

    struct StubAuth {
        security: SecurityOutcome,
        setup: SetupOutcome,
        enable: AccountOutcome,
        disable: AccountOutcome,
        password: AccountOutcome,
        delete: AccountOutcome,
        email_start: EmailChangeStartOutcome,
        email_confirm: AccountOutcome,
        phone: AccountOutcome,
        profile: AccountOutcome,
        calls: Mutex<Vec<String>>,
    }

    impl StubAuth {
        fn record(&self, call: String) {
            self.calls.lock().expect("calls").push(call);
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("calls").clone()
        }
    }

    fn me_response() -> MeResponse {
        MeResponse {
            account_blocked: false,
            account_blocked_until: None,
            avatar_uuid: Some("avatar-1".to_string()),
            birth_date: Some("1984-08-17".to_string()),
            display_name: "Local QA".to_string(),
            email: "alice@example.com".to_string(),
            followers_count: 0,
            following_count: 0,
            gender: None,
            phone: "+79001234567".to_string(),
            status: "Building small tools".to_string(),
            user_uuid: "7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d".to_string(),
            username: "localqa".to_string(),
        }
    }

    impl AuthUpstream for StubAuth {
        fn login<'a>(
            &'a self,
            _request: &'a LoginRequest,
        ) -> FormFuture<'a, Result<LoginOutcome, AuthUpstreamError>> {
            Box::pin(async { Ok(LoginOutcome::Unavailable) })
        }

        fn refresh<'a>(
            &'a self,
            _request: &'a RefreshRequest,
        ) -> FormFuture<'a, Result<RefreshOutcome, AuthUpstreamError>> {
            Box::pin(async { Ok(RefreshOutcome::Rejected) })
        }

        fn logout<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> FormFuture<'a, Result<(), AuthUpstreamError>> {
            Box::pin(async { Ok(()) })
        }

        fn me<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> FormFuture<'a, Result<ViewerOutcome, AuthUpstreamError>> {
            let me = me_response();
            Box::pin(async move { Ok(ViewerOutcome::Viewer(Box::new(me))) })
        }

        fn security_status<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> FormFuture<'a, Result<SecurityOutcome, AuthUpstreamError>> {
            self.record("security".to_string());
            let outcome = self.security.clone();
            Box::pin(async move { Ok(outcome) })
        }

        fn begin_two_factor_setup<'a>(
            &'a self,
            _access_token: &'a str,
            request: &'a TwoFactorPasswordRequest,
        ) -> FormFuture<'a, Result<SetupOutcome, AuthUpstreamError>> {
            self.record(format!(
                "setup:{}",
                request.password.as_deref().unwrap_or_default()
            ));
            let outcome = self.setup.clone();
            Box::pin(async move { Ok(outcome) })
        }

        fn enable_two_factor<'a>(
            &'a self,
            _access_token: &'a str,
            request: &'a TwoFactorCodeRequest,
        ) -> FormFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
            self.record(format!(
                "enable:{}",
                request.code.as_deref().unwrap_or_default()
            ));
            let outcome = self.enable;
            Box::pin(async move { Ok(outcome) })
        }

        fn disable_two_factor<'a>(
            &'a self,
            _access_token: &'a str,
            request: &'a DisableTwoFactorRequest,
        ) -> FormFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
            self.record(format!(
                "disable:{}:{}",
                request.password.as_deref().unwrap_or_default(),
                request.code.as_deref().unwrap_or_default()
            ));
            let outcome = self.disable;
            Box::pin(async move { Ok(outcome) })
        }

        fn change_password<'a>(
            &'a self,
            _access_token: &'a str,
            current_password: &'a str,
            new_password: &'a str,
        ) -> FormFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
            self.record(format!("password:{current_password}:{new_password}"));
            let outcome = self.password;
            Box::pin(async move { Ok(outcome) })
        }

        fn delete_account<'a>(
            &'a self,
            _access_token: &'a str,
            password: &'a str,
        ) -> FormFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
            self.record(format!("delete:{password}"));
            let outcome = self.delete;
            Box::pin(async move { Ok(outcome) })
        }

        fn begin_email_change<'a>(
            &'a self,
            _access_token: &'a str,
            password: &'a str,
            new_email: &'a str,
        ) -> FormFuture<'a, Result<EmailChangeStartOutcome, AuthUpstreamError>> {
            self.record(format!("email:{password}:{new_email}"));
            let outcome = self.email_start.clone();
            Box::pin(async move { Ok(outcome) })
        }

        fn confirm_email_change<'a>(
            &'a self,
            _access_token: &'a str,
            change_token: &'a str,
            code: &'a str,
        ) -> FormFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
            self.record(format!("email-confirm:{change_token}:{code}"));
            let outcome = self.email_confirm;
            Box::pin(async move { Ok(outcome) })
        }

        fn change_phone<'a>(
            &'a self,
            _session: &'a str,
            password: &'a str,
            phone: &'a str,
        ) -> FormFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
            self.record(format!("phone:{password}:{phone}"));
            let outcome = self.phone;
            Box::pin(async move { Ok(outcome) })
        }

        fn update_profile<'a>(
            &'a self,
            _access_token: &'a str,
            update: &'a ProfileUpdate<'a>,
        ) -> FormFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
            self.record(format!(
                "profile:{}:{}:{}:{}",
                update.display_name,
                update.username,
                update.status.unwrap_or_default(),
                update.birth_date.unwrap_or_default()
            ));
            let outcome = self.profile;
            Box::pin(async move { Ok(outcome) })
        }
    }

    fn stub() -> StubAuth {
        StubAuth {
            security: SecurityOutcome::Status(SecurityStatus {
                two_factor_enabled: false,
                email_verified: true,
                phone_verified: false,
                require_new_device_approval: false,
                require_chat_protection_from_untrusted_devices: false,
            }),
            setup: SetupOutcome::Setup(TwoFactorSetupResponse {
                secret: "JBSWY3DPEHPK3PXP".to_string(),
                otp_auth_uri: "otpauth://totp/Flora:alice?secret=JBSWY3DPEHPK3PXP".to_string(),
            }),
            enable: AccountOutcome::Done,
            disable: AccountOutcome::Done,
            password: AccountOutcome::Done,
            delete: AccountOutcome::Done,
            email_start: EmailChangeStartOutcome::Started {
                change_token: "change-token-1".to_string(),
                dev_verification_code: Some("777777".to_string()),
            },
            email_confirm: AccountOutcome::Done,
            phone: AccountOutcome::Done,
            profile: AccountOutcome::Done,
            calls: Mutex::new(Vec::new()),
        }
    }

    fn policy() -> ShellPolicy {
        let mut policy = ShellPolicy::social();
        policy.form_min_fill_seconds = 0;
        policy
    }

    fn state_with_policy(
        auth: Arc<StubAuth>,
        policy: ShellPolicy,
    ) -> (ShellState, Arc<MemorySessions>) {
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
            UpstreamKeyRing::new("form-kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
        );
        let upstream = Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base"));
        let forms = flora_shell::memory_form_runtime(policy.form_rate_limit).expect("forms");
        let state = ShellState::new(policy, sessions.clone(), upstream, keys)
            .with_auth(auth)
            .with_forms(forms);
        (state, sessions)
    }

    fn state_with(auth: Arc<StubAuth>) -> (ShellState, Arc<MemorySessions>) {
        state_with_policy(auth, policy())
    }

    fn app(state: ShellState) -> Router {
        Router::new()
            .route(SETTINGS_ACTION, get(show).post(submit))
            .with_state(state)
            .layer(Extension(ConnectInfo(SocketAddr::from((
                Ipv4Addr::new(127, 0, 0, 1),
                1234,
            )))))
    }

    /// Next test router without shadowing the `app` helper name.
    fn settings_app(state: ShellState) -> Router {
        app(state)
    }

    const TEST_COOKIE: &str = "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-value";

    fn get_request(uri: &str, cookie: Option<&str>) -> Request<Body> {
        let mut builder = Request::builder()
            .uri(uri)
            .header(header::ACCEPT_LANGUAGE, "en");
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        builder.body(Body::empty()).expect("request")
    }

    fn post(body: String, cookie: &str) -> Request<Body> {
        Request::builder()
            .method("POST")
            .uri(SETTINGS_ACTION)
            .header(header::ACCEPT_LANGUAGE, "en")
            .header(header::ORIGIN, "https://social.flora-s.net")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::COOKIE, cookie)
            .body(Body::from(body))
            .expect("request")
    }

    fn header_value(response: &Response, name: header::HeaderName) -> Option<&str> {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
    }

    fn hidden(fragment: &str, name: &str) -> String {
        let marker = format!("name=\"{name}\"");
        let start = fragment
            .find(&marker)
            .unwrap_or_else(|| panic!("missing {name}"))
            + marker.len();
        let value = "value=\"";
        let start = fragment[start..]
            .find(value)
            .unwrap_or_else(|| panic!("missing value for {name}"))
            + start
            + value.len();
        let end = fragment[start..].find('"').expect("value end");
        fragment[start..start + end].to_string()
    }

    fn hidden_after(body: &str, form_id: &str, name: &str) -> String {
        let marker = format!("value=\"{form_id}\"");
        let start = body
            .find(&marker)
            .unwrap_or_else(|| panic!("missing form {form_id}"))
            + marker.len();
        hidden(&body[start..], name)
    }

    fn form_body(body: &str, form_id: &str, extra: &[(&str, &str)]) -> String {
        let mut pairs = vec![
            ("__flora_form_id", form_id.to_string()),
            (
                "__flora_form_token",
                hidden_after(body, form_id, "__flora_form_token"),
            ),
            ("__flora_csrf", hidden_after(body, form_id, "__flora_csrf")),
            ("__flora_website", String::new()),
        ];
        let has_extra_flow = extra.iter().any(|(name, _)| *name == SETTINGS_FLOW_FIELD);
        if !has_extra_flow {
            let marker = format!("value=\"{form_id}\"");
            if let Some(start) = body.find(&marker) {
                if body[start..].contains("name=\"flow_token\"") {
                    pairs.push((
                        SETTINGS_FLOW_FIELD,
                        hidden_after(body, form_id, SETTINGS_FLOW_FIELD),
                    ));
                }
            }
        }
        for (name, value) in extra {
            pairs.push((name, (*value).to_string()));
        }
        pairs
            .into_iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("&")
    }

    async fn body_string(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        String::from_utf8(bytes.to_vec()).expect("utf8")
    }

    async fn page_body(app: &Router) -> String {
        let response = app
            .clone()
            .oneshot(get_request(SETTINGS_ACTION, Some(TEST_COOKIE)))
            .await
            .expect("get");
        assert_eq!(response.status(), StatusCode::OK);
        body_string(response).await
    }

    /// Runs the clean GET and the setup POST, returning the one-time enrolment
    /// page (which carries the enable form).
    async fn enrollment_body(app: &Router) -> String {
        let body = page_body(app).await;
        let form = form_body(&body, SETTINGS_SETUP_FORM_ID, &[("password", "secret")]);
        let response = app
            .clone()
            .oneshot(post(form, TEST_COOKIE))
            .await
            .expect("setup");
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_string(response).await;
        assert!(body.contains("JBSWY3DPEHPK3PXP"), "enrolment secret");
        body
    }

    #[tokio::test]
    async fn the_settings_page_requires_a_live_session() {
        let auth = Arc::new(stub());
        let (state, _) = state_with(auth);
        let response = app(state)
            .oneshot(get_request(SETTINGS_ACTION, None))
            .await
            .expect("get");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("no-store")
        );
    }

    #[tokio::test]
    async fn the_get_page_renders_the_security_forms_and_no_script() {
        let auth = Arc::new(stub());
        let (state, _) = state_with(auth.clone());
        let response = app(state)
            .oneshot(get_request(SETTINGS_ACTION, Some(TEST_COOKIE)))
            .await
            .expect("get");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("private, no-store")
        );
        let vary = header_value(&response, header::VARY).expect("vary");
        assert!(vary.contains("Cookie"), "{vary}");
        let body = body_string(response).await;
        assert!(body.contains("class=\"flora-page flora-trellis-web-settings\""));
        assert_eq!(
            body.matches("action=\"/settings\"").count(),
            7,
            "2FA setup + disable, password, email, phone, delete, profile"
        );
        for form_id in [
            SETTINGS_PASSWORD_FORM_ID,
            SETTINGS_EMAIL_FORM_ID,
            SETTINGS_PHONE_FORM_ID,
            SETTINGS_DELETE_FORM_ID,
            SETTINGS_PROFILE_FORM_ID,
        ] {
            assert!(
                body.contains(&format!("name=\"__flora_form_id\" value=\"{form_id}\"")),
                "missing form {form_id}"
            );
        }
        assert!(body.contains("value=\"alice@example.com\""));
        assert!(body.contains("value=\"+79001234567\""));
        assert!(body.contains("name=\"confirm\" value=\"1\""));
        assert!(body.matches("class=\"flora-settings__details\"").count() >= 4);
        assert!(body.contains("name=\"__flora_form_id\" value=\"settings-2fa-setup\""));
        assert!(body.contains("name=\"__flora_form_id\" value=\"settings-2fa-disable\""));
        assert!(
            !body.contains("settings-2fa-enable"),
            "a clean GET renders no enrolment"
        );
        assert!(body.contains("name=\"password\""));
        assert!(body.contains("name=\"code\""));
        assert!(body.contains("name=\"__flora_website\""));
        assert!(body.contains("id=\"settings-profile\""));
        assert!(body.contains("name=\"display_name\""));
        assert!(body.contains("name=\"birth_date\""));
        assert!(body.contains("value=\"Local QA\""));
        assert!(body.contains("value=\"localqa\""));
        assert!(body.contains("value=\"17.08.1984\""));
        assert!(body.contains("Building small tools"));
        assert!(body.contains("src=\"/api/auth/avatar/avatar-1?fmt=png\""));
        assert!(
            body.contains("Two-factor authentication is disabled."),
            "the 2FA state line comes from the security status read"
        );
        assert_eq!(
            body.matches("class=\"flora-settings__verified-badge\"")
                .count(),
            1,
            "email is verified and phone is not"
        );
        assert!(body.contains(">verified<"));
        assert!(body.contains("form action=\"/logout\""));
        let session_card = body
            .split("class=\"flora-settings__card\"")
            .nth(1)
            .expect("session card");
        assert!(session_card.contains("<form action=\"/logout\""));
        assert!(session_card.contains("name=\"__flora_csrf\""));
        assert!(body.contains("Назад"));
        assert!(!body.contains("Вернуться к профилю"));
        assert!(!body.contains("class=\"flora-page__title flora-trellis-web-settings-title\""));
        let pinned = format!(
            "<script src=\"{}\" integrity=\"{}\" defer></script>",
            crate::notifications::LIVE_SCRIPT_PATH,
            crate::notifications::script_integrity()
        );
        assert!(body.contains(&pinned), "the live badge script is linked");
        assert!(
            !body.replace(&pinned, "").contains("<script"),
            "no inline script"
        );
        assert!(
            !body.contains("data-flora-payload") && !body.contains("data-flora-view"),
            "settings carries single-use tokens and must not invite hydration"
        );
        assert_eq!(auth.calls(), vec!["security".to_string()]);
    }

    #[tokio::test]
    async fn the_get_page_reflects_an_enabled_two_factor_and_phone_status() {
        let auth = Arc::new(StubAuth {
            security: SecurityOutcome::Status(SecurityStatus {
                two_factor_enabled: true,
                email_verified: false,
                phone_verified: true,
                require_new_device_approval: false,
                require_chat_protection_from_untrusted_devices: false,
            }),
            ..stub()
        });
        let (state, _) = state_with(auth);
        let response = app(state)
            .oneshot(get_request(SETTINGS_ACTION, Some(TEST_COOKIE)))
            .await
            .expect("get");
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_string(response).await;
        assert!(body.contains("Two-factor authentication is enabled."));
        assert_eq!(
            body.matches("class=\"flora-settings__verified-badge\"")
                .count(),
            1
        );
        assert!(body.contains(">verified<"));
    }

    #[tokio::test]
    async fn an_unavailable_security_status_renders_the_error_page() {
        let auth = Arc::new(StubAuth {
            security: SecurityOutcome::Unavailable,
            ..stub()
        });
        let (state, sessions) = state_with(auth);
        let response = app(state)
            .oneshot(get_request(SETTINGS_ACTION, Some(TEST_COOKIE)))
            .await
            .expect("get");
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("no-store")
        );
        let body = body_string(response).await;
        assert!(body.contains("Service temporarily unavailable"));
        assert!(
            sessions.tokens("session-1").is_some(),
            "a transient upstream failure keeps the session"
        );
    }

    #[tokio::test]
    async fn an_unauthenticated_security_status_drops_the_session() {
        let auth = Arc::new(StubAuth {
            security: SecurityOutcome::Unauthenticated,
            ..stub()
        });
        let (state, sessions) = state_with(auth);
        let response = app(state)
            .oneshot(get_request(SETTINGS_ACTION, Some(TEST_COOKIE)))
            .await
            .expect("get");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
        assert!(sessions.tokens("session-1").is_none());
    }

    #[tokio::test]
    async fn a_setup_post_renders_the_one_time_enrolment_once() {
        let auth = Arc::new(stub());
        let (state, _) = state_with(auth.clone());
        let app = app(state);
        let body = page_body(&app).await;
        let form = form_body(&body, SETTINGS_SETUP_FORM_ID, &[("password", "secret")]);
        let response = app
            .clone()
            .oneshot(post(form.clone(), TEST_COOKIE))
            .await
            .expect("setup");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("private, no-store")
        );
        let enrolled = body_string(response).await;
        assert!(enrolled.contains("JBSWY3DPEHPK3PXP"));
        assert!(enrolled.contains("otpauth://totp/Flora:alice"));
        assert!(enrolled.contains("name=\"__flora_form_id\" value=\"settings-2fa-enable\""));
        assert_eq!(
            enrolled.matches("action=\"/settings\"").count(),
            8,
            "setup + enable + disable, password, email, phone, delete, profile"
        );
        assert_eq!(
            auth.calls(),
            vec!["security".to_string(), "setup:secret".to_string()]
        );

        // Replaying the consumed token within the idempotency window returns
        // the clean page without the one-time secret and without a second call.
        let replay = app.oneshot(post(form, TEST_COOKIE)).await.expect("replay");
        assert_eq!(replay.status(), StatusCode::OK);
        let replay_body = body_string(replay).await;
        assert!(!replay_body.contains("JBSWY3DPEHPK3PXP"));
        assert!(replay_body.contains("class=\"flora-page flora-trellis-web-settings\""));
        assert_eq!(
            auth.calls().len(),
            2,
            "a replay does not re-run the upstream"
        );
    }

    #[tokio::test]
    async fn an_enable_post_redirects_with_an_enabled_notice() {
        let auth = Arc::new(stub());
        let (state, _) = state_with(auth.clone());
        let app = app(state);
        let enrolled = enrollment_body(&app).await;
        let form = form_body(&enrolled, SETTINGS_ENABLE_FORM_ID, &[("code", "123456")]);
        let response = app
            .clone()
            .oneshot(post(form, TEST_COOKIE))
            .await
            .expect("enable");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            header_value(&response, header::LOCATION),
            Some(ENABLED_LOCATION)
        );
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("no-store")
        );

        let follow = app
            .oneshot(get_request(ENABLED_LOCATION, Some(TEST_COOKIE)))
            .await
            .expect("follow");
        assert_eq!(follow.status(), StatusCode::OK);
        let body = body_string(follow).await;
        assert!(body.contains("Two-factor authentication is enabled."));
        assert!(auth.calls().iter().any(|call| call == "enable:123456"));
    }

    #[tokio::test]
    async fn a_disable_post_redirects_with_a_disabled_notice() {
        let auth = Arc::new(stub());
        let (state, _) = state_with(auth.clone());
        let app = app(state);
        let body = page_body(&app).await;
        let form = form_body(
            &body,
            SETTINGS_DISABLE_FORM_ID,
            &[("password", "secret"), ("code", "654321")],
        );
        let response = app
            .clone()
            .oneshot(post(form, TEST_COOKIE))
            .await
            .expect("disable");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            header_value(&response, header::LOCATION),
            Some(DISABLED_LOCATION)
        );
        let follow = app
            .oneshot(get_request(DISABLED_LOCATION, Some(TEST_COOKIE)))
            .await
            .expect("follow");
        assert_eq!(follow.status(), StatusCode::OK);
        let body = body_string(follow).await;
        assert!(body.contains("Two-factor authentication is disabled."));
        assert!(
            auth.calls()
                .iter()
                .any(|call| call == "disable:secret:654321")
        );
    }

    #[tokio::test]
    async fn a_rejected_confirmation_rerenders_with_a_localized_error() {
        let auth = Arc::new(StubAuth {
            enable: AccountOutcome::Rejected,
            ..stub()
        });
        let (state, _) = state_with(auth);
        let app = app(state);
        let enrolled = enrollment_body(&app).await;
        let token = hidden_after(&enrolled, SETTINGS_SETUP_FORM_ID, "__flora_form_token");
        let form = form_body(&enrolled, SETTINGS_ENABLE_FORM_ID, &[("code", "000000")]);
        let response = app.oneshot(post(form, TEST_COOKIE)).await.expect("enable");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("no-store")
        );
        let body = body_string(response).await;
        assert!(body.contains("role=\"alert\""));
        assert!(body.contains("The confirmation was rejected"));
        assert!(
            !body.contains("JBSWY3DPEHPK3PXP"),
            "the one-time secret is never shown twice"
        );
        assert_ne!(
            hidden_after(&body, SETTINGS_SETUP_FORM_ID, "__flora_form_token"),
            token,
            "the re-rendered form gets a fresh token"
        );
    }

    #[tokio::test]
    async fn an_unauthenticated_upstream_response_drops_the_shell_session() {
        let auth = Arc::new(StubAuth {
            enable: AccountOutcome::Unauthenticated,
            ..stub()
        });
        let (state, sessions) = state_with(auth);
        let app = app(state);
        let enrolled = enrollment_body(&app).await;
        let form = form_body(&enrolled, SETTINGS_ENABLE_FORM_ID, &[("code", "123456")]);
        let response = app.oneshot(post(form, TEST_COOKIE)).await.expect("enable");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
        assert!(sessions.tokens("session-1").is_none());
    }

    #[tokio::test]
    async fn an_unavailable_upstream_rerenders_with_503() {
        let auth = Arc::new(StubAuth {
            enable: AccountOutcome::Unavailable,
            ..stub()
        });
        let (state, sessions) = state_with(auth);
        let app = app(state);
        let enrolled = enrollment_body(&app).await;
        let form = form_body(&enrolled, SETTINGS_ENABLE_FORM_ID, &[("code", "123456")]);
        let response = app.oneshot(post(form, TEST_COOKIE)).await.expect("enable");
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = body_string(response).await;
        assert!(body.contains("Settings are temporarily unavailable."));
        assert!(body.contains("role=\"alert\""));
        assert!(sessions.tokens("session-1").is_some());
    }

    #[tokio::test]
    async fn missing_csrf_counterfeit_fields_and_honeypot_are_rejected() {
        let auth = Arc::new(stub());
        let (state, _) = state_with(auth);
        let app = app(state);
        let body = page_body(&app).await;
        let form = form_body(&body, SETTINGS_SETUP_FORM_ID, &[("password", "secret")]);

        let response = app
            .clone()
            .oneshot(post(form.clone(), "__Host-flora_refresh=session-1"))
            .await
            .expect("no csrf");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let mismatched = form.replace(
            "__flora_form_id=settings-2fa-setup",
            "__flora_form_id=settings-2fa-disable",
        );
        let response = app
            .clone()
            .oneshot(post(mismatched, TEST_COOKIE))
            .await
            .expect("foreign form id");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let mut hostile = form.clone();
        hostile.push_str("&injected=1");
        let response = app
            .clone()
            .oneshot(post(hostile, TEST_COOKIE))
            .await
            .expect("unknown field");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let filled = form.replace("__flora_website=", "__flora_website=bot");
        let response = app
            .oneshot(post(filled, TEST_COOKIE))
            .await
            .expect("honeypot");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn the_settings_limit_stops_repeated_submissions() {
        let policy = {
            let mut policy = policy();
            policy.form_rate_limit = FormRateLimitConfig {
                per_minute: 1,
                per_day: 100,
            };
            policy
        };
        let auth = Arc::new(stub());
        let (state, _) = state_with_policy(auth, policy);
        let app = app(state);
        let body = page_body(&app).await;
        let form = form_body(&body, SETTINGS_SETUP_FORM_ID, &[("password", "secret")]);
        let first = app
            .clone()
            .oneshot(post(form.clone(), TEST_COOKIE))
            .await
            .expect("first");
        assert_eq!(first.status(), StatusCode::OK);
        let second = app.oneshot(post(form, TEST_COOKIE)).await.expect("second");
        assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(second.headers().get(header::RETRY_AFTER).is_some());
    }

    #[tokio::test]
    async fn a_shell_without_an_auth_upstream_fails_closed() {
        let policy = policy();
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
            UpstreamKeyRing::new("form-kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
        );
        let upstream = Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base"));
        let state = ShellState::new(policy, sessions, upstream, keys);
        let response = app(state)
            .oneshot(get_request(SETTINGS_ACTION, Some(TEST_COOKIE)))
            .await
            .expect("get");
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = body_string(response).await;
        assert!(body.contains("Service temporarily unavailable"));
    }

    #[tokio::test]
    async fn a_password_change_redirects_with_a_notice_and_replays() {
        let auth = Arc::new(stub());
        let (state, _) = state_with(auth.clone());
        let app = settings_app(state);
        let body = page_body(&app).await;
        let form = form_body(
            &body,
            SETTINGS_PASSWORD_FORM_ID,
            &[
                ("current_password", "old-secret"),
                ("new_password", "new-secret"),
                ("confirm_password", "new-secret"),
            ],
        );
        let response = app
            .clone()
            .oneshot(post(form.clone(), TEST_COOKIE))
            .await
            .expect("password");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            header_value(&response, header::LOCATION),
            Some(PASSWORD_LOCATION)
        );
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("no-store")
        );
        assert_eq!(
            auth.calls(),
            vec![
                "security".to_string(),
                "password:old-secret:new-secret".to_string()
            ]
        );

        let replay = app
            .clone()
            .oneshot(post(form, TEST_COOKIE))
            .await
            .expect("replay");
        assert_eq!(replay.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            header_value(&replay, header::LOCATION),
            Some(PASSWORD_LOCATION)
        );
        assert_eq!(
            auth.calls().len(),
            2,
            "a replay does not re-run the upstream"
        );

        let follow = app
            .oneshot(get_request(PASSWORD_LOCATION, Some(TEST_COOKIE)))
            .await
            .expect("follow");
        assert_eq!(follow.status(), StatusCode::OK);
        assert!(body_string(follow).await.contains("Password changed."));
    }

    #[tokio::test]
    async fn a_password_change_validates_weak_and_mismatched_input() {
        let auth = Arc::new(stub());
        let (state, _) = state_with(auth.clone());
        let app = settings_app(state);
        let body = page_body(&app).await;
        let weak = form_body(
            &body,
            SETTINGS_PASSWORD_FORM_ID,
            &[
                ("current_password", "old-secret"),
                ("new_password", "short"),
                ("confirm_password", "short"),
            ],
        );
        let response = app
            .clone()
            .oneshot(post(weak, TEST_COOKIE))
            .await
            .expect("weak");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(
            body_string(response)
                .await
                .contains("The new password must be at least 8 characters.")
        );

        let body = page_body(&app).await;
        let mismatch = form_body(
            &body,
            SETTINGS_PASSWORD_FORM_ID,
            &[
                ("current_password", "old-secret"),
                ("new_password", "new-secret"),
                ("confirm_password", "other-secret"),
            ],
        );
        let response = app
            .clone()
            .oneshot(post(mismatch.clone(), TEST_COOKIE))
            .await
            .expect("mismatch");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(
            body_string(response)
                .await
                .contains("The new passwords do not match.")
        );

        let replay = app
            .clone()
            .oneshot(post(mismatch, TEST_COOKIE))
            .await
            .expect("replay");
        assert_eq!(replay.status(), StatusCode::BAD_REQUEST);
        assert!(
            body_string(replay)
                .await
                .contains("The new passwords do not match.")
        );
        assert_eq!(
            auth.calls(),
            vec!["security".to_string(), "security".to_string()]
        );
    }

    async fn password_form(app: &Router) -> String {
        let body = page_body(app).await;
        form_body(
            &body,
            SETTINGS_PASSWORD_FORM_ID,
            &[
                ("current_password", "old-secret"),
                ("new_password", "new-secret"),
                ("confirm_password", "new-secret"),
            ],
        )
    }

    #[tokio::test]
    async fn a_password_change_rejection_unavailable_and_dead_session() {
        let auth = Arc::new(StubAuth {
            password: AccountOutcome::Rejected,
            ..stub()
        });
        let (state, _) = state_with(auth);
        let app = settings_app(state);
        let form = password_form(&app).await;
        let response = app
            .clone()
            .oneshot(post(form, TEST_COOKIE))
            .await
            .expect("rejected");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(
            body_string(response)
                .await
                .contains("Check the current and the new password.")
        );

        let auth = Arc::new(StubAuth {
            password: AccountOutcome::Unavailable,
            ..stub()
        });
        let (state, _) = state_with(auth);
        let app = settings_app(state);
        let form = password_form(&app).await;
        let response = app
            .clone()
            .oneshot(post(form.clone(), TEST_COOKIE))
            .await
            .expect("unavailable");
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(
            body_string(response)
                .await
                .contains("Settings are temporarily unavailable. Try again later.")
        );
        let replay = app.oneshot(post(form, TEST_COOKIE)).await.expect("replay");
        assert_eq!(replay.status(), StatusCode::SERVICE_UNAVAILABLE);

        let auth = Arc::new(StubAuth {
            password: AccountOutcome::Unauthenticated,
            ..stub()
        });
        let (state, sessions) = state_with(auth);
        let app = settings_app(state);
        let form = password_form(&app).await;
        let response = app.oneshot(post(form, TEST_COOKIE)).await.expect("dead");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
        assert!(sessions.tokens("session-1").is_none());
    }

    #[tokio::test]
    async fn an_email_change_keeps_the_flow_bound_and_rejects_a_tampered_token() {
        let auth = Arc::new(StubAuth {
            email_confirm: AccountOutcome::Rejected,
            ..stub()
        });
        let (state, _) = state_with(auth.clone());
        let app = settings_app(state);
        let body = page_body(&app).await;
        let form = form_body(
            &body,
            SETTINGS_EMAIL_FORM_ID,
            &[("new_email", "new@example.com"), ("password", "old-secret")],
        );
        let response = app
            .clone()
            .oneshot(post(form, TEST_COOKIE))
            .await
            .expect("email start");
        assert_eq!(response.status(), StatusCode::OK);
        let pending = body_string(response).await;
        assert!(pending.contains("A code was sent to new@example.com."));
        assert!(pending.contains("Dev code: 777777"));
        assert!(pending.contains("name=\"__flora_form_id\" value=\"settings-email-confirm\""));
        assert!(pending.contains("name=\"flow_token\" value=\"change-token-1\""));
        assert!(pending.contains("href=\"/settings\""));

        let tampered = form_body(
            &pending,
            SETTINGS_EMAIL_CONFIRM_FORM_ID,
            &[("code", "123456"), ("flow_token", "other-token")],
        );
        let response = app
            .clone()
            .oneshot(post(tampered, TEST_COOKIE))
            .await
            .expect("tamper");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let wrong = form_body(
            &pending,
            SETTINGS_EMAIL_CONFIRM_FORM_ID,
            &[("code", "000000")],
        );
        let response = app
            .clone()
            .oneshot(post(wrong.clone(), TEST_COOKIE))
            .await
            .expect("wrong code");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let wrong_page = body_string(response).await;
        assert!(wrong_page.contains("The code is invalid or the request has expired."));
        assert!(wrong_page.contains("Enter the code sent to the new email."));
        assert!(wrong_page.contains("name=\"flow_token\" value=\"change-token-1\""));

        let replay = app
            .clone()
            .oneshot(post(wrong, TEST_COOKIE))
            .await
            .expect("replay wrong");
        assert_eq!(replay.status(), StatusCode::BAD_REQUEST);
        assert!(
            body_string(replay)
                .await
                .contains("The code is invalid or the request has expired.")
        );
        assert_eq!(
            auth.calls()
                .iter()
                .filter(|call| call.starts_with("email-confirm"))
                .count(),
            1,
            "the replay does not re-run the confirmation"
        );
    }

    #[tokio::test]
    async fn an_email_change_confirmation_redirects_with_a_notice() {
        let auth = Arc::new(stub());
        let (state, _) = state_with(auth.clone());
        let app = settings_app(state);
        let body = page_body(&app).await;
        let form = form_body(
            &body,
            SETTINGS_EMAIL_FORM_ID,
            &[("new_email", "new@example.com"), ("password", "old-secret")],
        );
        let started = app
            .clone()
            .oneshot(post(form, TEST_COOKIE))
            .await
            .expect("start");
        let pending = body_string(started).await;
        let confirm = form_body(
            &pending,
            SETTINGS_EMAIL_CONFIRM_FORM_ID,
            &[("code", "777777")],
        );
        let done = app
            .clone()
            .oneshot(post(confirm.clone(), TEST_COOKIE))
            .await
            .expect("confirm");
        assert_eq!(done.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&done, header::LOCATION), Some(EMAIL_LOCATION));
        let replay = app
            .clone()
            .oneshot(post(confirm, TEST_COOKIE))
            .await
            .expect("replay");
        assert_eq!(replay.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            header_value(&replay, header::LOCATION),
            Some(EMAIL_LOCATION)
        );
        assert_eq!(
            auth.calls()
                .iter()
                .filter(|call| call.starts_with("email-confirm"))
                .count(),
            1,
            "a replay does not re-run the upstream"
        );
        let follow = app
            .oneshot(get_request(EMAIL_LOCATION, Some(TEST_COOKIE)))
            .await
            .expect("follow");
        assert!(body_string(follow).await.contains("Email updated."));
    }

    #[tokio::test]
    async fn an_email_change_reports_invalid_input_taken_and_rejected() {
        let auth = Arc::new(stub());
        let (state, _) = state_with(auth.clone());
        let app = settings_app(state);
        let body = page_body(&app).await;
        let bad = form_body(
            &body,
            SETTINGS_EMAIL_FORM_ID,
            &[("new_email", "not-an-email"), ("password", "old-secret")],
        );
        let response = app
            .clone()
            .oneshot(post(bad, TEST_COOKIE))
            .await
            .expect("bad email");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(
            body_string(response)
                .await
                .contains("Check the password and the new email.")
        );

        let auth = Arc::new(StubAuth {
            email_start: EmailChangeStartOutcome::EmailTaken,
            ..stub()
        });
        let (state, _) = state_with(auth);
        let app = settings_app(state);
        let body = page_body(&app).await;
        let taken = form_body(
            &body,
            SETTINGS_EMAIL_FORM_ID,
            &[
                ("new_email", "taken@example.com"),
                ("password", "old-secret"),
            ],
        );
        let response = app
            .clone()
            .oneshot(post(taken.clone(), TEST_COOKIE))
            .await
            .expect("taken");
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert!(
            body_string(response)
                .await
                .contains("This email is already in use.")
        );
        let replay = app
            .clone()
            .oneshot(post(taken, TEST_COOKIE))
            .await
            .expect("replay taken");
        assert_eq!(replay.status(), StatusCode::CONFLICT);

        let auth = Arc::new(StubAuth {
            email_start: EmailChangeStartOutcome::Rejected,
            ..stub()
        });
        let (state, _) = state_with(auth);
        let app = settings_app(state);
        let body = page_body(&app).await;
        let rejected = form_body(
            &body,
            SETTINGS_EMAIL_FORM_ID,
            &[("new_email", "new@example.com"), ("password", "wrong")],
        );
        let response = app
            .oneshot(post(rejected, TEST_COOKIE))
            .await
            .expect("rejected");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(
            body_string(response)
                .await
                .contains("Check the password and the new email.")
        );
    }

    #[tokio::test]
    async fn a_phone_change_redirects_and_rejects_bad_input() {
        let auth = Arc::new(stub());
        let (state, _) = state_with(auth.clone());
        let app = settings_app(state);
        let body = page_body(&app).await;
        let form = form_body(
            &body,
            SETTINGS_PHONE_FORM_ID,
            &[("password", "old-secret"), ("phone", "79990001122")],
        );
        let response = app
            .clone()
            .oneshot(post(form, TEST_COOKIE))
            .await
            .expect("phone");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            header_value(&response, header::LOCATION),
            Some(PHONE_LOCATION)
        );
        assert_eq!(
            auth.calls(),
            vec![
                "security".to_string(),
                "phone:old-secret:79990001122".to_string()
            ]
        );
        let follow = app
            .oneshot(get_request(PHONE_LOCATION, Some(TEST_COOKIE)))
            .await
            .expect("follow");
        assert!(
            body_string(follow)
                .await
                .contains("Phone number updated. SMS confirmation will be available later.")
        );

        let auth = Arc::new(StubAuth {
            phone: AccountOutcome::Rejected,
            ..stub()
        });
        let (state, _) = state_with(auth);
        let app = settings_app(state);
        let body = page_body(&app).await;
        let empty = form_body(
            &body,
            SETTINGS_PHONE_FORM_ID,
            &[("password", "old-secret"), ("phone", "")],
        );
        let response = app
            .clone()
            .oneshot(post(empty, TEST_COOKIE))
            .await
            .expect("empty");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(
            body_string(response)
                .await
                .contains("Check the password and the phone number.")
        );

        let body = page_body(&app).await;
        let rejected = form_body(
            &body,
            SETTINGS_PHONE_FORM_ID,
            &[("password", "wrong"), ("phone", "79990001122")],
        );
        let response = app
            .oneshot(post(rejected, TEST_COOKIE))
            .await
            .expect("rejected");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(
            body_string(response)
                .await
                .contains("Check the password and the phone number.")
        );
    }

    #[tokio::test]
    async fn an_account_delete_requires_confirmation_and_drops_the_session() {
        let auth = Arc::new(stub());
        let (state, sessions) = state_with(auth.clone());
        let app = settings_app(state);
        let body = page_body(&app).await;
        let no_confirm = form_body(
            &body,
            SETTINGS_DELETE_FORM_ID,
            &[("password", "old-secret")],
        );
        let response = app
            .clone()
            .oneshot(post(no_confirm, TEST_COOKIE))
            .await
            .expect("no confirm");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(
            body_string(response)
                .await
                .contains("Check the password and confirm the deletion.")
        );
        assert!(sessions.tokens("session-1").is_some());

        let body = page_body(&app).await;
        let form = form_body(
            &body,
            SETTINGS_DELETE_FORM_ID,
            &[("password", "old-secret"), ("confirm", "1")],
        );
        let response = app
            .clone()
            .oneshot(post(form, TEST_COOKIE))
            .await
            .expect("delete");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("no-store")
        );
        assert!(sessions.tokens("session-1").is_none());
        assert!(auth.calls().contains(&"delete:old-secret".to_string()));
        assert_eq!(
            auth.calls()
                .iter()
                .filter(|call| call.starts_with("delete"))
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn a_rejected_account_delete_keeps_the_session() {
        let auth = Arc::new(StubAuth {
            delete: AccountOutcome::Rejected,
            ..stub()
        });
        let (state, sessions) = state_with(auth);
        let app = settings_app(state);
        let body = page_body(&app).await;
        let form = form_body(
            &body,
            SETTINGS_DELETE_FORM_ID,
            &[("password", "wrong"), ("confirm", "1")],
        );
        let response = app
            .oneshot(post(form, TEST_COOKIE))
            .await
            .expect("rejected");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(
            body_string(response)
                .await
                .contains("Check the password and confirm the deletion.")
        );
        assert!(sessions.tokens("session-1").is_some());
    }

    #[tokio::test]
    async fn a_profile_update_redirects_and_replays() {
        let auth = Arc::new(stub());
        let (state, _) = state_with(auth.clone());
        let app = settings_app(state);
        let body = page_body(&app).await;
        let form = form_body(
            &body,
            SETTINGS_PROFILE_FORM_ID,
            &[
                ("display_name", "  Local QA  "),
                ("username", "@LocalQA"),
                ("status", "  Building small tools  "),
                ("birth_date", "17.08.1984"),
            ],
        );
        let response = app
            .clone()
            .oneshot(post(form.clone(), TEST_COOKIE))
            .await
            .expect("profile");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            header_value(&response, header::LOCATION),
            Some(PROFILE_LOCATION)
        );
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some("no-store")
        );
        assert_eq!(
            auth.calls(),
            vec![
                "security".to_string(),
                "profile:Local QA:localqa:Building small tools:1984-08-17".to_string(),
            ]
        );

        let replay = app
            .clone()
            .oneshot(post(form, TEST_COOKIE))
            .await
            .expect("replay");
        assert_eq!(replay.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            header_value(&replay, header::LOCATION),
            Some(PROFILE_LOCATION)
        );
        assert_eq!(
            auth.calls().len(),
            2,
            "a replay does not re-run the upstream"
        );

        let follow = app
            .oneshot(get_request(PROFILE_LOCATION, Some(TEST_COOKIE)))
            .await
            .expect("follow");
        assert_eq!(follow.status(), StatusCode::OK);
        assert!(body_string(follow).await.contains("Profile saved."));
    }

    #[tokio::test]
    async fn a_profile_update_rejects_bad_input() {
        for (field, value) in [
            ("display_name", "   ".to_string()),
            ("username", "ab".to_string()),
            ("username", "bad name".to_string()),
            ("status", "x".repeat(151)),
            ("birth_date", "31.02.2000".to_string()),
            ("birth_date", "01.01.2999".to_string()),
            ("birth_date", "1708".to_string()),
        ] {
            let auth = Arc::new(stub());
            let (state, _) = state_with(auth.clone());
            let app = settings_app(state);
            let body = page_body(&app).await;
            let (display_name, username, status, birth_date) = match field {
                "display_name" => (value.as_str(), "localqa", "Building", "17.08.1984"),
                "username" => ("Local QA", value.as_str(), "Building", "17.08.1984"),
                "status" => ("Local QA", "localqa", value.as_str(), "17.08.1984"),
                _ => ("Local QA", "localqa", "Building", value.as_str()),
            };
            let form = form_body(
                &body,
                SETTINGS_PROFILE_FORM_ID,
                &[
                    ("display_name", display_name),
                    ("username", username),
                    ("status", status),
                    ("birth_date", birth_date),
                ],
            );
            let response = app
                .oneshot(post(form, TEST_COOKIE))
                .await
                .expect("invalid profile");
            assert_eq!(
                response.status(),
                StatusCode::BAD_REQUEST,
                "{field}={value}"
            );
            assert!(
                body_string(response)
                    .await
                    .contains("Could not save the profile."),
                "{field}={value}"
            );
            assert!(
                !auth.calls().iter().any(|call| call.starts_with("profile:")),
                "invalid input never reaches the upstream"
            );
        }
    }

    #[tokio::test]
    async fn a_profile_update_maps_rejected_unavailable_and_dead_session() {
        for (outcome, expected) in [
            (AccountOutcome::Rejected, StatusCode::BAD_REQUEST),
            (AccountOutcome::Unavailable, StatusCode::SERVICE_UNAVAILABLE),
        ] {
            let auth = Arc::new(StubAuth {
                profile: outcome,
                ..stub()
            });
            let (state, sessions) = state_with(auth);
            let app = settings_app(state);
            let body = page_body(&app).await;
            let form = form_body(
                &body,
                SETTINGS_PROFILE_FORM_ID,
                &[
                    ("display_name", "Local QA"),
                    ("username", "localqa"),
                    ("status", ""),
                    ("birth_date", ""),
                ],
            );
            let response = app
                .oneshot(post(form, TEST_COOKIE))
                .await
                .expect("profile outcome");
            assert_eq!(response.status(), expected, "{outcome:?}");
            let text = body_string(response).await;
            match outcome {
                AccountOutcome::Rejected => {
                    assert!(text.contains("Could not save the profile."), "{outcome:?}");
                }
                _ => {
                    assert!(
                        text.contains("Settings are temporarily unavailable."),
                        "{outcome:?}"
                    );
                }
            }
            assert!(
                sessions.tokens("session-1").is_some(),
                "{outcome:?} keeps the session"
            );
        }

        let auth = Arc::new(StubAuth {
            profile: AccountOutcome::Unauthenticated,
            ..stub()
        });
        let (state, sessions) = state_with(auth);
        let app = settings_app(state);
        let body = page_body(&app).await;
        let form = form_body(
            &body,
            SETTINGS_PROFILE_FORM_ID,
            &[
                ("display_name", "Local QA"),
                ("username", "localqa"),
                ("status", ""),
                ("birth_date", ""),
            ],
        );
        let response = app
            .oneshot(post(form, TEST_COOKIE))
            .await
            .expect("dead session");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(header_value(&response, header::LOCATION), Some("/login"));
        assert!(sessions.tokens("session-1").is_none());
    }
}
