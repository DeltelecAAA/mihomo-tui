//! A Clash-like terminal interface for the [mihomo] core.
//!
//! The crate is split into layers that can be tested without a terminal:
//!
//! * [`model`] — the data the app shows: proxies, groups, connections, logs.
//! * [`api`] — a small client for the core's REST API.
//! * [`profile`] / [`subscription`] — subscription storage and downloads.
//! * [`runtime_config`] — turns a subscription into the config the core runs.
//! * [`core_process`] — spawns and supervises the core binary.
//! * [`controller`] — owns all of the above and turns [`protocol::Command`]s
//!   into [`protocol::Event`]s.
//! * [`app`] / [`ui`] — the state machine and its ratatui rendering.
//! * [`tui`] — terminal setup and the event loop that binds the two together.
//!
//! The UI never performs I/O: it sends commands and renders events, which keeps
//! a slow network call from freezing the interface and lets the whole state
//! machine be tested with a synthetic event stream.
//!
//! [mihomo]: https://github.com/MetaCubeX/mihomo

pub mod api;
pub mod app;
pub mod autostart;
pub mod cli;
pub mod clipboard;
pub mod controller;
pub mod core_log;
pub mod core_process;
pub mod daemon;
pub mod doctor;
pub mod geodata;
pub mod i18n;
pub mod input;
pub mod ipinfo;
pub mod logging;
pub mod model;
pub mod ownership;
pub mod paths;
pub mod ports;
pub mod privilege;
pub mod profile;
pub mod protocol;
pub mod runtime_config;
pub mod settings;
pub mod subscription;
pub mod system_proxy;
pub mod tui;
pub mod ui;

#[cfg(windows)]
pub mod win_job;
