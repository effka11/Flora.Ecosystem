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

use crate::auth_upstream::ReqwestAuthUpstream;
use crate::content_upstream::ReqwestContentUpstream;
use crate::epoch_check::{ReqwestEpochUpstream, ShellState};
use crate::form_runtime::{FormFlowPort, memory_form_runtime, redis_form_runtime};
use crate::front_door::{FrontDoor, FrontDoorConfig, ReqwestFrontDoorUpstream};
use crate::kill_switch::UpstreamGate;
use crate::policy::ShellPolicy;
use crate::service_jwt::{
    SERVICE_JWT_AUDIENCE, SERVICE_JWT_TTL_SECONDS, ServiceSubject, ServiceTokenProvider,
};
use crate::sessions::{MemorySessions, SessionTokens};
use crate::upstream_context::UpstreamKeyRing;

/// Summary printed by `--check`.
#[must_use]
pub fn check_summary(policy: &ShellPolicy) -> String {
    format!(
        "{} ok: origin={} upstream={} form_token_ttl={}s epoch_limit={}/min form_rate={}/min,{}/day form_min_fill={}s service_aud={} bridge={} bridge_limit={}/min messaging_limit={} sse_limit={}/min notifications_limit={}/min profile_limit={}/min",
        policy.app.as_str(),
        policy.public_origin,
        policy.upstream_api_base,
        policy.form_token_ttl_seconds,
        policy.epoch_check_limit_per_minute,
        policy.form_rate_limit.per_minute,
        policy.form_rate_limit.per_day,
        policy.form_min_fill_seconds,
        SERVICE_JWT_AUDIENCE,
        policy.messaging_origin.as_deref().unwrap_or("off"),
        policy.bridge_limit_per_minute,
        policy.messaging_origin.as_ref().map_or_else(
            || "off".to_string(),
            |_| format!("{}/min", policy.messaging_proxy_limit_per_minute),
        ),
        policy.sse_connect_limit_per_minute,
        policy.notifications_limit_per_minute,
        policy.profile_limit_per_minute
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

    let session_store = if std::env::var("FLORA_SESSION_REDIS_URL").is_ok_and(|v| !v.is_empty()) {
        "redis"
    } else {
        "memory"
    };
    let sessions = build_sessions()?;
    let auth = Arc::new(ReqwestAuthUpstream::new(&policy.upstream_api_base)?);
    let content = Arc::new(ReqwestContentUpstream::new(&policy.upstream_api_base)?);
    let unread = Arc::new(crate::unread_upstream::ReqwestUnreadUpstream::new(
        &policy.upstream_api_base,
    )?);
    let notifications = Arc::new(
        crate::notifications_upstream::ReqwestNotificationsUpstream::new(
            &policy.upstream_api_base,
        )?,
    );
    let communities = Arc::new(
        crate::communities_upstream::ReqwestCommunitiesUpstream::new(&policy.upstream_api_base)?,
    );
    let music = Arc::new(crate::music_upstream::ReqwestMusicUpstream::new(
        &policy.upstream_api_base,
    )?);
    let feed = Arc::new(crate::feed_upstream::ReqwestFeedUpstream::new(
        &policy.upstream_api_base,
    )?);
    let profile = Arc::new(crate::profile_upstream::ReqwestProfileUpstream::new(
        &policy.upstream_api_base,
    )?);
    let people = Arc::new(crate::people_upstream::ReqwestPeopleUpstream::new(
        &policy.upstream_api_base,
    )?);
    let forms = build_forms(&policy).await?;
    let bridge_replay = build_bridge_replay(&policy).await?;
    let (hub, sse_mode) = build_sse_hub(policy.app).await?;
    let sse = crate::sse_supervisor::SseSupervisor::new(
        hub,
        Arc::new(crate::sse_upstream::ReqwestSseUpstream::new(
            &policy.upstream_api_base,
        )?),
        crate::session_guard::TokenResolver::new(
            Arc::clone(&sessions),
            Some(Arc::clone(&auth) as Arc<dyn crate::auth_upstream::AuthUpstream>),
        ),
    );
    let upstream = Arc::new(
        ReqwestEpochUpstream::new(&policy.upstream_api_base)?
            .with_service(Arc::new(service_provider(policy.app)?)),
    );
    let keys = Arc::new(UpstreamKeyRing::new(
        std::env::var("SHELL_UPSTREAM_KID").unwrap_or_else(|_| "dev-kid".to_string()),
        SigningKey::from_bytes(&seed_from_env("SHELL_UPSTREAM_SEED")?),
    )?);
    let front_door_enabled = front_door.is_some();
    let mut state = ShellState::new(policy.clone(), sessions, upstream, keys)
        .with_auth(auth)
        .with_content(content)
        .with_unread(unread)
        .with_notifications(notifications)
        .with_feed(feed)
        .with_communities(communities)
        .with_music(music)
        .with_profile(profile)
        .with_people(people)
        .with_forms(forms)
        .with_sse(sse);
    if let Some(front_door) = front_door {
        state = state.with_front_door(Arc::new(front_door));
    }
    if let Some(replay) = bridge_replay {
        state = state.with_replay(replay);
    }
    if policy.messaging_origin.is_some() {
        state = state.with_messaging(Arc::new(crate::messaging_proxy::MessagingProxy::new(
            &policy.upstream_api_base,
        )?));
    }
    if let Some(media) = crate::media_proxy::MediaProxy::new(&policy.upstream_api_base) {
        state = state.with_media(Arc::new(media));
    }
    if let Some(dev_web) = crate::dev_assets::DevWebAssets::from_env() {
        state = state.with_dev_web(Arc::new(dev_web));
    }
    let assets_summary = assets.as_ref().map_or_else(
        || "off".to_string(),
        |assets| format!("on({})", assets.build()),
    );
    let forms_summary =
        if std::env::var("FLORA_REPLAY_REDIS_URL").is_ok_and(|value| !value.is_empty()) {
            "redis"
        } else {
            "memory"
        };
    if let Some(assets) = assets {
        state = state.with_assets(Arc::new(assets));
    }

    let public_addr = listen_addr("SHELL_LISTEN", default_public_port(policy.app))?;
    let public = crate::epoch_check::public_router_with(state.clone(), pages);
    let public_listener = tokio::net::TcpListener::bind(public_addr).await?;
    println!(
        "{} shell: public http://{public_addr} upstream={} front_door={} assets={} auth=on sessions={session_store} forms={forms_summary} sse={sse_mode}",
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
    if let Ok(value) = std::env::var("SHELL_MESSAGING_ORIGIN") {
        policy.messaging_origin = if value.is_empty() { None } else { Some(value) };
    }
    if let Ok(value) = std::env::var("SHELL_BRIDGE_RATE_LIMIT") {
        policy.bridge_limit_per_minute = value.parse()?;
    }
    if let Ok(value) = std::env::var("SHELL_MESSAGING_PROXY_LIMIT") {
        policy.messaging_proxy_limit_per_minute = value.parse()?;
    }
    if let Ok(value) = std::env::var("SHELL_SSE_CONNECT_LIMIT") {
        policy.sse_connect_limit_per_minute = value.parse()?;
    }
    if let Ok(value) = std::env::var("SHELL_NOTIFICATIONS_LIMIT") {
        policy.notifications_limit_per_minute = value.parse()?;
    }
    if let Ok(value) = std::env::var("SHELL_PROFILE_LIMIT") {
        policy.profile_limit_per_minute = value.parse()?;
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

/// Session registry; a shared Redis store when `FLORA_SESSION_REDIS_URL` is set,
/// otherwise the in-memory single-node registry. A dev session from `SHELL_DEV_*`
/// is seeded when both values are set (memory mode only); rotation and logout
/// are shell-owned.
fn build_sessions() -> anyhow::Result<Arc<dyn crate::epoch_check::SessionStore>> {
    match std::env::var("FLORA_SESSION_REDIS_URL") {
        Ok(url) if !url.is_empty() => Ok(Arc::new(crate::sessions::RedisSessions::connect(&url)?)),
        _ => {
            let sessions = MemorySessions::new();
            if let (Ok(session_id), Ok(access_token)) = (
                std::env::var("SHELL_DEV_SESSION_ID"),
                std::env::var("SHELL_DEV_ACCESS_TOKEN"),
            ) && !session_id.is_empty()
                && !access_token.is_empty()
            {
                sessions.insert_with_id(
                    &session_id,
                    SessionTokens {
                        access_token,
                        refresh_token: String::new(),
                        // A seeded dev token has no upstream expiry to read; treat it as
                        // live for one session lifetime so guarded routes can use it.
                        expires_at: crate::service_jwt::unix_now()
                            + crate::sessions::SESSION_TTL_SECONDS,
                    },
                );
            }
            Ok(Arc::new(sessions))
        }
    }
}

/// Shared form flow when `FLORA_REPLAY_REDIS_URL` is set; the in-memory store
/// is single-node/dev (Redis HA is the deployment prerequisite).
async fn build_forms(policy: &ShellPolicy) -> anyhow::Result<Arc<dyn FormFlowPort>> {
    match std::env::var("FLORA_REPLAY_REDIS_URL") {
        Ok(url) if !url.is_empty() => Ok(redis_form_runtime(&url, policy.form_rate_limit).await?),
        _ => Ok(memory_form_runtime(policy.form_rate_limit)?),
    }
}

/// SSE hub with the optional cross-instance live relay.
///
/// `FLORA_SSE_REDIS_URL` turns on the shared cursor/replay window and the
/// pub/sub live relay; without it every instance keeps its own replay window
/// and fan-out (single-instance dev/staging). A reachable Redis is required at
/// startup so a half-configured deployment fails before serving traffic. The
/// default prefix is per app (`flora:social` / `flora:gov`), so two apps never
/// share cursors or relay each other's frames.
async fn build_sse_hub(
    app: crate::policy::AppId,
) -> anyhow::Result<(Arc<crate::sse::SseHub>, &'static str)> {
    match std::env::var("FLORA_SSE_REDIS_URL") {
        Ok(url) if !url.is_empty() => {
            let prefix = std::env::var("FLORA_SSE_REDIS_PREFIX")
                .unwrap_or_else(|_| format!("flora:{}", app.as_str()));
            let ttl_seconds = std::env::var("FLORA_SSE_REPLAY_TTL_SECONDS")
                .ok()
                .map(|raw| raw.parse::<u64>())
                .transpose()?
                .unwrap_or(crate::sse::SSE_REPLAY_TTL_SECONDS);
            let bus = crate::sse::RedisSseBus::connect(
                &url,
                &prefix,
                Duration::from_secs(ttl_seconds),
                crate::sse::SseLimits::default(),
            )
            .await?;
            let hub = Arc::new(crate::sse::SseHub::new().with_bus(Arc::new(bus)));
            // Detached for the process lifetime; the relay holds the hub strongly.
            let _relay = hub.attach_bus_live();
            Ok((hub, "redis"))
        }
        _ => Ok((Arc::new(crate::sse::SseHub::new()), "local")),
    }
}

/// Replay store for the origin bridge (tickets and tokens); the same Redis
/// keyspace as the forms when `FLORA_REPLAY_REDIS_URL` is set. `None` when the
/// policy has no messaging origin, so Gov never mounts the bridge routes.
async fn build_bridge_replay(
    policy: &ShellPolicy,
) -> anyhow::Result<Option<Arc<dyn crate::replay_store::ReplayStore>>> {
    if policy.messaging_origin.is_none() {
        return Ok(None);
    }
    match std::env::var("FLORA_REPLAY_REDIS_URL") {
        Ok(url) if !url.is_empty() => {
            let store = crate::replay_store::RedisReplayStore::connect(&url).await?;
            Ok(Some(Arc::new(store)))
        }
        _ => Ok(Some(Arc::new(
            crate::replay_store::InMemoryReplayStore::new(),
        ))),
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
        assert!(social.contains("bridge=https://messaging.flora-s.net"));
        assert!(social.contains("messaging_limit=600/min"));
        assert!(social.contains("sse_limit=60/min"));
        assert!(social.contains("notifications_limit=120/min"));
        assert!(social.contains("profile_limit=120/min"));
        let gov = check_summary(&ShellPolicy::gov());
        assert!(gov.starts_with("gov ok:"));
        assert!(gov.contains("form_token_ttl=3600s"));
        assert!(gov.contains("bridge=off"));
        assert!(gov.contains("messaging_limit=off"));
        assert!(gov.contains("sse_limit=60/min"));
        assert!(gov.contains("notifications_limit=120/min"));
        assert!(gov.contains("profile_limit=120/min"));
    }

    #[test]
    fn default_ports_are_distinct() {
        assert_eq!(default_public_port(crate::policy::AppId::Social), 8081);
        assert_eq!(default_public_port(crate::policy::AppId::Gov), 8082);
    }
}
