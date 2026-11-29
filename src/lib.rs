// Context-store, dependency-ranking and project-graph source is retained on disk;
// the terminal delegates those responsibilities to native T3.
pub mod app;
pub mod attention;
pub mod cli;
pub mod config;
pub mod domain;
mod operation;
pub mod projection;
pub mod reports;
pub mod slt_ui;
pub mod state;
pub mod ui;
pub mod wire;
