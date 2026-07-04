//! Events emitted by the matching engine — the event-sourced read side.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::ids::{OrderId, Quantity, Sequence};
use crate::order::OrderStatus;
use crate::trade::Trade;

/// Why the engine refused a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error, Serialize, Deserialize)]
pub enum RejectReason {
    /// Pre-trade risk gate blocked the order (limits, notional, etc.).
    #[error("blocked by pre-trade risk check")]
    RiskBlocked,
    /// A fill-or-kill order could not be fully filled.
    #[error("fill-or-kill could not be fully filled")]
    FillOrKillUnfilled,
    /// A market order found no liquidity to trade against.
    #[error("no liquidity for market order")]
    NoLiquidity,
    /// Cancel referenced an unknown or already-terminal order.
    #[error("order not found or not cancellable")]
    UnknownOrder,
    /// The inbound command rate limit was exceeded.
    #[error("rate limited")]
    RateLimited,
}

impl RejectReason {
    /// A stable machine-readable code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            RejectReason::RiskBlocked => "risk_blocked",
            RejectReason::FillOrKillUnfilled => "fok_unfilled",
            RejectReason::NoLiquidity => "no_liquidity",
            RejectReason::UnknownOrder => "unknown_order",
            RejectReason::RateLimited => "rate_limited",
        }
    }
}

/// A durable, replayable fact about what the engine did. The write-ahead log is
/// an ordered stream of these; replaying them rebuilds exact engine state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum EngineEvent {
    /// An order was admitted and acknowledged (after any immediate fills).
    ///
    /// `remaining` is the quantity still resting on the book (0 when the order
    /// fully filled or its unfilled remainder was cancelled by time-in-force).
    OrderAccepted {
        /// Total order sequence.
        sequence: Sequence,
        /// Assigned id.
        order_id: OrderId,
        /// Fill progress: `Open`, `PartiallyFilled`, or `Filled`.
        status: OrderStatus,
        /// Quantity still resting on the book (may be 0).
        remaining: u64,
    },
    /// Two orders executed against each other.
    Traded {
        /// The trade.
        trade: Trade,
    },
    /// An order was fully or partially cancelled.
    OrderCancelled {
        /// Total order sequence of the cancel.
        sequence: Sequence,
        /// The cancelled order.
        order_id: OrderId,
        /// Quantity that was removed from the book.
        cancelled_quantity: Quantity,
    },
    /// A command was rejected.
    OrderRejected {
        /// Total order sequence of the rejected command.
        sequence: Sequence,
        /// Assigned id, if one was allocated.
        order_id: Option<OrderId>,
        /// Why.
        reason: RejectReason,
    },
}

impl EngineEvent {
    /// The total-order sequence of this event.
    #[must_use]
    pub const fn sequence(&self) -> Sequence {
        match self {
            EngineEvent::OrderAccepted { sequence, .. }
            | EngineEvent::OrderCancelled { sequence, .. }
            | EngineEvent::OrderRejected { sequence, .. } => *sequence,
            EngineEvent::Traded { trade } => trade.sequence,
        }
    }

    /// A stable wire name for metrics.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            EngineEvent::OrderAccepted { .. } => "order_accepted",
            EngineEvent::Traded { .. } => "traded",
            EngineEvent::OrderCancelled { .. } => "order_cancelled",
            EngineEvent::OrderRejected { .. } => "order_rejected",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_codes_are_stable() {
        assert_eq!(RejectReason::RiskBlocked.code(), "risk_blocked");
        assert_eq!(RejectReason::FillOrKillUnfilled.code(), "fok_unfilled");
    }

    #[test]
    fn event_sequence_and_kind() {
        let e = EngineEvent::OrderRejected {
            sequence: Sequence(4),
            order_id: None,
            reason: RejectReason::NoLiquidity,
        };
        assert_eq!(e.sequence(), Sequence(4));
        assert_eq!(e.kind(), "order_rejected");
    }
}
