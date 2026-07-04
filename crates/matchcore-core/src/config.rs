//! Engine configuration.

use std::time::Duration;

/// Tunables for the exchange engine. All fields have production-sane defaults.
#[derive(Debug, Clone, Copy)]
pub struct EngineConfig {
    /// Inbound command rate-limit bucket capacity (burst).
    pub rate_limit_capacity: f64,
    /// Inbound command refill rate (commands per second, sustained).
    pub rate_limit_per_sec: f64,
    /// Maximum quantity a single order may request (risk gate).
    pub max_order_quantity: u64,
    /// Maximum notional (price*quantity) a single order may carry (risk gate).
    pub max_order_notional: u128,
    /// Deadline for a single write-ahead-log append.
    pub wal_append_timeout: Duration,
}

impl Default for EngineConfig {
    fn default() -> Self {
        EngineConfig {
            rate_limit_capacity: 50_000.0,
            rate_limit_per_sec: 50_000.0,
            max_order_quantity: 1_000_000,
            max_order_notional: 1_000_000_000_000,
            wal_append_timeout: Duration::from_millis(500),
        }
    }
}
