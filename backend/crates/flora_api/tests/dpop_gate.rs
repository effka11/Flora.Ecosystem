//! DPoP-гейт (`Api:Dpop:Enforced`) на native public listener-е — P7-1, choice 40.
//!
//! Тест фиксирует разделение ответственности:
//!
//! - `flora-api` собирает вход проверки (`htm`, `htu`, `ath`-источник) и отображает
//!   типизированные отказы в 401 со стабильным кодом; здесь это проверяется
//!   подменённым верификатором-регистратором, без крипто;
//! - сама проверка proof (подпись, claim-ы, replay-cache) живёт в `flora-auth` и
//!   покрыта там; этот файл намеренно не мят proof-ключи.
//!
//! До гейта (`dpop: None`) поведение native listener-а не меняется: plain Bearer
//! проходит, epoch-check rate-limit работает как раньше.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::routing::post;
use flora_api::client_ip::ClientIpResolver;
use flora_api::client_version::MinClientVersion;
use flora_api::dpop::NativeDpopGate;
use flora_api::listeners::{ListenerKind, SurfaceInputs};
use flora_api::proxy::DotnetUpstream;
use flora_api::versions::FloraVersionResponse;
use flora_shared::config::FloraConfig;
use flora_social::{
    AccessTokenBindingResolver, AccessTokenDpopBinding, DpopProofRequest, DpopProofVerifier,
    DpopVerificationError, DpopVerifiedProof,
};
use http::{Method, Request, StatusCode};
use tower::util::ServiceExt;

/// Верификатор-регистратор: возвращает заданный результат и запоминает вход.
#[derive(Default)]
struct RecordingVerifier {
    seen: Mutex<Vec<DpopProofRequest>>,
    result: Mutex<Option<Result<DpopVerifiedProof, DpopVerificationError>>>,
}

impl DpopProofVerifier for RecordingVerifier {
    fn verify_proof(
        &self,
        request: &DpopProofRequest,
    ) -> Result<DpopVerifiedProof, DpopVerificationError> {
        self.seen.lock().expect("seen").push(request.clone());
        self.result
            .lock()
            .expect("result")
            .clone()
            .unwrap_or_else(|| Ok(DpopVerifiedProof::new("jkt-device", "jti-once")))
    }
}

/// Резолвер привязки токена: возвращает заданный binding для любого токена.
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

fn module_router(handled: Arc<Mutex<u32>>) -> Router {
    let counter = handled.clone();
    Router::new()
        .route(
            "/fscp/epoch-check",
            post(move || {
                let counter = counter.clone();
                async move {
                    *counter.lock().expect("counter") += 1;
                    StatusCode::OK
                }
            }),
        )
        .route(
            "/api/feed",
            axum::routing::get({
                let counter = handled;
                move || {
                    let counter = counter.clone();
                    async move {
                        *counter.lock().expect("counter") += 1;
                        StatusCode::OK
                    }
                }
            }),
        )
}

fn inputs(gate: Option<NativeDpopGate>, handled: Arc<Mutex<u32>>) -> SurfaceInputs {
    SurfaceInputs {
        versions: FloraVersionResponse::build(None, None),
        modules: module_router(handled),
        internal_modules: Router::new(),
        native_modules: Router::new(),
        client_version: MinClientVersion::default(),
        client_ip: ClientIpResolver::from_config(&FloraConfig::default()),
        cors: None,
        upstream: None,
        service_guard: None,
        dpop: gate,
    }
}

fn enforced(
    handled: Arc<Mutex<u32>>,
    verifier: Arc<RecordingVerifier>,
) -> (Router, Arc<RecordingVerifier>, Arc<Mutex<u32>>) {
    let port: Arc<dyn DpopProofVerifier> = verifier.clone();
    let router = inputs(
        Some(NativeDpopGate::enforced(port, bound_resolver())),
        handled.clone(),
    )
    .build(ListenerKind::Native);
    (router, verifier, handled)
}

fn enforced_with(
    handled: Arc<Mutex<u32>>,
    verifier: Arc<RecordingVerifier>,
    access_binding: Arc<dyn AccessTokenBindingResolver>,
) -> Router {
    let port: Arc<dyn DpopProofVerifier> = verifier;
    inputs(
        Some(NativeDpopGate::enforced(port, access_binding)),
        handled,
    )
    .build(ListenerKind::Native)
}

async fn call(
    router: &Router,
    method: Method,
    path: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, Option<String>, serde_json::Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .header("host", "api.flora-s.net");
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response = router
        .clone()
        .oneshot(builder.body(Body::empty()).expect("request"))
        .await
        .expect("response");
    let status = response.status();
    let challenge = response
        .headers()
        .get("www-authenticate")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = axum::body::to_bytes(response.into_body(), 8192)
        .await
        .expect("body");
    let body = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    };
    (status, challenge, body)
}

#[tokio::test]
async fn plain_bearer_is_rejected_and_never_reaches_the_route() {
    let handled = Arc::new(Mutex::new(0));
    let (router, _, handled) = enforced(handled, Arc::default());

    let (status, challenge, body) = call(
        &router,
        Method::POST,
        "/fscp/epoch-check",
        &[("authorization", "Bearer token")],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        challenge.as_deref(),
        Some("DPoP algs=\"ES256\", error=\"invalid_dpop_proof\"")
    );
    assert_eq!(body["error"], "auth.dpop.bearer_rejected");
    assert_eq!(*handled.lock().expect("counter"), 0, "upstream не звался");
}

#[tokio::test]
async fn proof_is_checked_with_method_url_and_token() {
    let handled = Arc::new(Mutex::new(0));
    let (router, verifier, handled) = enforced(handled, Arc::default());

    let (status, _, _) = call(
        &router,
        Method::POST,
        "/fscp/epoch-check?x=1",
        &[
            ("authorization", "DPoP access-token"),
            ("dpop", "proof-value"),
            ("x-forwarded-proto", "http"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(*handled.lock().expect("counter"), 1);

    let seen = verifier.seen.lock().expect("seen");
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].proof, "proof-value");
    assert_eq!(seen[0].method, "POST");
    // `htu` — scheme/host/path без query; `ath` считается middleware-ом из токена.
    assert_eq!(seen[0].url, "http://api.flora-s.net/fscp/epoch-check");
    assert_eq!(seen[0].access_token.as_deref(), Some("access-token"));
    // Резолвер вернул bound-токен: `cnf.jkt` передаётся верификатору.
    assert_eq!(seen[0].expected_jkt.as_deref(), Some(BOUND_JKT));
}

#[tokio::test]
async fn token_without_proof_is_rejected_with_the_required_code() {
    let handled = Arc::new(Mutex::new(0));
    let (router, verifier, handled) = enforced(handled, Arc::default());

    let (status, _, body) = call(
        &router,
        Method::GET,
        "/api/feed",
        &[("authorization", "DPoP access-token")],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "auth.dpop.proof_required");
    assert!(verifier.seen.lock().expect("seen").is_empty());
    assert_eq!(*handled.lock().expect("counter"), 0);
}

#[tokio::test]
async fn anonymous_paths_keep_working_after_the_gate() {
    let handled = Arc::new(Mutex::new(0));
    let (router, verifier, handled) = enforced(handled, Arc::default());

    let (status, _, _) = call(&router, Method::GET, "/api/feed", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(*handled.lock().expect("counter"), 1);
    assert!(verifier.seen.lock().expect("seen").is_empty());
}

#[tokio::test]
async fn refresh_style_proof_without_authorization_is_verified_without_ath() {
    let handled = Arc::new(Mutex::new(0));
    let (router, verifier, _) = enforced(handled, Arc::default());

    let (status, _, _) = call(
        &router,
        Method::POST,
        "/fscp/epoch-check",
        &[("dpop", "proof-value")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let seen = verifier.seen.lock().expect("seen");
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].access_token, None);
}

#[tokio::test]
async fn verifier_failure_maps_to_a_stable_code() {
    let handled = Arc::new(Mutex::new(0));
    let verifier = Arc::new(RecordingVerifier::default());
    *verifier.result.lock().expect("result") = Some(Err(DpopVerificationError::AthMismatch));
    let (router, _, handled) = enforced(handled, verifier);

    let (status, _, body) = call(
        &router,
        Method::GET,
        "/api/feed",
        &[("authorization", "DPoP access-token"), ("dpop", "proof")],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "auth.dpop.ath_mismatch");
    assert_eq!(*handled.lock().expect("counter"), 0);
}

#[tokio::test]
async fn pre_gate_native_behavior_is_unchanged() {
    let handled = Arc::new(Mutex::new(0));
    let router = inputs(None, handled.clone()).build(ListenerKind::Native);

    // Plain Bearer допускается до гейта.
    let (status, _, _) = call(
        &router,
        Method::POST,
        "/fscp/epoch-check",
        &[("authorization", "Bearer token")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(*handled.lock().expect("counter"), 1);

    // Rate-limit native epoch-check не меняется: 60/мин на IP, дальше 429.
    let mut limited = 0;
    for _ in 0..70 {
        let (status, _, _) = call(
            &router,
            Method::POST,
            "/fscp/epoch-check",
            &[("authorization", "Bearer token")],
        )
        .await;
        if status == StatusCode::TOO_MANY_REQUESTS {
            limited += 1;
        }
    }
    assert!(limited > 0, "pre-gate rate-limit должен срабатывать");
}

#[tokio::test]
async fn dpop_gate_precedes_the_client_version_hint_for_authenticated_requests() {
    // Гейт монтируется после gateway-fallback (иначе proxied-пути не гейтились бы),
    // поэтому для аутентифицированного запроса он видит его раньше `MinClientVersion`.
    // Анонимный устаревший клиент по-прежнему получает 426 с подсказкой обновления.
    let handled = Arc::new(Mutex::new(0));
    let verifier: Arc<RecordingVerifier> = Arc::default();
    let mut inputs = inputs(
        Some(NativeDpopGate::enforced(verifier, bound_resolver())),
        handled.clone(),
    );
    inputs.client_version = MinClientVersion(Some("1.2.0".to_string()));
    let router = inputs.build(ListenerKind::Native);

    let (status, _, body) = call(
        &router,
        Method::GET,
        "/api/feed",
        &[
            ("x-flora-client", "android/1.0.0"),
            ("authorization", "Bearer t"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "auth.dpop.bearer_rejected");
    assert_eq!(*handled.lock().expect("counter"), 0);

    let (status, _, _) = call(
        &router,
        Method::GET,
        "/api/feed",
        &[("x-flora-client", "android/1.0.0")],
    )
    .await;
    assert_eq!(status, StatusCode::UPGRADE_REQUIRED);
    assert_eq!(*handled.lock().expect("counter"), 0);
}

#[tokio::test]
async fn gateway_fallback_is_gated_before_the_upstream_call() {
    // Гейт монтируется снаружи gateway-fallback: без него запрос ушёл бы в .NET
    // (мёртвый upstream → 502), с ним — 401 до вызова upstream.
    let handled = Arc::new(Mutex::new(0));
    let verifier: Arc<RecordingVerifier> = Arc::default();
    let mut inputs = inputs(
        Some(NativeDpopGate::enforced(verifier, bound_resolver())),
        handled,
    );
    inputs.upstream = Some(DotnetUpstream::parse("http://127.0.0.1:1").expect("upstream"));
    let router = inputs.build(ListenerKind::Native);

    let (status, _, body) = call(
        &router,
        Method::GET,
        "/api/dotnet-only",
        &[("authorization", "Bearer t")],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "auth.dpop.bearer_rejected");

    // Анонимный запрос по-прежнему уходит в upstream (здесь мёртвый — 502).
    let (status, _, _) = call(&router, Method::GET, "/api/dotnet-only", &[]).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn bound_token_is_checked_against_its_cnf_jkt() {
    // Владелец токена с правильным ключом проходит, и `expected_jkt` доезжает до
    // верификатора (иначе `cnf.jkt` не проверялся бы вовсе).
    let handled = Arc::new(Mutex::new(0));
    let verifier: Arc<RecordingVerifier> = Arc::default();
    let router = enforced_with(handled, verifier.clone(), bound_resolver());

    let (status, _, _) = call(
        &router,
        Method::GET,
        "/api/feed",
        &[("authorization", "DPoP access-token"), ("dpop", "proof")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let seen = verifier.seen.lock().expect("seen");
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].expected_jkt.as_deref(), Some(BOUND_JKT));
}

#[tokio::test]
async fn bound_token_with_a_foreign_key_is_rejected() {
    // Stolen access token + собственный ключ атакующего: proof сам по себе валиден,
    // но `jkt` не совпадает с `cnf.jkt` → отказ.
    let handled = Arc::new(Mutex::new(0));
    let verifier: Arc<RecordingVerifier> = Arc::default();
    *verifier.result.lock().expect("result") = Some(Err(DpopVerificationError::JktMismatch));
    let router = enforced_with(handled.clone(), verifier, bound_resolver());

    let (status, _, body) = call(
        &router,
        Method::GET,
        "/api/feed",
        &[("authorization", "DPoP stolen-token"), ("dpop", "proof")],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "auth.dpop.jkt_mismatch");
    assert_eq!(*handled.lock().expect("counter"), 0);
}

#[tokio::test]
async fn unbound_token_is_rejected_only_after_the_gate() {
    let handled = Arc::new(Mutex::new(0));
    let verifier: Arc<RecordingVerifier> = Arc::default();
    let router = enforced_with(handled.clone(), verifier.clone(), unbound_resolver());

    let (status, _, body) = call(
        &router,
        Method::GET,
        "/api/feed",
        &[("authorization", "DPoP legacy-token"), ("dpop", "proof")],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"], "auth.dpop.access_token_unbound");
    assert!(verifier.seen.lock().expect("seen").is_empty());
    assert_eq!(*handled.lock().expect("counter"), 0);

    // Pre-gate: того же unbound-токена гейт не касается.
    let pre_gate = inputs(None, handled).build(ListenerKind::Native);
    let (status, _, _) = call(
        &pre_gate,
        Method::GET,
        "/api/feed",
        &[("authorization", "Bearer legacy-token")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn unavailable_replay_cache_is_503() {
    let handled = Arc::new(Mutex::new(0));
    let verifier: Arc<RecordingVerifier> = Arc::default();
    *verifier.result.lock().expect("result") = Some(Err(DpopVerificationError::CacheUnavailable));
    let router = enforced_with(handled, verifier, bound_resolver());

    let (status, _, body) = call(
        &router,
        Method::GET,
        "/api/feed",
        &[("authorization", "DPoP access-token"), ("dpop", "proof")],
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["error"], "auth.dpop.replay_cache_unavailable");
}

#[tokio::test]
async fn shell_listener_is_not_gated() {
    let handled = Arc::new(Mutex::new(0));
    let gate = NativeDpopGate::enforced(Arc::new(RecordingVerifier::default()), bound_resolver());
    let router = inputs(Some(gate), handled.clone()).build(ListenerKind::Shell);

    let (status, _, _) = call(
        &router,
        Method::POST,
        "/fscp/epoch-check",
        &[("authorization", "Bearer token")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(*handled.lock().expect("counter"), 1);
}

#[tokio::test]
async fn gate_does_not_leak_internal_http_semantics() {
    // Внутренние пути на native listener-е остаются `404` и не требуют proof.
    let handled = Arc::new(Mutex::new(0));
    let (router, verifier, _) = enforced(handled, Arc::default());
    let (status, _, _) = call(&router, Method::GET, "/_internal/media/sign", &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(verifier.seen.lock().expect("seen").is_empty());
}
