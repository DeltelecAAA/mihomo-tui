//! Windowless entry point: the binary Task Scheduler starts at login.
//!
//! The same program as `mihomo-tui`, built as a GUI-subsystem executable so that
//! starting it does not open a console window. Everything else (arguments,
//! startup order, exit codes) is shared with the console binary.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    mihomo_tui::cli::run_daemon_binary().await
}
