//! Партиция listener/route `flora-api` — спецификация-as-test для P4-2a/P4-4.
//!
//! Канон: `next-architecture.md` §0.5 «Native edge» / «`flora-api` isolation», §9
//! «Listener/route partition», §9.2–§9.3; `documents/media/signed-urls.md` §4.1 (native
//! media sign); `documents/security/web-upstream-trust.md` §2 (internal upstream routes).
//!
//! Тест фиксирует **карту** партиции, не готовую маршрутизацию: сегодня ни одна из
//! четырёх семей не подключена в `routes::host_router`, поэтому все её пути отвечают 404.
//! Это и есть утверждение «семья объявлена, маршрут ещё не проведён». Когда P4-2a
//! (shell/auth edge) и P4-4 (media/SSE/proxy) начнут подключать эти маршруты, ожидание
//! 404 в `unwired_families_are_not_served_yet` обязано быть переписано на реальные
//! статусы в том же коммите: тест краснеет, пока правка не сделана, и зелёным по
//! инерции не остаётся.

use axum::Router;
use axum::body::Body;
use flora_api::routes::host_router;
use flora_api::versions::FloraVersionResponse;
use http::{Method, Request, StatusCode};
use tower::util::ServiceExt;

/// Семья маршрутов в терминах партиции listener-ов (§9 «Listener/route partition»).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RouteFamily {
    /// Browser через shell: Bearer-only после W7a; cookie-fallback допустим только пока
    /// маршрут shell-facing и изолирован от browser-пути.
    BrowserFacing,
    /// Служебные маршруты shell → `flora-api`: service JWT (`aud=flora-api-internal`),
    /// TTL ≤ 5 min; на native listener отсутствуют.
    ShellFacingInternal,
    /// Mobile/Desktop напрямую: DPoP-bound Bearer после W9a, rate-limit/abuse controls;
    /// internal-маршруты здесь не публикуются.
    NativePublic,
    /// `/_internal/*` на native public listener — 404/403, media-byte route не публикуется.
    NativeForbidden,
}

/// Public API браузера в обход shell не существует: shell — единственная browser auth edge.
const BROWSER_FACING: &[&str] = &["/api/auth/login", "/api/feed"];

/// shell-only: `/_internal/upstream/*` (read-only data plane) + media sign + epoch-check proxy.
const SHELL_FACING_INTERNAL: &[&str] = &[
    "/_internal/upstream/feed",
    "/_internal/media/sign",
    "/_internal/fscp/epoch-check",
    "/api/fscp/epoch-check",
];

/// Native public listener: `/fscp/epoch-check` — публичный native route, не internal (§9.3).
const NATIVE_PUBLIC: &[&str] = &["/fscp/epoch-check", "/media/sign"];

/// FSCP epoch-check уже проведён в роутер `flora-messaging` (P2-S1b): `POST` на обоих
/// путях. Runtime listener split — P4-2a, поэтому `host_router` (без module-роутеров)
/// их пока не обслуживает; wiring закреплён тестом `flora-messaging::http`.
const WIRED_EPOCH_CHECK: &[&str] = &["/_internal/fscp/epoch-check", "/fscp/epoch-check"];

/// Представители `/_internal/*`, которые native listener обязан отвергать (404/403).
const NATIVE_FORBIDDEN: &[&str] = &[
    "/_internal/upstream/feed",
    "/_internal/media/sign",
    "/_internal/fscp/epoch-check",
    "/_internal/media/bytes/cnt_fixture",
    "/_internal/keys/upstream",
];

/// Все внутренние пути живут под префиксом `/_internal/` (§2 web-upstream-trust).
const NATIVE_FORBIDDEN_PREFIX: &str = "/_internal/";

/// Нативная публичная поверхность, уже подключённая в `host_router`.
const NATIVE_PUBLIC_SCAFFOLD: &[&str] = &["/", "/health", "/version"];

impl RouteFamily {
    const ALL: [RouteFamily; 4] = [
        RouteFamily::BrowserFacing,
        RouteFamily::ShellFacingInternal,
        RouteFamily::NativePublic,
        RouteFamily::NativeForbidden,
    ];

    fn paths(self) -> &'static [&'static str] {
        match self {
            RouteFamily::BrowserFacing => BROWSER_FACING,
            RouteFamily::ShellFacingInternal => SHELL_FACING_INTERNAL,
            RouteFamily::NativePublic => NATIVE_PUBLIC,
            RouteFamily::NativeForbidden => NATIVE_FORBIDDEN,
        }
    }
}

/// `host_router` без gateway-fallback и без БД: чистая нативная поверхность.
fn native_router() -> Router {
    host_router(FloraVersionResponse::build(None, None))
}

/// Пустые массивы сделали бы проверки ниже вакуумными — это защита от ложной зелени.
#[test]
fn every_family_declares_paths() {
    for family in RouteFamily::ALL {
        assert!(!family.paths().is_empty(), "{family:?} не содержит путей");
    }
}

/// Семья — это ровно один listener-контур: пересечение семей сделало бы partition неоднозначным.
#[test]
fn families_are_disjoint() {
    let listener_families = [
        RouteFamily::BrowserFacing,
        RouteFamily::ShellFacingInternal,
        RouteFamily::NativePublic,
    ];
    for (index, left) in listener_families.iter().enumerate() {
        for right in &listener_families[index + 1..] {
            for path in left.paths() {
                assert!(
                    !right.paths().contains(path),
                    "{path} объявлен в двух семьях одновременно: {left:?} и {right:?}"
                );
            }
        }
    }

    for path in NATIVE_PUBLIC {
        assert!(
            !NATIVE_FORBIDDEN.contains(path),
            "native public {path} не может быть и запрещённым internal-путём"
        );
        assert!(
            !path.starts_with(NATIVE_FORBIDDEN_PREFIX),
            "native public {path} не может жить под {NATIVE_FORBIDDEN_PREFIX}"
        );
    }

    for path in NATIVE_FORBIDDEN {
        assert!(
            path.starts_with(NATIVE_FORBIDDEN_PREFIX),
            "запрещённый на native listener путь {path} обязан быть под {NATIVE_FORBIDDEN_PREFIX}"
        );
    }
}

/// Повторная фиксация listener-контура после wiring P2-S1b: пути остаются в своих семьях.
#[test]
fn epoch_check_listener_families_are_fixed() {
    assert!(SHELL_FACING_INTERNAL.contains(&"/_internal/fscp/epoch-check"));
    assert!(!NATIVE_PUBLIC.contains(&"/_internal/fscp/epoch-check"));
    assert!(NATIVE_PUBLIC.contains(&"/fscp/epoch-check"));
    assert!(!SHELL_FACING_INTERNAL.contains(&"/fscp/epoch-check"));
    assert_eq!(WIRED_EPOCH_CHECK.len(), 2);
}

#[tokio::test]
async fn native_public_scaffold_answers_200() {
    for path in NATIVE_PUBLIC_SCAFFOLD {
        let response = native_router()
            .oneshot(Request::builder().uri(*path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "GET {path}");
    }
}

/// Семьи объявлены спецификацией, но не проведены в `host_router`: 404, а не 405/401/403 —
/// признак того, что маршрута нет вовсе. FSCP epoch-check проведён в module-роутер
/// (P2-S1b) и здесь пропускается; остальное переписывается вместе с подключением (P4-2a/P4-4).
#[tokio::test]
async fn unwired_families_are_not_served_yet() {
    for family in RouteFamily::ALL {
        for path in family.paths() {
            if WIRED_EPOCH_CHECK.contains(path) {
                continue;
            }
            assert!(
                !NATIVE_PUBLIC_SCAFFOLD.contains(path),
                "{path} уже отвечает как native public scaffold — это не {family:?}"
            );
            for method in [Method::GET, Method::POST] {
                let response = native_router()
                    .oneshot(
                        Request::builder()
                            .method(method.clone())
                            .uri(*path)
                            .body(Body::empty())
                            .unwrap(),
                    )
                    .await
                    .unwrap();
                assert_eq!(
                    response.status(),
                    StatusCode::NOT_FOUND,
                    "{method} {path} ({family:?}): маршрут ещё не подключён — P4-2a/P4-4 заменяет это ожидание на реальный статус"
                );
            }
        }
    }
}
