//! Thin `social.*` shell binary (Stage 2B P5-1 SSR pilot routes).

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    flora_shell::run::serve_with_pages(flora_shell::ShellPolicy::social(), social_web_server::app())
        .await
}
