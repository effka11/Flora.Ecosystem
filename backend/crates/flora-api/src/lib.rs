//! Хост Flora (порт `Flora.API`): конфиг, tracing, нативные маршруты, gateway-fallback.
//! Бизнес-логика запрещена (AGENTS.md) — только маршрутизация, middleware и композиция.

pub mod access_log;
pub mod client_ip;
pub mod client_version;
pub mod host_config;
pub mod proxy;
pub mod rate_limit;
pub mod routes;
pub mod versions;

use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use flora_shared::config::FloraConfig;
use tower_http::cors::{AllowHeaders, AllowMethods, AllowOrigin, CorsLayer};

/// Собирает хост: роутер + фоновые задачи (Music workers, Verification gRPC).
pub struct BuiltHost {
    pub router: Router,
    pub worker_handles: Vec<flora_social::BackgroundHandle>,
}

/// Собирает полный роутер хоста. PgPool — при Music/Auth ServeNative и/или Verification gRPC.
///
/// Если пул нужен, но недоступен, хост не стартует: иначе все нативные модули уходят
/// в офлайн и сервис отвечает 404 на бизнес-маршруты, оставаясь "healthy" для systemd.
pub async fn build_host(
    cfg: &FloraConfig,
    versions: versions::FloraVersionResponse,
) -> anyhow::Result<BuiltHost> {
    let pool = if flora_social::host_needs_pool(cfg) {
        Some(
            connect_with_retry("PgPool для native-модулей", || {
                flora_social::connect_pool(cfg)
            })
            .await?,
        )
    } else {
        None
    };

    let product = flora_social::compose_product(cfg, pool);
    let worker_handles = product.background;

    let mut native = routes::host_router(versions).merge(product.router).layer(
        axum::middleware::from_fn_with_state(
            client_version::MinClientVersion::from_config(cfg),
            client_version::enforce_min_client_version,
        ),
    );

    if let Some(cors) = cors_layer(cfg) {
        native = native.layer(cors);
    }

    let routed = match proxy::DotnetUpstream::from_config(cfg) {
        Some(upstream) => native.fallback_service(proxy::proxy_service(upstream)),
        None => native,
    };
    let client_ip_resolver = client_ip::ClientIpResolver::from_config(cfg);
    Ok(BuiltHost {
        router: routed
            // Rate-limit читает `ClientIp`, который кладёт следующий (внешний) слой.
            .layer(axum::middleware::from_fn_with_state(
                rate_limit::EpochCheckRateLimit::default(),
                rate_limit::epoch_check_fixed_window,
            ))
            .layer(axum::middleware::from_fn_with_state(
                client_ip_resolver,
                client_ip::normalize_client_ip,
            ))
            .layer(axum::middleware::from_fn(access_log::access_log)),
        worker_handles,
    })
}

/// Подключение к БД с повторами: при старте системы PostgreSQL может подниматься
/// позже хоста (unattended-upgrade рестартит оба юнита без гарантии порядка).
const POOL_CONNECT_ATTEMPTS: u32 = 12;
const POOL_CONNECT_BACKOFF: Duration = Duration::from_millis(500);
const POOL_CONNECT_MAX_BACKOFF: Duration = Duration::from_secs(5);

async fn connect_with_retry<T, F, Fut>(what: &str, mut connect: F) -> anyhow::Result<T>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, String>>,
{
    let mut last_error = String::new();
    for attempt in 1..=POOL_CONNECT_ATTEMPTS {
        match connect().await {
            Ok(value) => return Ok(value),
            Err(error) => {
                last_error = error;
                if attempt < POOL_CONNECT_ATTEMPTS {
                    let delay = POOL_CONNECT_BACKOFF
                        .saturating_mul(attempt)
                        .min(POOL_CONNECT_MAX_BACKOFF);
                    tracing::warn!(
                        attempt,
                        delay_ms = delay.as_millis() as u64,
                        error = %last_error,
                        "{what} недоступен — повтор подключения"
                    );
                    tokio::time::sleep(delay).await;
                }
            }
        }
    }
    anyhow::bail!(
        "flora-api: не удалось открыть {what} после {POOL_CONNECT_ATTEMPTS} попыток: {last_error}"
    )
}

/// Обратная совместимость тестов/вызовов без workers.
pub async fn build_router(
    cfg: &FloraConfig,
    versions: versions::FloraVersionResponse,
) -> anyhow::Result<Router> {
    Ok(build_host(cfg, versions).await?.router)
}

fn cors_layer(cfg: &FloraConfig) -> Option<CorsLayer> {
    let origins = cfg.get_string_array("FloraWeb:CorsOrigins");
    if origins.is_empty() {
        return None;
    }
    let parsed: Vec<http::HeaderValue> = origins.iter().filter_map(|o| o.parse().ok()).collect();
    Some(
        CorsLayer::new()
            .allow_origin(AllowOrigin::list(parsed))
            .allow_methods(AllowMethods::mirror_request())
            .allow_headers(AllowHeaders::mirror_request())
            .allow_credentials(true),
    )
}

pub fn listen_addr(cfg: &FloraConfig) -> anyhow::Result<SocketAddr> {
    let raw = cfg
        .get_non_empty("Gateway:Listen")
        .unwrap_or("127.0.0.1:5290");
    raw.parse()
        .map_err(|e| anyhow::anyhow!("Gateway:Listen '{raw}' не является адресом host:port: {e}"))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// Старт хоста не должен падать от транзиентной недоступности БД (гонка с PostgreSQL).
    #[tokio::test]
    async fn connect_with_retry_succeeds_after_transient_failure() {
        let attempts = Arc::new(AtomicU32::new(0));
        let counter = Arc::clone(&attempts);

        let value = super::connect_with_retry("PgPool", move || {
            let counter = Arc::clone(&counter);
            async move {
                let attempt = counter.fetch_add(1, Ordering::SeqCst) + 1;
                if attempt < 3 {
                    Err(format!("попытка {attempt}"))
                } else {
                    Ok(attempt)
                }
            }
        })
        .await
        .expect("третья попытка успешна");

        assert_eq!(value, 3);
        assert_eq!(attempts.load(Ordering::SeqCst), 3);
    }
}
