//! # matchcore-node
//!
//! The composition root. Assembles the engine, in-memory adapters, market
//! advisor, and GraphQL schema into a runnable [`axum`] application, and hosts
//! the CLI (`serve` and `demo`).

#![forbid(unsafe_code)]

pub mod cli;
pub mod demo;
pub mod startup;
pub mod telemetry;

pub use cli::{Cli, Command};
pub use startup::{build_state, AppState};
