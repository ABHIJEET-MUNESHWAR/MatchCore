//! Executed trades (fills) produced by the matching engine.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::ids::{OrderId, Price, Quantity, Sequence, Symbol};

/// A single execution between an aggressing taker and a resting maker order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trade {
    /// Monotonic trade sequence.
    pub sequence: Sequence,
    /// Instrument.
    pub symbol: Symbol,
    /// The incoming order that crossed the spread.
    pub taker_order: OrderId,
    /// The resting order that was hit.
    pub maker_order: OrderId,
    /// Execution price (always the resting maker's price).
    pub price: Price,
    /// Executed quantity.
    pub quantity: Quantity,
    /// Wall-clock execution time.
    pub executed_at: DateTime<Utc>,
}

impl Trade {
    /// The notional value of the trade in price*quantity ticks-lots.
    #[must_use]
    pub const fn notional(&self) -> u128 {
        self.price.value() as u128 * self.quantity.value() as u128
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notional_multiplies() {
        let t = Trade {
            sequence: Sequence(1),
            symbol: Symbol::new("SOL-USDC").unwrap(),
            taker_order: OrderId(2),
            maker_order: OrderId(1),
            price: Price::new(100).unwrap(),
            quantity: Quantity::new(3).unwrap(),
            executed_at: Utc::now(),
        };
        assert_eq!(t.notional(), 300);
    }
}
