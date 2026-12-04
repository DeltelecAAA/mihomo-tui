//! Entry point: argument parsing, startup order and shutdown.

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    mihomo_tui::cli::run().await
}
