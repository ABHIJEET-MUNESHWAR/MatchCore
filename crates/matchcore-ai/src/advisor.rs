//! The market advisor trait and its heuristic implementation.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

/// A compact view of current market conditions handed to the advisor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketSnapshot {
    /// Best bid price in ticks (0 if the bid side is empty).
    pub best_bid: u64,
    /// Best ask price in ticks (0 if the ask side is empty).
    pub best_ask: u64,
    /// Total resting bid quantity.
    pub bid_depth: u64,
    /// Total resting ask quantity.
    pub ask_depth: u64,
    /// Trades executed in the recent window.
    pub recent_trades: u64,
}

impl MarketSnapshot {
    /// The bid/ask spread in ticks, or `None` if either side is empty.
    #[must_use]
    pub fn spread(&self) -> Option<u64> {
        if self.best_bid == 0 || self.best_ask == 0 || self.best_ask < self.best_bid {
            None
        } else {
            Some(self.best_ask - self.best_bid)
        }
    }

    /// Signed depth imbalance in the range `[-1.0, 1.0]`: positive means the
    /// bid side is heavier (buy pressure), negative means ask-heavy.
    #[must_use]
    pub fn imbalance(&self) -> f64 {
        let total = self.bid_depth + self.ask_depth;
        if total == 0 {
            0.0
        } else {
            (self.bid_depth as f64 - self.ask_depth as f64) / total as f64
        }
    }
}

/// Directional read on order-flow pressure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PressureSignal {
    /// Bid-heavy book.
    Buy,
    /// Balanced book.
    Neutral,
    /// Ask-heavy book.
    Sell,
}

impl PressureSignal {
    /// A stable wire name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            PressureSignal::Buy => "buy",
            PressureSignal::Neutral => "neutral",
            PressureSignal::Sell => "sell",
        }
    }
}

/// The advisor's output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Advice {
    /// A short natural-language summary.
    pub summary: String,
    /// The directional pressure read.
    pub signal: PressureSignal,
    /// Confidence in `[0.0, 1.0]`.
    pub confidence: f64,
}

/// A pluggable market advisor.
#[async_trait]
pub trait MarketAdvisor: Send + Sync + 'static {
    /// Produce advice for the given market snapshot.
    async fn advise(&self, snapshot: MarketSnapshot) -> Advice;
}

/// A deterministic, dependency-free advisor based on spread and imbalance.
#[derive(Debug, Clone, Copy, Default)]
pub struct HeuristicAdvisor;

impl HeuristicAdvisor {
    /// Create a heuristic advisor.
    #[must_use]
    pub const fn new() -> Self {
        HeuristicAdvisor
    }

    /// The pure decision function, exposed for reuse and testing.
    #[must_use]
    pub fn evaluate(snapshot: MarketSnapshot) -> Advice {
        let imbalance = snapshot.imbalance();
        let signal = if imbalance > 0.2 {
            PressureSignal::Buy
        } else if imbalance < -0.2 {
            PressureSignal::Sell
        } else {
            PressureSignal::Neutral
        };
        let summary = match snapshot.spread() {
            None => "One or both sides are empty; liquidity is thin.".to_string(),
            Some(spread) => format!(
                "Spread {spread} ticks, depth imbalance {imbalance:+.2} ({} pressure), {} recent trades.",
                signal.name(),
                snapshot.recent_trades
            ),
        };
        Advice {
            summary,
            signal,
            confidence: imbalance.abs().min(1.0),
        }
    }
}

#[async_trait]
impl MarketAdvisor for HeuristicAdvisor {
    async fn advise(&self, snapshot: MarketSnapshot) -> Advice {
        HeuristicAdvisor::evaluate(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spread_and_imbalance() {
        let s = MarketSnapshot {
            best_bid: 100,
            best_ask: 102,
            bid_depth: 30,
            ask_depth: 10,
            recent_trades: 5,
        };
        assert_eq!(s.spread(), Some(2));
        assert!(s.imbalance() > 0.4);
    }

    #[test]
    fn empty_side_has_no_spread() {
        let s = MarketSnapshot {
            best_bid: 0,
            best_ask: 100,
            bid_depth: 0,
            ask_depth: 5,
            recent_trades: 0,
        };
        assert_eq!(s.spread(), None);
        assert_eq!(s.imbalance(), -1.0);
    }

    #[tokio::test]
    async fn heuristic_flags_buy_pressure() {
        let s = MarketSnapshot {
            best_bid: 100,
            best_ask: 101,
            bid_depth: 90,
            ask_depth: 10,
            recent_trades: 3,
        };
        let a = HeuristicAdvisor::new().advise(s).await;
        assert_eq!(a.signal, PressureSignal::Buy);
        assert!(a.confidence > 0.0);
    }

    #[tokio::test]
    async fn heuristic_neutral_when_balanced() {
        let s = MarketSnapshot {
            best_bid: 100,
            best_ask: 101,
            bid_depth: 50,
            ask_depth: 50,
            recent_trades: 1,
        };
        let a = HeuristicAdvisor::new().advise(s).await;
        assert_eq!(a.signal, PressureSignal::Neutral);
    }
}
