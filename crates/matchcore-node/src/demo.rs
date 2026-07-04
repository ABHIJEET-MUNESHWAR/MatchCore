//! A deterministic, dependency-free order-flow generator for demos and load
//! shaping. No RNG crate: a small linear-congruential generator gives
//! reproducible pseudo-variety so runs are byte-identical.

use std::sync::Arc;

use matchcore_core::{EngineConfig, ExchangeEngine};
use matchcore_resilience::SystemClock;
use matchcore_types::{
    ids::{ClientId, Price, Quantity, Symbol},
    Command, NewOrder, OrderType, Side, TimeInForce,
};

use crate::startup::build_engine;

/// A reproducible pseudo-random source.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        // Numerical Recipes constants.
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 16
    }
}

/// Run `count` synthetic orders through an engine and return it for inspection.
///
/// The flow oscillates buy/sell around a mid price so it produces a realistic
/// mix of resting orders and crossing trades.
pub async fn run_demo(count: u64) -> Arc<ExchangeEngine<SystemClock>> {
    let bundle = build_engine(EngineConfig::default());
    let engine = bundle.engine;
    let symbol = Symbol::new("SOL-USDC").expect("valid symbol");
    let mut rng = Lcg(0x1234_5678_9abc_def0);

    for i in 0..count {
        let side = if i % 2 == 0 { Side::Buy } else { Side::Sell };
        let jitter = rng.next() % 5;
        let base = 1_000;
        let price = match side {
            Side::Buy => base + jitter,
            Side::Sell => base + 1 + jitter,
        };
        let qty = 1 + (rng.next() % 10);
        let client = ClientId::new(format!("acct-{}", i % 8)).expect("valid client");
        let order = NewOrder::new(
            client,
            symbol.clone(),
            side,
            OrderType::Limit,
            Some(Price::new(price).expect("nonzero price")),
            Quantity::new(qty).expect("nonzero qty"),
            TimeInForce::Gtc,
        )
        .expect("valid order");
        let _ = engine.submit(Command::Place(order)).await;
    }

    engine
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn demo_is_deterministic() {
        let a = run_demo(200).await.stats().await;
        let b = run_demo(200).await.stats().await;
        assert_eq!(a.commands_sequenced, b.commands_sequenced);
        assert_eq!(a.trades, b.trades);
        assert_eq!(a.traded_notional, b.traded_notional);
        assert!(a.commands_sequenced > 0);
    }
}
