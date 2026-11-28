//! Партиция listener/route `flora-api` — контракт `next_architecture.md` §9
//! «Listener/route partition» / §9.3, `documents/security/web_upstream_trust.md` §2.
//!
//! Тест фиксирует **реальные статусы** поверхностей после P4-4 host:
//!
//! - shell-facing listener (`Api:Listen`) обслуживает public API и `/_internal/*`;
//!   internal-пути требуют shell service identity (`403`, неизвестный `kid` — `404`);
//! - native public listener (`Api:NativeListen`) обслуживает тот же public API,
//!   но `/_internal/*` на нём отсутствует (`404` даже с валидным токеном), CORS нет;
//! - `404` остаётся для путей вне обеих поверхностей; media sign/byte
//!   проведены по своим listener-ам (`/_internal/media/*` — shell,
//!   `/media/sign` — native), поэтому тест меняется вместе с wiring.
//!
//! Модульный роутер здесь — заглушка без БД/сервисов: она повторяет только проводку
//! P2-S1b (оба epoch-check пути), потому что partition проверяется по пути и listener-у,
//! а не по внутренностям `flora-messaging`.

use std::time::{SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::Body;
use axum::routing::{get, post};
use data_encoding::BASE64URL_NOPAD;
use ed25519_dalek::{Signer, SigningKey};
use flora_api::client_ip::ClientIpResolver;
use flora_api::client_version::MinClientVersion;
use flora_api::listeners::{ListenerKind, SurfaceInputs};
use flora_api::service_guard::ServiceGuard;
use flora_api::versions::FloraVersionResponse;
use flora_shared::config::FloraConfig;
use http::{Method, Request, StatusCode};
use serde_json::json;
use tower::util::ServiceExt;
use tower_http::cors::{AllowOrigin, CorsLayer};

const ISSUER: &str = "shell-social";
const KID: &str = "kid-a";
const SEED: [u8; 32] = [7_u8; 32];

/// Public API, который обслуживают оба listener-а.
const NATIVE_PUBLIC_SCAFFOLD: &[&str] = &["/", "/health", "/version"];

/// Служебные пути shell → `flora-api` под service identity.
const SHELL_FACING_INTERNAL: &[&str] = &[
    "/_internal/fscp/epoch-check",
    "/_internal/media/sign",
    "/_internal/media/sign/batch",
    "/_internal/media/bytes/cnt_fixture",
];

/// Shell-only control plane, который живёт в shell, а не в `flora-api`
/// (`/_internal/upstream/*` — loopback shell, §9): для shell-токена это `404`,
/// но префикс всё равно закрыт guard-ом.
const SHELL_OWNED_ABSENT: &[&str] = &["/_internal/upstream/feed", "/_internal/keys/upstream"];

/// Голый префикс без маршрута: тоже internal, иначе ушёл бы в gateway-fallback.
const INTERNAL_BARE: &str = "/_internal";

/// Native public: `/fscp/epoch-check` — публичный маршрут поэтапной проверки (§9.3).
/// `/media/sign` — native media sign (`signed_urls.md` §4.1).
const NATIVE_PUBLIC_WIRED: &[&str] = &["/fscp/epoch-check", "/media/sign"];

/// Media sign/byte surface: wired on the shell listener, absent on native.
const SHELL_ONLY_MEDIA: &[&str] = &[
    "/_internal/media/sign",
    "/_internal/media/sign/batch",
    "/_internal/media/bytes/cnt_fixture",
];

/// Native media sign: absent on the shell listener.
const NATIVE_ONLY_MEDIA: &[&str] = &["/media/sign"];

fn signing_key() -> SigningKey {
    SigningKey::from_bytes(&SEED)
}

fn service_config(issuers: &[&str]) -> FloraConfig {
    let public_key = BASE64URL_NOPAD.encode(signing_key().verifying_key().as_bytes());
    FloraConfig::from_layers(
        "Production",
        &[json!({
            "Api": {
                "Internal": { "Enabled": true },
                "ServiceToken": {
                    "Issuers": issuers,
                    "Keys": json!([{ "kid": KID, "public_key": public_key, "status": "active" }])
                        .to_string(),
                },
            },
        })],
        &[],
    )
}

fn guard() -> ServiceGuard {
    ServiceGuard::from_config(&service_config(&[ISSUER]))
        .expect("guard config")
        .expect("guard enabled")
}

/// Заглушка module-роутера: проводка P2-S1b без БД и сервисов.
fn module_router() -> Router {
    Router::new()
        .route(
            "/_internal/fscp/epoch-check",
            post(|| async { StatusCode::OK }),
        )
        .route("/fscp/epoch-check", post(|| async { StatusCode::OK }))
}

/// Shell-only media surface stub (`flora-social` owns the real dispatcher).
fn internal_module_router() -> Router {
    Router::new()
        .route("/_internal/media/sign", post(|| async { StatusCode::OK }))
        .route(
            "/_internal/media/sign/batch",
            post(|| async { StatusCode::OK }),
        )
        .route(
            "/_internal/media/bytes/{media_id}",
            get(|| async { StatusCode::OK }),
        )
}

/// Native-only media surface stub.
fn native_module_router() -> Router {
    Router::new().route("/media/sign", post(|| async { StatusCode::OK }))
}

fn inputs(
    guard: Option<ServiceGuard>,
    cors: Option<CorsLayer>,
    client_version: MinClientVersion,
) -> SurfaceInputs {
    SurfaceInputs {
        versions: FloraVersionResponse::build(None, None),
        modules: module_router(),
        internal_modules: internal_module_router(),
        native_modules: native_module_router(),
        client_version,
        client_ip: ClientIpResolver::from_config(&FloraConfig::default()),
        cors,
        upstream: None,
        service_guard: guard,
        dpop: None,
    }
}

fn inputs_with_upstream(upstream: flora_api::proxy::DotnetUpstream) -> SurfaceInputs {
    SurfaceInputs {
        upstream: Some(upstream),
        ..inputs(Some(guard()), None, MinClientVersion::default())
    }
}

fn surface(kind: ListenerKind) -> Router {
    inputs(Some(guard()), None, MinClientVersion::default()).build(kind)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_secs() as i64
}

fn mint(issuer: &str, audience: &str, ttl: i64, kid: &str) -> String {
    let header =
        serde_json::to_vec(&json!({ "alg": "EdDSA", "kid": kid, "typ": "JWT" })).expect("header");
    let claims = serde_json::to_vec(&json!({
        "aud": audience,
        "exp": now() + ttl,
        "iat": now(),
        "iss": issuer,
        "sub": "shell-social-1",
    }))
    .expect("claims");
    let signed = format!(
        "{}.{}",
        BASE64URL_NOPAD.encode(&header),
        BASE64URL_NOPAD.encode(&claims)
    );
    let signature = signing_key().sign(signed.as_bytes());
    format!("{signed}.{}", BASE64URL_NOPAD.encode(&signature.to_bytes()))
}

fn valid_token() -> String {
    mint(ISSUER, "flora-api-internal", 300, KID)
}

async fn status(
    router: &Router,
    method: Method,
    path: &str,
    headers: &[(&str, String)],
) -> StatusCode {
    let mut builder = Request::builder().method(method).uri(path);
    for (name, value) in headers {
        builder = builder.header(*name, value);
    }
    router
        .clone()
        .oneshot(builder.body(Body::empty()).expect("request"))
        .await
        .expect("response")
        .status()
}

async fn status_with_token(
    router: &Router,
    method: Method,
    path: &str,
    token: Option<String>,
) -> StatusCode {
    match token {
        Some(token) => status(router, method, path, &[("x-flora-service-token", token)]).await,
        None => status(router, method, path, &[]).await,
    }
}

#[test]
fn families_are_disjoint_and_declare_paths() {
    for family in [
        NATIVE_PUBLIC_SCAFFOLD,
        SHELL_FACING_INTERNAL,
        SHELL_OWNED_ABSENT,
        NATIVE_PUBLIC_WIRED,
        SHELL_ONLY_MEDIA,
        NATIVE_ONLY_MEDIA,
    ] {
        assert!(!family.is_empty());
    }
    for path in NATIVE_PUBLIC_SCAFFOLD {
        assert!(
            !SHELL_FACING_INTERNAL.contains(path),
            "{path} не может быть и public, и internal"
        );
    }
    for path in SHELL_ONLY_MEDIA {
        assert!(
            path.starts_with("/_internal/"),
            "{path} обязан жить под /_internal/"
        );
    }
    for path in SHELL_FACING_INTERNAL {
        assert!(
            path.starts_with("/_internal/"),
            "internal-путь {path} обязан жить под /_internal/"
        );
    }
    for path in NATIVE_PUBLIC_WIRED.iter().chain(NATIVE_ONLY_MEDIA) {
        assert!(
            !path.starts_with("/_internal/"),
            "native public {path} не может жить под /_internal/"
        );
    }
    for path in SHELL_ONLY_MEDIA {
        assert!(
            !NATIVE_PUBLIC_WIRED.contains(path),
            "{path} уже проведён на native"
        );
    }
    for path in NATIVE_ONLY_MEDIA {
        assert!(
            !SHELL_FACING_INTERNAL.contains(path),
            "{path} уже проведён на shell"
        );
    }
    assert!(NATIVE_PUBLIC_WIRED.contains(&"/media/sign"));
    assert!(!SHELL_FACING_INTERNAL.contains(&"/fscp/epoch-check"));
}

#[tokio::test]
async fn native_public_scaffold_answers_200() {
    for path in NATIVE_PUBLIC_SCAFFOLD {
        assert_eq!(
            status(&surface(ListenerKind::Native), Method::GET, path, &[]).await,
            StatusCode::OK,
            "GET {path}"
        );
    }
    for path in NATIVE_PUBLIC_WIRED {
        assert_eq!(
            status(
                &surface(ListenerKind::Native),
                Method::POST,
                path,
                &[("content-type", "application/json".to_string())]
            )
            .await,
            StatusCode::OK,
            "POST {path}: native public маршрут проведён"
        );
    }
}

#[tokio::test]
async fn native_listener_has_no_internal_surface() {
    for path in SHELL_FACING_INTERNAL.iter().chain(SHELL_OWNED_ABSENT) {
        for method in [Method::GET, Method::POST] {
            assert_eq!(
                status(&surface(ListenerKind::Native), method.clone(), path, &[]).await,
                StatusCode::NOT_FOUND,
                "{method} {path}: на native listener internal-пути отсутствуют"
            );
            assert_eq!(
                status(
                    &surface(ListenerKind::Native),
                    method.clone(),
                    path,
                    &[("x-flora-service-token", valid_token())]
                )
                .await,
                StatusCode::NOT_FOUND,
                "{method} {path}: валидный service-токен не открывает internal на native"
            );
        }
    }
}

#[tokio::test]
async fn shell_internal_requires_the_service_identity() {
    let shell = surface(ListenerKind::Shell);
    for path in SHELL_FACING_INTERNAL.iter().chain(SHELL_OWNED_ABSENT) {
        assert_eq!(
            status(&shell, Method::POST, path, &[]).await,
            StatusCode::FORBIDDEN,
            "POST {path}: без credential"
        );
        assert_eq!(
            status_with_token(&shell, Method::POST, path, Some("not-a-jwt".to_string())).await,
            StatusCode::FORBIDDEN,
            "POST {path}: битый токен"
        );
        assert_eq!(
            status_with_token(
                &shell,
                Method::POST,
                path,
                Some(mint(ISSUER, "flora-api-internal", -120, KID))
            )
            .await,
            StatusCode::FORBIDDEN,
            "POST {path}: просрочен"
        );
        assert_eq!(
            status_with_token(
                &shell,
                Method::POST,
                path,
                Some(mint("shell-gov", "flora-api-internal", 300, KID))
            )
            .await,
            StatusCode::FORBIDDEN,
            "POST {path}: чужой iss"
        );
        assert_eq!(
            status_with_token(
                &shell,
                Method::POST,
                path,
                Some(mint(ISSUER, "web-form", 300, KID))
            )
            .await,
            StatusCode::FORBIDDEN,
            "POST {path}: чужая aud"
        );
        assert_eq!(
            status_with_token(
                &shell,
                Method::POST,
                path,
                Some(mint(ISSUER, "flora-api-internal", 5 * 60 + 1, KID))
            )
            .await,
            StatusCode::FORBIDDEN,
            "POST {path}: TTL больше cap"
        );
    }
}

#[tokio::test]
async fn shell_internal_unknown_kid_is_not_found() {
    let shell = surface(ListenerKind::Shell);
    let token = mint(ISSUER, "flora-api-internal", 300, "kid-unknown");
    for path in SHELL_FACING_INTERNAL.iter().chain(SHELL_OWNED_ABSENT) {
        assert_eq!(
            status_with_token(&shell, Method::POST, path, Some(token.clone())).await,
            StatusCode::NOT_FOUND,
            "POST {path}: unknown kid — probe-контракт 404"
        );
    }
}

#[tokio::test]
async fn shell_internal_valid_token_reaches_the_route() {
    let shell = surface(ListenerKind::Shell);
    assert_eq!(
        status_with_token(
            &shell,
            Method::POST,
            "/_internal/fscp/epoch-check",
            Some(valid_token())
        )
        .await,
        StatusCode::OK,
        "валидный service-токен доходит до проведённого probe-роута"
    );
    for path in ["/_internal/media/sign", "/_internal/media/sign/batch"] {
        assert_eq!(
            status_with_token(&shell, Method::POST, path, Some(valid_token())).await,
            StatusCode::OK,
            "POST {path}: media sign проведён на shell"
        );
    }
    assert_eq!(
        status_with_token(
            &shell,
            Method::GET,
            "/_internal/media/bytes/cnt_fixture?exp=1&kid=content:k&scope=public&uid=&sig=AAAA",
            Some(valid_token()),
        )
        .await,
        StatusCode::OK,
        "media-byte route проведён на shell"
    );
}

#[tokio::test]
async fn service_token_is_ignored_on_public_paths() {
    for kind in [ListenerKind::Shell, ListenerKind::Native] {
        let router = surface(kind);
        for path in NATIVE_PUBLIC_SCAFFOLD {
            assert_eq!(
                status_with_token(&router, Method::GET, path, Some("not-a-jwt".to_string())).await,
                StatusCode::OK,
                "{kind:?} GET {path}: public-путь не требует service identity"
            );
        }
        assert_eq!(
            status_with_token(
                &router,
                Method::POST,
                "/fscp/epoch-check",
                Some("bad".into())
            )
            .await,
            StatusCode::OK,
            "{kind:?}: native public epoch-check не под guard-ом"
        );
    }
}

#[tokio::test]
async fn media_routes_are_partitioned_by_listener() {
    let shell = surface(ListenerKind::Shell);
    let native = surface(ListenerKind::Native);

    for path in SHELL_ONLY_MEDIA {
        let method = if path.contains("/bytes/") {
            Method::GET
        } else {
            Method::POST
        };
        assert_eq!(
            status_with_token(&shell, method.clone(), path, Some(valid_token())).await,
            StatusCode::OK,
            "shell {method} {path}: media-маршрут проведён под guard-ом"
        );
        assert_eq!(
            status_with_token(&native, method.clone(), path, Some(valid_token())).await,
            StatusCode::NOT_FOUND,
            "native {method} {path}: internal media отсутствует даже с токеном"
        );
    }

    for path in NATIVE_ONLY_MEDIA {
        assert_eq!(
            status_with_token(&native, Method::POST, path, None).await,
            StatusCode::OK,
            "native POST {path}: native media sign проведён"
        );
        assert_eq!(
            status_with_token(&shell, Method::POST, path, Some(valid_token())).await,
            StatusCode::NOT_FOUND,
            "shell POST {path}: native-маршрут не публикуется на shell listener"
        );
    }
}

#[tokio::test]
async fn internal_paths_never_reach_the_gateway() {
    // Мёртвый upstream: если бы partition пропустила internal-путь в fallback,
    // ответ был бы 502, а не 403/404.
    let upstream = flora_api::proxy::DotnetUpstream::parse("http://127.0.0.1:1").expect("upstream");
    let shell = inputs_with_upstream(upstream.clone()).build(ListenerKind::Shell);
    let native = inputs_with_upstream(upstream).build(ListenerKind::Native);

    assert_eq!(
        status(&shell, Method::POST, "/_internal/media/sign", &[]).await,
        StatusCode::FORBIDDEN,
        "shell: internal без credential не уходит в upstream"
    );
    assert_eq!(
        status_with_token(
            &shell,
            Method::GET,
            "/_internal/media/unknown",
            Some(valid_token())
        )
        .await,
        StatusCode::NOT_FOUND,
        "shell: неизвестный internal-путь терминируется локально"
    );
    assert_eq!(
        status(
            &native,
            Method::POST,
            "/_internal/media/sign",
            &[("x-flora-service-token", valid_token())]
        )
        .await,
        StatusCode::NOT_FOUND,
        "native: internal-путь не уходит в upstream"
    );
    // Обычный неизвестный путь по-прежнему идёт в gateway-fallback.
    assert_eq!(
        status(&native, Method::GET, "/api/unmigrated", &[]).await,
        StatusCode::BAD_GATEWAY,
        "native: gateway-fallback сохраняется"
    );
    assert_eq!(
        status(&shell, Method::GET, "/api/unmigrated", &[]).await,
        StatusCode::BAD_GATEWAY,
        "shell: gateway-fallback сохраняется"
    );
}

#[tokio::test]
async fn the_bare_internal_prefix_is_still_internal() {
    let shell = surface(ListenerKind::Shell);
    assert_eq!(
        status(&shell, Method::GET, INTERNAL_BARE, &[]).await,
        StatusCode::FORBIDDEN,
        "shell: голый /_internal без credential — 403, не proxy"
    );
    assert_eq!(
        status_with_token(&shell, Method::GET, INTERNAL_BARE, Some(valid_token())).await,
        StatusCode::NOT_FOUND,
        "shell: голый /_internal — локальный 404"
    );
    assert_eq!(
        status(
            &surface(ListenerKind::Native),
            Method::GET,
            INTERNAL_BARE,
            &[("x-flora-service-token", valid_token())]
        )
        .await,
        StatusCode::NOT_FOUND,
        "native: голый /_internal — 404"
    );
}

#[tokio::test]
async fn disabled_guard_keeps_the_pre_partition_shell_behavior() {
    // `Api:Internal:Enabled` выключен: shell-facing listener обслуживает internal-путь
    // модулями, как до partition (guard — решение деплоя, а не молчаливое изменение).
    let router = inputs(None, None, MinClientVersion::default()).build(ListenerKind::Shell);
    assert_eq!(
        status(&router, Method::POST, "/_internal/fscp/epoch-check", &[]).await,
        StatusCode::OK,
        "без guard-а module-роутер отвечает как раньше"
    );
    assert_eq!(
        status(&router, Method::POST, "/_internal/media/sign", &[]).await,
        StatusCode::OK,
        "без guard-а media-маршрут отвечает как раньше"
    );

    // Termination внутренних путей не зависит от guard-а: fallback не проксирует /_internal.
    let router = SurfaceInputs {
        upstream: Some(
            flora_api::proxy::DotnetUpstream::parse("http://127.0.0.1:1").expect("upstream"),
        ),
        ..inputs(None, None, MinClientVersion::default())
    }
    .build(ListenerKind::Shell);
    assert_eq!(
        status(&router, Method::GET, "/_internal/media/unknown", &[]).await,
        StatusCode::NOT_FOUND,
        "без guard-а неизвестный internal-путь не уходит в upstream"
    );
}

#[tokio::test]
async fn native_listener_has_no_cors() {
    let cors = Some(
        CorsLayer::new()
            .allow_origin(AllowOrigin::list(Some(
                "https://social.example".parse().expect("origin"),
            )))
            .allow_credentials(true),
    );
    for (kind, expected) in [(ListenerKind::Shell, true), (ListenerKind::Native, false)] {
        let router = inputs(Some(guard()), cors.clone(), MinClientVersion::default()).build(kind);
        let response = router
            .oneshot(
                Request::builder()
                    .method(Method::OPTIONS)
                    .uri("/health")
                    .header("Origin", "https://social.example")
                    .header("Access-Control-Request-Method", "GET")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(
            response
                .headers()
                .get("access-control-allow-origin")
                .is_some(),
            expected,
            "{kind:?}: CORS только на shell-facing listener"
        );
    }
}

#[tokio::test]
async fn both_listeners_keep_the_client_version_gate() {
    for kind in [ListenerKind::Shell, ListenerKind::Native] {
        let router = inputs(
            Some(guard()),
            None,
            MinClientVersion(Some("1.2.0".to_string())),
        )
        .build(kind);
        assert_eq!(
            status(
                &router,
                Method::GET,
                "/health",
                &[("X-Flora-Client", "android/1.0.0".to_string())]
            )
            .await,
            StatusCode::UPGRADE_REQUIRED,
            "{kind:?}: min-client-version сохраняется"
        );
    }
}

#[tokio::test]
async fn both_listeners_keep_the_epoch_check_rate_limit() {
    for kind in [ListenerKind::Shell, ListenerKind::Native] {
        let router = surface(kind);
        let mut last = StatusCode::OK;
        for _ in 0..(flora_api::rate_limit::EPOCH_CHECK_LIMIT_PER_MINUTE + 1) {
            last = status(&router, Method::POST, "/fscp/epoch-check", &[]).await;
        }
        assert_eq!(
            last,
            StatusCode::TOO_MANY_REQUESTS,
            "{kind:?}: rate-limit native public epoch-check сохраняется"
        );
    }
}
