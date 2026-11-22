//! Точка входа Rust-хоста Flora. С Фазы 0 — единая точка входа за nginx:
//! нативно отвечает на `/`, `/health`, `/version`, остальное прозрачно проксирует
//! в .NET (architecture.md §5.1). Откат — флип nginx обратно на .NET.
//!
//! P4-4: два listener-а с общим graceful shutdown. `Api:Listen` (shell-facing)
//! остаётся основным; `Api:NativeListen` — opt-in native public listener без CORS
//! и без `/_internal/*` (`next-architecture.md` §9).

use std::net::SocketAddr;
use std::time::Duration;

use flora_api::{build_host, listener_addrs, versions::FloraVersionResponse};
use tokio::sync::watch;

/// Долгоживущие SSE-стримы не завершаются сами: после сигнала даём 15 секунд
/// на дренаж и выходим (systemd добьёт при необходимости).
const DRAIN_DEADLINE: Duration = Duration::from_secs(15);

fn main() -> anyhow::Result<()> {
    init_tracing();

    let cfg = flora_api::host_config::load_host_config()?;
    let versions = FloraVersionResponse::from_process_env();
    let (addr, native_addr) = listener_addrs(&cfg)?;
    let upstream_configured = cfg.get_non_empty("Gateway:DotnetUpstream").is_some();

    tracing::info!(
        environment = cfg.environment(),
        listen = %addr,
        native_listen = native_addr.map(|native| native.to_string()),
        gateway_fallback = upstream_configured,
        version = env!("CARGO_PKG_VERSION"),
        "flora-api запускается",
    );
    if !upstream_configured {
        tracing::warn!(
            "Gateway:DotnetUpstream не задан — непойманные маршруты будут отвечать 404 \
             (до Фазы 5 в проде это ошибка конфигурации)",
        );
    }

    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let host = build_host(&cfg, versions).await?;
            let worker_handles = host.worker_handles;
            let native = match (native_addr, host.native_router) {
                (Some(addr), Some(router)) => Some((addr, router)),
                (None, None) => None,
                _ => anyhow::bail!(
                    "native listener: адрес Api:NativeListen и роутер собраны несовместно"
                ),
            };
            let result = serve_all(addr, host.router, native).await;
            for h in worker_handles {
                h.abort();
            }
            result
        })
}

/// Поднимает оба listener-а на уже собранных роутерах и ждёт их завершения.
async fn serve_all(
    shell_addr: SocketAddr,
    shell: axum::Router,
    native: Option<(SocketAddr, axum::Router)>,
) -> anyhow::Result<()> {
    let shell_listener = tokio::net::TcpListener::bind(shell_addr).await?;
    tracing::info!(
        listen = %shell_listener.local_addr()?,
        kind = "shell-facing",
        "flora-api принимает подключения"
    );
    let native_listener = match &native {
        Some((addr, _)) => {
            let listener = tokio::net::TcpListener::bind(addr).await?;
            tracing::info!(
                listen = %listener.local_addr()?,
                kind = "native-public",
                "flora-api принимает подключения"
            );
            Some(listener)
        }
        None => None,
    };

    // Один сигнал на процесс: оба server-а начинают дренаж одновременно.
    let (stop, rx) = watch::channel(false);
    tokio::spawn(async move {
        shutdown_signal().await;
        let _ = stop.send(true);
    });

    // ConnectInfo нужен прокси для дописывания X-Forwarded-For (§5.1).
    let shell_server = axum::serve(
        shell_listener,
        shell.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(wait_for_shutdown(rx.clone()));

    match (native_listener, native) {
        (Some(native_listener), Some((_, native))) => {
            let native_server = axum::serve(
                native_listener,
                native.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(wait_for_shutdown(rx.clone()));
            tokio::select! {
                result = async { tokio::try_join!(shell_server, native_server) } => {
                    result.map(|_| ()).map_err(Into::into)
                }
                () = drain_deadline(rx) => Ok(()),
            }
        }
        _ => {
            tokio::select! {
                result = shell_server => result.map_err(Into::into),
                () = drain_deadline(rx) => Ok(()),
            }
        }
    }
}

async fn wait_for_shutdown(mut rx: watch::Receiver<bool>) {
    if *rx.borrow() {
        return;
    }
    let _ = rx.changed().await;
}

/// Жёсткий предел дренажа: SSE-подключения могут не закрыться сами.
async fn drain_deadline(rx: watch::Receiver<bool>) {
    wait_for_shutdown(rx).await;
    tokio::time::sleep(DRAIN_DEADLINE).await;
    tracing::warn!(
        drain_seconds = DRAIN_DEADLINE.as_secs(),
        "graceful shutdown не уложился в лимит — принудительный выход"
    );
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("установка обработчика Ctrl+C");
    };
    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("установка обработчика SIGTERM")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    tracing::info!("получен сигнал завершения — дренаж подключений");
}

/// tracing: JSON-формат вне Development (совместимо с анализом логов на VPS, §8),
/// человекочитаемый — в Development. Уровни — через RUST_LOG (default info).
fn init_tracing() {
    use tracing_subscriber::EnvFilter;

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let development = flora_shared::config::environment_name()
        .eq_ignore_ascii_case(flora_shared::config::DEVELOPMENT);

    if development {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    } else {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .json()
            .init();
    }
}
