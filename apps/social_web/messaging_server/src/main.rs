//! Thin messaging-origin binary (`P6-2`): `/messages`, route-group assets and
//! health only. The auth edge and the `/api/messaging/*` proxy stay on the shell.

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    social_messaging_server::serve_from_env().await
}
