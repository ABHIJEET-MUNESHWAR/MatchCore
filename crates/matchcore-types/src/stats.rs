//! Aggregate exchange statistics for the CQRS read model.

use serde::{Deserialize, Serialize};

/// A point-in-time snapshot of exchange-wide counters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangeStats {
    /// Commands accepted by the sequencer.
    pub commands_sequenced: u64,
    /// Orders placed into the book.
    pub orders_accepted: u64,
    /// Orders rejected.
    pub orders_rejected: u64,
    /// Orders cancelled.
    pub orders_cancelled: u64,
    /// Trades executed.
    pub trades: u64,
    /// Total traded notional (price*quantity, ticks-lots).
    pub traded_notional: u128,
}

impl ExchangeStats {
    /// Fraction of orders that were accepted (0.0 when none seen).
    #[must_use]
    pub fn acceptance_rate(&self) -> f64 {
        let total = self.orders_accepted + self.orders_rejected;
        if total == 0 {
            0.0
        } else {
            self.orders_accepted as f64 / total as f64
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acceptance_rate_handles_empty() {
        let mut s = ExchangeStats::default();
        assert_eq!(s.acceptance_rate(), 0.0);
        s.orders_accepted = 3;
        s.orders_rejected = 1;
        assert_eq!(s.acceptance_rate(), 0.75);
    }
}
