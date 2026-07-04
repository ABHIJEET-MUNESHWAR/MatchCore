//! MatchCore node binary entry point.

use std::sync::Arc;

use clap::Parser;

use matchcore_ai::HeuristicAdvisor;
use matchcore_node::{
    cli::{Cli, Command},
    demo::run_demo,
    startup::{build_router, build_state, shutdown_signal},
    telemetry::{init_tracing, install_metrics},
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_tracing();
    let cli = Cli::parse();

    match cli.command {
        Command::Serve { addr } => {
            let metrics = install_metrics()?;
            let state = build_state(Arc::new(HeuristicAdvisor::new()), metrics);
            let router = build_router(state);
            let listener = tokio::net::TcpListener::bind(addr).await?;
            tracing::info!(%addr, "MatchCore listening");
            axum::serve(listener, router)
                .with_graceful_shutdown(shutdown_signal())
                .await?;
        }
        Command::Demo { orders } => {
            let engine = run_demo(orders).await;
            let stats = engine.stats().await;
            println!("MatchCore demo complete:");
            println!("  commands sequenced : {}", stats.commands_sequenced);
            println!("  orders accepted    : {}", stats.orders_accepted);
            println!("  orders rejected    : {}", stats.orders_rejected);
            println!("  trades executed    : {}", stats.trades);
            println!("  traded notional    : {}", stats.traded_notional);
            println!("  acceptance rate    : {:.4}", stats.acceptance_rate());
        }
    }

    Ok(())
}
