//! The pre-trade risk gate: the last check before a command mutates the book.

use matchcore_types::NewOrder;

use crate::config::EngineConfig;

/// The outcome of a pre-trade risk evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiskDecision {
    /// The order may proceed to matching.
    Accept,
    /// The order is blocked and must be rejected.
    Reject,
}

impl RiskDecision {
    /// Whether the order was accepted.
    #[must_use]
    pub const fn is_accept(self) -> bool {
        matches!(self, RiskDecision::Accept)
    }
}

/// A pluggable pre-trade risk policy. Implementations must be cheap and
/// deterministic — they run on the hot path inside the single-writer loop.
pub trait RiskGate: Send + Sync + 'static {
    /// Evaluate an order against risk limits.
    fn evaluate(&self, order: &NewOrder) -> RiskDecision;
}

/// A simple notional/quantity-cap risk gate driven by [`EngineConfig`].
#[derive(Debug, Clone, Copy)]
pub struct SimpleRiskGate {
    max_quantity: u64,
    max_notional: u128,
}

impl SimpleRiskGate {
    /// Build a gate from engine configuration.
    #[must_use]
    pub const fn new(config: &EngineConfig) -> Self {
        SimpleRiskGate {
            max_quantity: config.max_order_quantity,
            max_notional: config.max_order_notional,
        }
    }
}

impl RiskGate for SimpleRiskGate {
    fn evaluate(&self, order: &NewOrder) -> RiskDecision {
        if order.quantity.value() > self.max_quantity {
            return RiskDecision::Reject;
        }
        if let Some(price) = order.price {
            let notional = price.value() as u128 * order.quantity.value() as u128;
            if notional > self.max_notional {
                return RiskDecision::Reject;
            }
        }
        RiskDecision::Accept
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use matchcore_types::{ClientId, OrderType, Price, Quantity, Side, Symbol, TimeInForce};

    fn order(qty: u64, price: Option<u64>) -> NewOrder {
        NewOrder::new(
            ClientId::new("a").unwrap(),
            Symbol::new("X").unwrap(),
            Side::Buy,
            if price.is_some() {
                OrderType::Limit
            } else {
                OrderType::Market
            },
            price.map(|p| Price::new(p).unwrap()),
            Quantity::new(qty).unwrap(),
            TimeInForce::Gtc,
        )
        .unwrap()
    }

    #[test]
    fn accepts_within_limits() {
        let cfg = EngineConfig::default();
        let gate = SimpleRiskGate::new(&cfg);
        assert!(gate.evaluate(&order(10, Some(100))).is_accept());
    }

    #[test]
    fn rejects_oversized_quantity() {
        let cfg = EngineConfig {
            max_order_quantity: 5,
            ..EngineConfig::default()
        };
        let gate = SimpleRiskGate::new(&cfg);
        assert_eq!(gate.evaluate(&order(10, Some(1))), RiskDecision::Reject);
    }

    #[test]
    fn rejects_oversized_notional() {
        let cfg = EngineConfig {
            max_order_notional: 100,
            ..EngineConfig::default()
        };
        let gate = SimpleRiskGate::new(&cfg);
        assert_eq!(gate.evaluate(&order(10, Some(1000))), RiskDecision::Reject);
    }
}
