pub mod app;
pub mod attention;
#[cfg(feature = "bench-trace")]
mod bench_trace;
pub mod cli;
pub mod config;
pub mod domain;
mod github_queue;
mod operation;
pub mod projection;
pub mod reports;
pub mod rex;
pub mod scratchpad;
pub mod slt_ui;
pub mod state;
mod theme;
pub mod ui;
pub mod wire;
