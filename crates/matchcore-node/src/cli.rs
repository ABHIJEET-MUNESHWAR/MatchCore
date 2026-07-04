//! Command-line interface.

use std::net::SocketAddr;

use clap::{Parser, Subcommand};

/// MatchCore — a deterministic CLOB exchange spine.
#[derive(Debug, Parser)]
#[command(name = "matchcore-node", version, about)]
pub struct Cli {
    /// The subcommand to run.
    #[command(subcommand)]
    pub command: Command,
}

/// Available subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Run the GraphQL server.
    Serve {
        /// Address to bind, e.g. `0.0.0.0:8080`.
        #[arg(long, env = "MATCHCORE_ADDR", default_value = "0.0.0.0:8080")]
        addr: SocketAddr,
    },
    /// Run a deterministic in-process order-flow demonstration.
    Demo {
        /// Number of orders to generate.
        #[arg(long, default_value_t = 1_000)]
        orders: u64,
    },
}
