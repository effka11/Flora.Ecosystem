//! Thin-binary runtime: environment-configured public/internal listeners.
//!
//! Secrets are never printed. The dev session store is empty unless
//! `SHELL_DEV_SESSION_ID`/`SHELL_DEV_ACCESS_TOKEN` are set; the signing key is
//! read from `SHELL_UPSTREAM_SEED` (hex, 32 bytes) or generated in-process.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use ed25519_dalek::SigningKey;

use crate::epoch_check::{ReqwestEpochUpstream, SessionStore, ShellState};
use crate::front_door::{FrontDoor, FrontDoorConfig, ReqwestFrontDoorUpstream};
use crate::kill_switch::UpstreamGate;
use crate::policy::ShellPolicy;
use crate::service_jwt::{
    SERVICE_JWT_AUDIENCE, SERVICE_JWT_TTL_SECONDS, ServiceSubject, ServiceTokenProvider,
};
use crate::upstream_context::UpstreamKeyRing;

/// Summary printed by `--check`.
#[must_use]
pub fn check_summary(policy: &ShellPolicy) -> String {
    format!(
        "{} ok: origin={} upstream={} form_token_ttl={}s epoch_limit={}/min form_rate={}/min,{}/day form_min_fill={}s service_aud={}",
        policy.app.as_str(),
        policy.public_origin,
        policy.upstream_api_base,
        policy.form_token_ttl_seconds,
        policy.epoch_check_limit_per_minute,
        policy.form_rate_limit.per_minute,
        policy.form_rate_limit.per_day,
        policy.form_min_fill_seconds,
        SERVICE_JWT_AUDIENCE
    )
}

/// Runs the shell: `--check` prints a summary and exits; otherwise serves the
/// public listener and, when `SHELL_INTERNAL_LISTEN` is set, the internal one.
///
/// # Errors
///
/// Returns an error for an invalid policy, malformed environment values or a
/// listener/upstream failure.
pub async fn serve(policy: ShellPolicy) -> anyhow::Result<()> {
    serve_with_pages(policy, Router::new()).await
}

/// Runs the shell with app-specific SSR pages mounted on the public listener.
///
/// # Errors
///
/// Returns an error for an invalid policy, malformed environment values or a
/// listener/upstream failure.
pub async fn serve_with_pages(
    mut policy: ShellPolicy,
    pages: Router<ShellState>,
) -> anyhow::Result<()> {
    apply_env_overrides(&mut policy)?;
    policy.validate()?;
    // Parsed before `--check` so a malformed front-door config fails the
    // deployment preflight instead of the first browser request.
    let front_door = build_front_door(&policy)?;
    // Same for the opt-in route-group asset registry: a bad manifest or a
    // hash mismatch must stop the deployment, not one wasm request.
    let assets = build_assets()?;

    if std::env::args().any(|arg| arg == "--check") {
        println!("{}", check_summary(&policy));
        return Ok(());
    }

    let sessions = Arc::new(EnvSessions::from_env());
    let upstream = Arc::new(
        ReqwestEpochUpstream::new(&policy.upstream_api_base)?
            .with_service(Arc::new(service_provider(policy.app)?)),
    );
    let keys = Arc::new(UpstreamKeyRing::new(
        std::env::var("SHELL_UPSTREAM_KID").unwrap_or_else(|_| "dev-kid".to_string()),
        SigningKey::from_bytes(&seed_from_env("SHELL_UPSTREAM_SEED")?),
    )?);
    let front_door_enabled = front_door.is_some();
    let mut state = ShellState::new(policy.clone(), sessions, upstream, keys);
    if let Some(front_door) = front_door {
        state = state.with_front_door(Arc::new(front_door));
    }
    let assets_summary = assets.as_ref().map_or_else(
        || "off".to_string(),
        |assets| format!("on({})", assets.build()),
    );
    if let Some(assets) = assets {
        state = state.with_assets(Arc::new(assets));
    }

    let public_addr = listen_addr("SHELL_LISTEN", default_public_port(policy.app))?;
    let public = crate::epoch_check::public_router_with(state.clone(), pages);
    let public_listener = tokio::net::TcpListener::bind(public_addr).await?;
    println!(
        "{} shell: public http://{public_addr} upstream={} front_door={} assets={}",
        policy.app.as_str(),
        policy.upstream_api_base,
        if front_door_enabled { "on" } else { "off" },
        assets_summary
    );

    if let Ok(raw) = std::env::var("SHELL_INTERNAL_LISTEN") {
        let internal_addr: SocketAddr = raw.parse()?;
        let internal = crate::epoch_check::internal_router(state);
        let internal_listener = tokio::net::TcpListener::bind(internal_addr).await?;
        println!(
            "{} shell: internal http://{internal_addr}",
            policy.app.as_str()
        );
        tokio::spawn(async move {
            if let Err(error) = axum::serve(
                internal_listener,
                internal.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            {
                eprintln!("internal listener stopped: {error}");
            }
        });
    }

    axum::serve(
        public_listener,
        public.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}

fn apply_env_overrides(policy: &mut ShellPolicy) -> anyhow::Result<()> {
    if let Ok(value) = std::env::var("SHELL_PUBLIC_ORIGIN") {
        policy.public_origin = value;
    }
    if let Ok(value) = std::env::var("FLORA_API_INTERNAL_BASE") {
        policy.upstream_api_base = value;
    }
    if let Ok(value) = std::env::var("SHELL_FORM_TOKEN_TTL_SECONDS") {
        policy.form_token_ttl_seconds = value.parse()?;
    }
    if let Ok(value) = std::env::var("SHELL_EPOCH_CHECK_LIMIT") {
        policy.epoch_check_limit_per_minute = value.parse()?;
    }
    if let Ok(value) = std::env::var("SHELL_FORM_RATE_LIMIT_PER_MINUTE") {
        policy.form_rate_limit.per_minute = value.parse()?;
    }
    if let Ok(value) = std::env::var("SHELL_FORM_RATE_LIMIT_PER_DAY") {
        policy.form_rate_limit.per_day = value.parse()?;
    }
    if let Ok(value) = std::env::var("SHELL_FORM_MIN_FILL_SECONDS") {
        policy.form_min_fill_seconds = value.parse()?;
    }
    Ok(())
}

/// Opt-in route-group wasm assets; `None` when `SHELL_WASM_ASSETS_DIR` is unset.
fn build_assets() -> anyhow::Result<Option<crate::assets::WasmAssets>> {
    match std::env::var("SHELL_WASM_ASSETS_DIR") {
        Ok(dir) if !dir.is_empty() => {
            let assets = crate::assets::WasmAssets::from_dir(std::path::Path::new(&dir))?;
            Ok(Some(assets))
        }
        _ => Ok(None),
    }
}

/// Opt-in residual Next.js render path; `None` when no upstream base is set.
fn build_front_door(policy: &ShellPolicy) -> anyhow::Result<Option<FrontDoor>> {
    let Some(config) = FrontDoorConfig::from_env()? else {
        return Ok(None);
    };
    let upstream = Arc::new(ReqwestFrontDoorUpstream::new(
        Duration::from_secs(config.timeout_seconds()),
        config.max_body_bytes(),
    )?);
    Ok(Some(FrontDoor::new(
        policy,
        config,
        upstream,
        Arc::new(UpstreamGate::new()),
    )?))
}

fn listen_addr(variable: &str, default_port: u16) -> anyhow::Result<SocketAddr> {
    match std::env::var(variable) {
        Ok(value) => Ok(value.parse()?),
        Err(_) => Ok(SocketAddr::from(([127, 0, 0, 1], default_port))),
    }
}

const fn default_public_port(app: crate::policy::AppId) -> u16 {
    match app {
        crate::policy::AppId::Social => 8081,
        crate::policy::AppId::Gov => 8082,
    }
}

fn seed_from_env(variable: &str) -> anyhow::Result<[u8; 32]> {
    let mut seed = [0_u8; 32];
    match std::env::var(variable) {
        Ok(raw) if !raw.is_empty() => {
            if raw.len() != 64 || !raw.chars().all(|ch| ch.is_ascii_hexdigit()) {
                anyhow::bail!("{variable} must be 64 hex characters");
            }
            for (index, byte) in seed.iter_mut().enumerate() {
                *byte = u8::from_str_radix(&raw[index * 2..index * 2 + 2], 16)?;
            }
        }
        _ => getrandom::fill(&mut seed).map_err(|error| anyhow::anyhow!("getrandom: {error}"))?,
    }
    Ok(seed)
}

/// Shell service identity presented to `flora-api` internal routes.
fn service_provider(app: crate::policy::AppId) -> anyhow::Result<ServiceTokenProvider> {
    let ring = UpstreamKeyRing::new(
        std::env::var("SHELL_SERVICE_KID").unwrap_or_else(|_| "dev-service-kid".to_string()),
        SigningKey::from_bytes(&seed_from_env("SHELL_SERVICE_SEED")?),
    )?;
    let default_identity = format!("shell-{}", app.as_str());
    let iss = std::env::var("SHELL_SERVICE_ISS").unwrap_or_else(|_| default_identity.clone());
    let sub =
        std::env::var("SHELL_SERVICE_SUB").unwrap_or_else(|_| format!("{default_identity}-local"));
    Ok(ServiceTokenProvider::new(
        Arc::new(ring),
        ServiceSubject::new(iss, sub)?,
        SERVICE_JWT_TTL_SECONDS,
    )?)
}

struct EnvSessions {
    session_id: Option<String>,
    access_token: Option<String>,
}

impl EnvSessions {
    fn from_env() -> Self {
        Self {
            session_id: std::env::var("SHELL_DEV_SESSION_ID").ok(),
            access_token: std::env::var("SHELL_DEV_ACCESS_TOKEN").ok(),
        }
    }
}

impl SessionStore for EnvSessions {
    fn access_token(&self, session_id: &str) -> Option<String> {
        match (&self.session_id, &self.access_token) {
            (Some(expected), Some(token)) if expected == session_id => Some(token.clone()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_summary_names_app_and_policy() {
        let social = check_summary(&ShellPolicy::social());
        assert!(social.starts_with("social ok:"));
        assert!(social.contains("form_token_ttl=1800s"));
        assert!(social.contains("form_rate=10/min,100/day"));
        assert!(social.contains("form_min_fill=3s"));
        let gov = check_summary(&ShellPolicy::gov());
        assert!(gov.starts_with("gov ok:"));
        assert!(gov.contains("form_token_ttl=3600s"));
    }

    #[test]
    fn default_ports_are_distinct() {
        assert_eq!(default_public_port(crate::policy::AppId::Social), 8081);
        assert_eq!(default_public_port(crate::policy::AppId::Gov), 8082);
    }
}
