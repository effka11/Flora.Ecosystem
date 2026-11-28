//! Thin `gov.*` shell binary (Stage 2B P4-2a scaffold; W8 P6-6 full route floor).

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    flora_shell::run::serve_with_pages(flora_shell::ShellPolicy::gov(), gov_web_server::app()).await
}
