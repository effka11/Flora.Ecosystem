//! Thin `social.*` shell binary (Stage 2B P4-2a scaffold).

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    flora_shell::run::serve(flora_shell::ShellPolicy::social()).await
}
