//! DPoP enforcement на native public listener-е (P7-1, W9a).
//!
//! Это **config-гейт**, а не изменение wire v1: `Api:Dpop:Enforced=false` (значение
//! по умолчанию) не монтирует ничего и сохраняет прежнее поведение — plain Bearer
//! на native listener-е ограничивается rate-limit-ом. `true` — после гейта:
//!
//! - запрос с `Authorization: Bearer ...` отклоняется (`auth.dpop.bearer_rejected`);
//! - запрос с `Authorization: DPoP <access-token>` требует валидный proof в
//!   заголовке `DPoP`, `ath` считается от этого токена;
//! - токен обязан быть DPoP-bound: `cnf.jkt` из токена передаётся верификатору как
//!   ожидаемая привязка (`expected_jkt`), а токен без `cnf` отклоняется
//!   (`auth.dpop.access_token_unbound`) — иначе stolen token + свой ключ прошёл бы
//!   `ath`-проверку. Непроверяемый здесь токен (подпись/срок) гейт пропускает:
//!   401 отдаёт слой аутентификации;
//! - анонимный запрос с одним `DPoP` (login/refresh, RFC 9449 §5) проверяется без `ath`;
//! - запрос без `Authorization` и без `DPoP` — анонимный маршрут, проходит как раньше;
//! - непригодный replay-cache (отравленный/нулевая ёмкость) — `503`, а не `401`
//!   (это не отказ клиента); переполнение кэша отказом не является — вытесняется
//!   самая ранняя запись (см. `flora-auth::infrastructure::dpop`).
//!
//! Проверка живёт в модуле Auth: `DpopVerifier` — реализация порта
//! `DpopProofVerifier` из `flora-auth-contracts`. Хост получает обе части через
//! композицию продукта (`flora_social`) и не импортирует крейты модуля напрямую
//! (`tools/architecture.toml`: `api` → `product`/`shared`/`libs`).
//! Здесь только политика, построение абсолютного URL для `htu` и отображение
//! типизированных отказов в стабильные machine-коды. Хост не читает БД и не
//! импортирует внутренности модулей.
//!
//! Отказы не содержат ни текста для пользователя, ни значений proof/токена —
//! только стабильный `error`-код и `WWW-Authenticate: DPoP`.

use std::fmt;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use flora_shared::config::FloraConfig;
use flora_social::{
    AccessTokenBindingResolver, AccessTokenDpopBinding, DPOP_AUTHORIZATION_SCHEME,
    DPOP_PROOF_HEADER, DpopEnforcement, DpopProofRequest, DpopProofVerifier, DpopVerificationError,
    DpopVerifier, VerifiedDpopJkt, access_token_binding_resolver,
};
use serde_json::json;

/// Гейт DPoP на native listener-е: `false`/отсутствие — до гейта, `true` — после.
pub const DPOP_ENFORCED_KEY: &str = "Api:Dpop:Enforced";

/// Схема запроса, которую переопределяет `X-Forwarded-Proto` при TLS-терминации.
pub const FORWARDED_PROTO_HEADER: &str = "x-forwarded-proto";

/// Запрос аутентифицирован (или несёт proof), но proof отсутствует/неполный.
pub const PROOF_REQUIRED_CODE: &str = "auth.dpop.proof_required";

/// Plain Bearer на native listener-е после гейта.
pub const BEARER_REJECTED_CODE: &str = "auth.dpop.bearer_rejected";

/// Access-токен действителен, но не имеет `cnf.jkt` — после гейта он не может быть
/// DPoP-bound.
pub const ACCESS_TOKEN_UNBOUND_CODE: &str = "auth.dpop.access_token_unbound";

/// Схема `Authorization` кроме `DPoP`/`Bearer`.
pub const SCHEME_UNSUPPORTED_CODE: &str = "auth.dpop.authorization_scheme_unsupported";

/// `WWW-Authenticate` для отказа: единственный алгоритм — ES256 (RFC 9449 §7.1).
const DPOP_CHALLENGE: &str = "DPoP algs=\"ES256\", error=\"invalid_dpop_proof\"";

/// Политика + проверяющая сторона для native listener-а.
#[derive(Clone)]
pub struct NativeDpopGate {
    enforcement: DpopEnforcement,
    verifier: Arc<dyn DpopProofVerifier>,
    access_binding: Arc<dyn AccessTokenBindingResolver>,
}

impl NativeDpopGate {
    /// Гейт после enforcement-а с готовыми верификатором и резолвером привязки
    /// (тесты/композиция).
    #[must_use]
    pub fn enforced(
        verifier: Arc<dyn DpopProofVerifier>,
        access_binding: Arc<dyn AccessTokenBindingResolver>,
    ) -> Self {
        Self {
            enforcement: DpopEnforcement::enforced(),
            verifier,
            access_binding,
        }
    }

    /// Читает `Api:Dpop:Enforced`.
    ///
    /// `Ok(None)` — гейт выключен (значение отсутствует/`false`): middleware не
    /// монтируется, поведение native listener-а не меняется. Не-boolean значение —
    /// ошибка старта, чтобы опечатка не откатила гейт молча.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку для не-boolean значения ключа.
    pub fn from_config(cfg: &FloraConfig) -> anyhow::Result<Option<Self>> {
        let enforced = match cfg.get(DPOP_ENFORCED_KEY).map(str::trim) {
            None | Some("") => false,
            Some(raw) if raw.eq_ignore_ascii_case("true") => true,
            Some(raw) if raw.eq_ignore_ascii_case("false") => false,
            Some(raw) => {
                anyhow::bail!("{DPOP_ENFORCED_KEY} = {raw:?} не boolean — нужен true/false")
            }
        };
        if !enforced {
            return Ok(None);
        }
        Ok(Some(Self::enforced(
            Arc::new(DpopVerifier::new()),
            access_token_binding_resolver(cfg),
        )))
    }

    #[must_use]
    pub fn enforcement(&self) -> DpopEnforcement {
        self.enforcement
    }
}

impl fmt::Debug for NativeDpopGate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NativeDpopGate")
            .field("enforced", &self.enforcement.is_enforced())
            .finish_non_exhaustive()
    }
}

/// Middleware native listener-а: proof проверяется до маршрута, upstream не зовётся.
pub async fn enforce_dpop(
    State(gate): State<NativeDpopGate>,
    mut request: Request,
    next: Next,
) -> Response {
    // Гейт монтируется только включённым; защита от будущих ошибочных монтирований.
    if !gate.enforcement.is_enforced() {
        return next.run(request).await;
    }

    let authorization = first_header(&request, header::AUTHORIZATION.as_str());
    let proof = first_header(&request, DPOP_PROOF_HEADER);

    let token = match authorization {
        None => None,
        Some(raw) => {
            let mut parts = raw.splitn(2, char::is_whitespace);
            let scheme = parts.next().unwrap_or_default();
            let value = parts.next().map(str::trim).filter(|v| !v.is_empty());
            if !scheme.eq_ignore_ascii_case(DPOP_AUTHORIZATION_SCHEME) {
                let code = if scheme.eq_ignore_ascii_case("bearer") {
                    BEARER_REJECTED_CODE
                } else {
                    SCHEME_UNSUPPORTED_CODE
                };
                return rejection(StatusCode::UNAUTHORIZED, code);
            }
            match value {
                Some(token) => Some(token.to_string()),
                // `Authorization: DPoP` без токена — неаутентифицированный запрос
                // с претензией на DPoP: proof обязателен.
                None => return rejection(StatusCode::UNAUTHORIZED, PROOF_REQUIRED_CODE),
            }
        }
    };

    // После гейта токен обязан быть DPoP-bound: иначе stolen token + свой ключ
    // прошёл бы `ath`-проверку. Непроверяемый здесь токен — не наше решение:
    // 401 отдаёт слой аутентификации.
    let expected_jkt = match token
        .as_deref()
        .and_then(|token| gate.access_binding.dpop_binding(token))
    {
        Some(AccessTokenDpopBinding::Bound { jkt }) => Some(jkt),
        Some(AccessTokenDpopBinding::Unbound) => {
            return rejection(StatusCode::UNAUTHORIZED, ACCESS_TOKEN_UNBOUND_CODE);
        }
        // Неизвестный вариант привязки на будущее — fail closed.
        Some(_) => return rejection(StatusCode::UNAUTHORIZED, ACCESS_TOKEN_UNBOUND_CODE),
        None => None,
    };

    let Some(proof) = proof else {
        if token.is_some() {
            return rejection(StatusCode::UNAUTHORIZED, PROOF_REQUIRED_CODE);
        }
        return next.run(request).await;
    };

    let Some(url) = request_url(&request) else {
        return rejection(
            StatusCode::UNAUTHORIZED,
            DpopVerificationError::UrlMismatch.code(),
        );
    };
    let mut input = DpopProofRequest::new(proof, request.method().as_str(), url);
    if let Some(token) = token {
        input = input.with_access_token(Some(token));
    }
    input = input.with_expected_jkt(expected_jkt);

    match gate.verifier.verify_proof(&input) {
        Ok(verified) => {
            request
                .extensions_mut()
                .insert(VerifiedDpopJkt(verified.jkt));
            next.run(request).await
        }
        Err(error) => {
            // Replay-cache недоступен/переполнен — это не отказ клиента, а
            // недоступность зависимости: 503, а не 401.
            let status = if matches!(error, DpopVerificationError::CacheUnavailable) {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::UNAUTHORIZED
            };
            rejection(status, error.code())
        }
    }
}

/// Абсолютный URL запроса для `htu`.
///
/// Listener может стоять за TLS-терминацией: схема берётся из `X-Forwarded-Proto`,
/// затем из absolute-form URI, иначе `https`. Подмена этих значений не ослабляет
/// проверку — proof подписан клиентом и обязан совпасть с нормализованным URL.
fn request_url(request: &Request) -> Option<String> {
    let scheme = first_header(request, FORWARDED_PROTO_HEADER)
        .and_then(|raw| {
            let first = raw.split(',').next().unwrap_or_default().trim();
            (!first.is_empty()).then(|| first.to_string())
        })
        .or_else(|| request.uri().scheme_str().map(str::to_string))
        .unwrap_or_else(|| "https".to_string());
    let authority = request
        .uri()
        .authority()
        .map(|authority| authority.as_str().to_string())
        .or_else(|| first_header(request, header::HOST.as_str()))?;
    Some(format!("{scheme}://{authority}{}", request.uri().path()))
}

fn first_header(request: &Request, name: &str) -> Option<String> {
    request
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn rejection(status: StatusCode, code: &'static str) -> Response {
    let mut response = (status, Json(json!({ "error": code }))).into_response();
    let headers = response.headers_mut();
    // `WWW-Authenticate` — только для 401: 503 — недоступность инфраструктуры,
    // а не приглашение повторить аутентификацию.
    if status == StatusCode::UNAUTHORIZED {
        headers.insert(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static(DPOP_CHALLENGE),
        );
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::routing::get;
    use http::Request as HttpRequest;
    use tower::util::ServiceExt;

    use super::*;
    use flora_social::DpopVerifiedProof;

    /// Верификатор-заглушка: политика и отображение отказов проверяются без крипто.
    struct StubVerifier {
        result: Result<DpopVerifiedProof, DpopVerificationError>,
    }

    impl DpopProofVerifier for StubVerifier {
        fn verify_proof(
            &self,
            _request: &DpopProofRequest,
        ) -> Result<DpopVerifiedProof, DpopVerificationError> {
            self.result.clone()
        }
    }

    /// Резолвер-заглушка привязки токена.
    struct StubResolver {
        binding: Option<AccessTokenDpopBinding>,
    }

    impl AccessTokenBindingResolver for StubResolver {
        fn dpop_binding(&self, _access_token: &str) -> Option<AccessTokenDpopBinding> {
            self.binding.clone()
        }
    }

    const BOUND_JKT: &str = "jkt-device";

    fn bound_resolver() -> Arc<dyn AccessTokenBindingResolver> {
        Arc::new(StubResolver {
            binding: Some(AccessTokenDpopBinding::Bound {
                jkt: BOUND_JKT.to_string(),
            }),
        })
    }

    fn unbound_resolver() -> Arc<dyn AccessTokenBindingResolver> {
        Arc::new(StubResolver {
            binding: Some(AccessTokenDpopBinding::Unbound),
        })
    }

    fn router_with(
        result: Result<DpopVerifiedProof, DpopVerificationError>,
        access_binding: Arc<dyn AccessTokenBindingResolver>,
    ) -> axum::Router {
        axum::Router::new()
            .route(
                "/native",
                get(|request: Request| async move {
                    match request.extensions().get::<VerifiedDpopJkt>() {
                        Some(jkt) => jkt.as_str().to_string(),
                        None => "anonymous".to_string(),
                    }
                }),
            )
            .layer(axum::middleware::from_fn_with_state(
                NativeDpopGate::enforced(Arc::new(StubVerifier { result }), access_binding),
                enforce_dpop,
            ))
    }

    fn router(result: Result<DpopVerifiedProof, DpopVerificationError>) -> axum::Router {
        router_with(result, bound_resolver())
    }

    fn request(authorization: Option<&str>, proof: Option<&str>) -> HttpRequest<Body> {
        let mut builder = HttpRequest::builder()
            .uri("/native")
            .header(header::HOST.as_str(), "api.flora-s.net");
        if let Some(value) = authorization {
            builder = builder.header(header::AUTHORIZATION.as_str(), value);
        }
        if let Some(value) = proof {
            builder = builder.header(DPOP_PROOF_HEADER, value);
        }
        builder.body(Body::empty()).expect("request")
    }

    async fn call(
        result: Result<DpopVerifiedProof, DpopVerificationError>,
        request: HttpRequest<Body>,
    ) -> (StatusCode, Option<String>, bytes::Bytes) {
        let response = router(result).oneshot(request).await.expect("response");
        let status = response.status();
        let challenge = response
            .headers()
            .get(header::WWW_AUTHENTICATE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .expect("body");
        (status, challenge, body)
    }

    fn accepted() -> Result<DpopVerifiedProof, DpopVerificationError> {
        Ok(DpopVerifiedProof::new("jkt-fixture", "jti-fixture"))
    }

    #[tokio::test]
    async fn plain_bearer_is_rejected_after_the_gate() {
        let (status, challenge, body) = call(accepted(), request(Some("Bearer token"), None)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(challenge.as_deref(), Some(DPOP_CHALLENGE));
        let body: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(body["error"], BEARER_REJECTED_CODE);
    }

    #[tokio::test]
    async fn non_dpop_scheme_is_rejected_with_its_own_code() {
        let (status, _, body) = call(accepted(), request(Some("Basic dXNlcg=="), None)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let body: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(body["error"], SCHEME_UNSUPPORTED_CODE);
    }

    #[tokio::test]
    async fn dpop_authorization_without_a_proof_is_rejected() {
        let (status, _, body) = call(accepted(), request(Some("DPoP access-token"), None)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let body: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(body["error"], PROOF_REQUIRED_CODE);
    }

    #[tokio::test]
    async fn anonymous_requests_pass_without_a_proof() {
        let (status, _, body) = call(accepted(), request(None, None)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body.as_ref(), b"anonymous");
    }

    #[tokio::test]
    async fn valid_proof_reaches_the_route_with_the_verified_jkt() {
        let (status, _, body) = call(
            accepted(),
            request(Some("DPoP access-token"), Some("proof")),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body.as_ref(), b"jkt-fixture");
    }

    #[tokio::test]
    async fn proof_only_requests_are_verified_without_ath() {
        let (status, _, body) = call(accepted(), request(None, Some("proof"))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body.as_ref(), b"jkt-fixture");
    }

    #[tokio::test]
    async fn verification_failures_map_to_stable_codes_and_never_reach_the_route() {
        for (error, code) in [
            (DpopVerificationError::Replay, "auth.dpop.proof_replayed"),
            (DpopVerificationError::AthMismatch, "auth.dpop.ath_mismatch"),
            (DpopVerificationError::JktMismatch, "auth.dpop.jkt_mismatch"),
        ] {
            let (status, _, body) =
                call(Err(error), request(Some("DPoP token"), Some("proof"))).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{error:?}");
            let body: serde_json::Value = serde_json::from_slice(&body).expect("json");
            assert_eq!(body["error"], code);
        }
    }

    #[tokio::test]
    async fn unavailable_replay_cache_is_503_not_401() {
        let (status, challenge, body) = call(
            Err(DpopVerificationError::CacheUnavailable),
            request(Some("DPoP token"), Some("proof")),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(challenge, None, "503 — инфраструктура, а не auth-челлендж");
        let body: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(body["error"], "auth.dpop.replay_cache_unavailable");
    }

    #[tokio::test]
    async fn unbound_access_token_is_rejected_after_the_gate() {
        let response = router_with(accepted(), unbound_resolver())
            .oneshot(request(Some("DPoP access-token"), Some("proof")))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .expect("body");
        let body: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(body["error"], ACCESS_TOKEN_UNBOUND_CODE);
    }

    #[tokio::test]
    async fn unverifiable_access_token_is_left_to_the_auth_layer() {
        // Резолвер не подтверждает токен (просрочен/чужая подпись): гейт не
        // подменяет 401 слоя аутентификации своим кодом.
        let resolver = Arc::new(StubResolver { binding: None });
        let response = router_with(accepted(), resolver)
            .oneshot(request(Some("DPoP expired-token"), Some("proof")))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn disabled_gate_is_a_no_op() {
        let gate = NativeDpopGate {
            enforcement: DpopEnforcement::disabled(),
            verifier: Arc::new(StubVerifier {
                result: Err(DpopVerificationError::Replay),
            }),
            access_binding: unbound_resolver(),
        };
        let app = axum::Router::new()
            .route("/native", get(|| async { "ok" }))
            .layer(axum::middleware::from_fn_with_state(gate, enforce_dpop));
        let response = app
            .oneshot(request(Some("Bearer token"), None))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[test]
    fn config_gate_defaults_to_disabled_and_rejects_garbage() {
        assert!(
            NativeDpopGate::from_config(&FloraConfig::default())
                .expect("disabled")
                .is_none()
        );
        for value in ["false", "FALSE", " false "] {
            let cfg = FloraConfig::from_layers(
                "Production",
                &[json!({ "Api": { "Dpop": { "Enforced": value } } })],
                &[],
            );
            assert!(NativeDpopGate::from_config(&cfg).expect("false").is_none());
        }
        let cfg = FloraConfig::from_layers(
            "Production",
            &[json!({ "Api": { "Dpop": { "Enforced": true } } })],
            &[],
        );
        let gate = NativeDpopGate::from_config(&cfg)
            .expect("enabled")
            .expect("some");
        assert!(gate.enforcement().is_enforced());

        let cfg = FloraConfig::from_layers(
            "Production",
            &[json!({ "Api": { "Dpop": { "Enforced": "yes" } } })],
            &[],
        );
        assert!(NativeDpopGate::from_config(&cfg).is_err());
    }

    #[test]
    fn request_url_prefers_forwarded_proto_and_falls_back_to_host_header() {
        let request = HttpRequest::builder()
            .uri("/api/feed?page=2")
            .header(header::HOST.as_str(), "api.flora-s.net")
            .header(FORWARDED_PROTO_HEADER, "http")
            .body(Body::empty())
            .expect("request");
        assert_eq!(
            request_url(&request).as_deref(),
            Some("http://api.flora-s.net/api/feed")
        );

        let request = HttpRequest::builder()
            .uri("/api/feed")
            .header(header::HOST.as_str(), "api.flora-s.net")
            .body(Body::empty())
            .expect("request");
        assert_eq!(
            request_url(&request).as_deref(),
            Some("https://api.flora-s.net/api/feed")
        );

        let request = HttpRequest::builder()
            .uri("/api/feed")
            .body(Body::empty())
            .expect("request");
        assert!(request_url(&request).is_none());
    }
}
