//! JWT для нативных маршрутов продукта (не в модулях — §2.3).
//!
//! `Authorization` может нести access-токен двумя схемами: `Bearer` (web/legacy) и
//! `DPoP` (native, RFC 9449 §7.1 — так его присылает клиент после DPoP-гейта).
//! Proof проверяет `flora-api` до этого слоя; здесь распознаётся только схема.

use std::sync::Arc;

use axum::Json;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use flora_auth::http::AuthUser;
use flora_auth::infrastructure::jwt::{
    JwtOptions, validate_access_token, validate_access_token_binding,
};
use flora_auth_contracts::{AccessSessionValidator, AccessTokenDpopBinding, VerifiedDpopJkt};
use flora_music::http::CurrentUser;
use time::OffsetDateTime;
use uuid::Uuid;

const HOST_MEDIA_ACCESS_COOKIE_NAME: &str = "__Host-flora_media_access";
const DEV_MEDIA_ACCESS_COOKIE_NAME: &str = "flora_media_access";

/// Схемы `Authorization`, несущие access-токен (сравнение без учёта регистра).
const ACCESS_TOKEN_SCHEMES: [&str; 2] = ["Bearer", "DPoP"];

#[derive(Clone)]
pub struct JwtAuthState {
    pub options: JwtOptions,
    pub sessions: Option<Arc<dyn AccessSessionValidator>>,
}

pub async fn require_bearer_jwt(
    State(auth): State<JwtAuthState>,
    mut req: Request<Body>,
    next: Next,
) -> Response {
    let Some(token) = access_token(req.headers()) else {
        return unauthorized();
    };
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let Ok(claims) = validate_access_token(&auth.options, token, now) else {
        return unauthorized();
    };
    let Ok(binding) = validate_access_token_binding(&auth.options, token, now) else {
        return unauthorized();
    };
    if !token_binding_is_honored(&binding, &req) {
        return unauthorized();
    }
    let Ok(user_uuid) = Uuid::parse_str(&claims.sub) else {
        return unauthorized();
    };
    let Some(sessions) = auth.sessions.as_ref() else {
        return unauthorized();
    };
    let session_id = match sessions
        .resolve_active_session(user_uuid, &claims.jti)
        .await
    {
        Ok(Some(session_id)) => session_id,
        Ok(None) => return unauthorized(),
        Err(error) => {
            tracing::warn!(%error, "JWT session validation failed");
            return unauthorized();
        }
    };
    // Music / Auth / Users / Content / Messaging / ChatOrganizer / Notifications share JWT identity.
    req.extensions_mut().insert(CurrentUser(user_uuid));
    req.extensions_mut()
        .insert(flora_users::http::CurrentUser { user_uuid });
    req.extensions_mut()
        .insert(flora_content::http::CurrentUser(user_uuid));
    req.extensions_mut()
        .insert(flora_messaging::http::CurrentUser(user_uuid));
    req.extensions_mut()
        .insert(flora_chat_organizer::http::CurrentUser(user_uuid));
    req.extensions_mut()
        .insert(flora_notifications::http::CurrentUser(user_uuid));
    req.extensions_mut().insert(AuthUser {
        user_uuid,
        jti: claims.jti,
        session_id,
    });
    next.run(req).await
}

/// Опциональный JWT: при валидном `Bearer`/`DPoP` вставляет `CurrentUser`, иначе пропускает анонимно.
pub async fn optional_bearer_jwt(
    State(auth): State<JwtAuthState>,
    mut req: Request<Body>,
    next: Next,
) -> Response {
    let token = access_token(req.headers())
        .or_else(|| cookie_value(req.headers(), HOST_MEDIA_ACCESS_COOKIE_NAME))
        .or_else(|| cookie_value(req.headers(), DEV_MEDIA_ACCESS_COOKIE_NAME));
    if let Some(token) = token {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        if let Ok(claims) = validate_access_token(&auth.options, token, now)
            && let Ok(binding) = validate_access_token_binding(&auth.options, token, now)
            && token_binding_is_honored(&binding, &req)
            && let Ok(user_uuid) = Uuid::parse_str(&claims.sub)
            && let Some(sessions) = auth.sessions.as_ref()
            && matches!(
                sessions
                    .resolve_active_session(user_uuid, &claims.jti)
                    .await,
                Ok(Some(_))
            )
        {
            req.extensions_mut()
                .insert(flora_content::http::CurrentUser(user_uuid));
            req.extensions_mut()
                .insert(flora_users::http::CurrentUser { user_uuid });
        }
    }
    next.run(req).await
}

/// DPoP-bound access-токен действителен только с проверенным proof того же ключа.
///
/// `enforce_dpop` (native listener) кладёт `VerifiedDpopJkt` в extensions до этого слоя.
/// На shell listener-е proof не проверяется, поэтому bound-токен там отклоняется:
/// иначе украденный native-токен обходил бы привязку к ключу устройства.
fn token_binding_is_honored(binding: &AccessTokenDpopBinding, req: &Request<Body>) -> bool {
    match binding {
        AccessTokenDpopBinding::Unbound => true,
        AccessTokenDpopBinding::Bound { jkt } => req
            .extensions()
            .get::<VerifiedDpopJkt>()
            .is_some_and(|verified| verified.as_str() == jkt),
        // Неизвестный вариант привязки на будущее — fail closed.
        _ => false,
    }
}

/// Access-токен из `Authorization` для схем `Bearer` и `DPoP` (без учёта регистра).
fn access_token(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?.trim();
    let (scheme, token) = value.split_once(' ')?;
    let token = token.trim();
    if token.is_empty() {
        return None;
    }
    ACCESS_TOKEN_SCHEMES
        .iter()
        .any(|candidate| scheme.eq_ignore_ascii_case(candidate))
        .then_some(token)
}

fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get(header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .filter_map(|part| part.trim().split_once('='))
        .find_map(|(key, value)| (key == name && !value.is_empty()).then_some(value))
}

fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({ "error": "Не удалось определить пользователя." })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;
    use axum::routing::get;
    use flora_auth::infrastructure::jwt::{
        AccessTokenClaims, JwtOptions, issue_access_token, issue_access_token_with_cnf,
    };
    use tower::util::ServiceExt;

    use super::*;

    const SECRET: &str = "jwt-layer-test-secret-0123456789-0123456789";
    const USER: &str = "7f2c9a4e-1b3d-4c5e-8f6a-2d1e0b9c8a7f";
    const SESSION: &str = "0194f0c2-3a4b-7c8d-9e0f-1a2b3c4d5e6f";
    const JTI: &str = "0123456789abcdef0123456789abcdef";

    /// Валидатор сессий без БД: подтверждает ровно ожидаемого пользователя и JTI.
    struct StaticSessions;

    impl AccessSessionValidator for StaticSessions {
        fn resolve_active_session(
            &self,
            user_uuid: Uuid,
            jwt_id: &str,
        ) -> flora_auth_contracts::BoxFuture<'_, Result<Option<Uuid>, String>> {
            let known_user = Uuid::parse_str(USER).expect("user uuid");
            let known_session = Uuid::parse_str(SESSION).expect("session uuid");
            let known_jti = JTI.to_string();
            let jwt_id = jwt_id.to_string();
            Box::pin(async move {
                Ok((user_uuid == known_user && jwt_id == known_jti).then_some(known_session))
            })
        }
    }

    fn options() -> JwtOptions {
        JwtOptions {
            issuer: "Flora.Auth".into(),
            audience: "Flora.Ecosystem".into(),
            secret: SECRET.into(),
            access_token_minutes: 15,
            refresh_token_days: 7,
        }
    }

    fn claims() -> AccessTokenClaims {
        AccessTokenClaims {
            sub: USER.into(),
            email: "unit@flora.local".into(),
            jti: JTI.into(),
            expires_at: OffsetDateTime::now_utc().unix_timestamp() + 900,
        }
    }

    fn state() -> JwtAuthState {
        JwtAuthState {
            options: options(),
            sessions: Some(Arc::new(StaticSessions)),
        }
    }

    fn protected_router(state: JwtAuthState) -> axum::Router {
        axum::Router::new()
            .route(
                "/protected",
                get(|request: Request<Body>| async move {
                    match request.extensions().get::<AuthUser>() {
                        Some(user) => user.user_uuid.to_string(),
                        None => "anonymous".to_string(),
                    }
                }),
            )
            .layer(axum::middleware::from_fn_with_state(
                state,
                require_bearer_jwt,
            ))
    }

    fn optional_router(state: JwtAuthState) -> axum::Router {
        axum::Router::new()
            .route(
                "/media",
                get(|request: Request<Body>| async move {
                    match request.extensions().get::<flora_users::http::CurrentUser>() {
                        Some(_) => "user".to_string(),
                        None => "anonymous".to_string(),
                    }
                }),
            )
            .layer(axum::middleware::from_fn_with_state(
                state,
                optional_bearer_jwt,
            ))
    }

    /// Внешний слой, изображающий `enforce_dpop`: кладёт принятый `jkt` до `jwt_layer`.
    fn with_verified_jkt(router: axum::Router, verified_jkt: &'static str) -> axum::Router {
        router.layer(axum::middleware::from_fn(
            move |mut request: Request<Body>, next: Next| async move {
                request
                    .extensions_mut()
                    .insert(VerifiedDpopJkt(verified_jkt.to_string()));
                next.run(request).await
            },
        ))
    }

    async fn get_with(
        app: axum::Router,
        authorization: Option<&str>,
        path: &str,
    ) -> (StatusCode, String) {
        let mut builder = Request::builder().uri(path);
        if let Some(value) = authorization {
            builder = builder.header(header::AUTHORIZATION, value);
        }
        let response = app
            .oneshot(builder.body(Body::empty()).expect("request"))
            .await
            .expect("response");
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .expect("body");
        (status, String::from_utf8_lossy(&body).to_string())
    }

    #[test]
    fn access_token_accepts_bearer_and_dpop_schemes_case_insensitively() {
        for value in [
            "Bearer header.payload.signature",
            "bearer header.payload.signature",
            "DPoP header.payload.signature",
            "dpop header.payload.signature",
            "  DPoP   header.payload.signature  ",
        ] {
            let mut headers = HeaderMap::new();
            headers.insert(
                header::AUTHORIZATION,
                HeaderValue::from_str(value).expect("value"),
            );
            assert_eq!(
                access_token(&headers),
                Some("header.payload.signature"),
                "{value:?}"
            );
        }
        for value in [
            "Basic header.payload.signature",
            "header.payload.signature",
            "Bearer ",
        ] {
            let mut headers = HeaderMap::new();
            headers.insert(
                header::AUTHORIZATION,
                HeaderValue::from_str(value).expect("value"),
            );
            assert_eq!(access_token(&headers), None, "{value:?}");
        }
    }

    #[tokio::test]
    async fn dpop_bound_token_reaches_a_protected_route_through_the_real_layer() {
        let token = issue_access_token_with_cnf(&options(), &claims(), Some("jkt-device"));
        let (status, body) = get_with(
            with_verified_jkt(protected_router(state()), "jkt-device"),
            Some(&format!("DPoP {token}")),
            "/protected",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, USER);
    }

    #[tokio::test]
    async fn bound_token_without_verified_proof_is_rejected() {
        let token = issue_access_token_with_cnf(&options(), &claims(), Some("jkt-device"));
        for authorization in [format!("DPoP {token}"), format!("Bearer {token}")] {
            let (status, _) = get_with(
                protected_router(state()),
                Some(&authorization),
                "/protected",
            )
            .await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{authorization}");
        }
        let (status, body) = get_with(
            optional_router(state()),
            Some(&format!("DPoP {token}")),
            "/media",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "anonymous");
    }

    #[tokio::test]
    async fn bound_token_with_a_foreign_verified_jkt_is_rejected() {
        let token = issue_access_token_with_cnf(&options(), &claims(), Some("jkt-device"));
        let (status, _) = get_with(
            with_verified_jkt(protected_router(state()), "jkt-other-device"),
            Some(&format!("DPoP {token}")),
            "/protected",
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn legacy_bearer_still_reaches_the_same_route() {
        let token = issue_access_token(&options(), &claims());
        let (status, body) = get_with(
            protected_router(state()),
            Some(&format!("bearer {token}")),
            "/protected",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, USER);
    }

    #[tokio::test]
    async fn wrong_or_missing_scheme_is_rejected() {
        let token = issue_access_token_with_cnf(&options(), &claims(), Some("jkt-device"));
        for authorization in [
            Some(format!("Basic {token}")),
            Some(token.clone()),
            Some("Bearer".to_string()),
        ] {
            let (status, _) = get_with(
                protected_router(state()),
                authorization.as_deref(),
                "/protected",
            )
            .await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{authorization:?}");
        }
        let (status, _) = get_with(protected_router(state()), None, "/protected").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn optional_layer_accepts_dpop_for_media_requests() {
        let token = issue_access_token_with_cnf(&options(), &claims(), Some("jkt-device"));
        let (status, body) = get_with(
            with_verified_jkt(optional_router(state()), "jkt-device"),
            Some(&format!("DPoP {token}")),
            "/media",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "user");
    }

    #[test]
    fn media_access_cookie_is_parsed_without_accepting_similar_names() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static(
                "flora_media_access_shadow=bad; flora_media_access=header.payload.signature",
            ),
        );
        assert_eq!(
            cookie_value(&headers, DEV_MEDIA_ACCESS_COOKIE_NAME),
            Some("header.payload.signature")
        );
    }
}
