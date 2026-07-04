//! Orders, their lifecycle, and the validated construction of new orders.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::ids::{ClientId, OrderId, Price, Quantity, Sequence, Symbol};

/// Which side of the book an order rests on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// A bid — willing to buy.
    Buy,
    /// An ask — willing to sell.
    Sell,
}

impl Side {
    /// The opposite side (the resting side a taker matches against).
    #[must_use]
    pub const fn opposite(self) -> Side {
        match self {
            Side::Buy => Side::Sell,
            Side::Sell => Side::Buy,
        }
    }

    /// A stable wire name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Side::Buy => "buy",
            Side::Sell => "sell",
        }
    }
}

/// The pricing discipline of an order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderType {
    /// Rests at a limit price; never trades through it.
    Limit,
    /// Crosses the book immediately at the best available prices.
    Market,
}

/// How long an order remains active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeInForce {
    /// Good-till-cancel — rests until filled or cancelled.
    Gtc,
    /// Immediate-or-cancel — fills what it can now, cancels the rest.
    Ioc,
    /// Fill-or-kill — fills entirely now or is rejected.
    Fok,
}

/// The externally observable state of an order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderStatus {
    /// Accepted and (partly) resting, no fills yet at rest.
    Open,
    /// Some quantity has traded; remainder rests.
    PartiallyFilled,
    /// Fully executed.
    Filled,
    /// Cancelled by the client or by time-in-force.
    Cancelled,
    /// Refused before entering the book.
    Rejected,
}

impl OrderStatus {
    /// Whether no further state transitions are possible.
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            OrderStatus::Filled | OrderStatus::Cancelled | OrderStatus::Rejected
        )
    }

    /// A stable wire name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            OrderStatus::Open => "open",
            OrderStatus::PartiallyFilled => "partially_filled",
            OrderStatus::Filled => "filled",
            OrderStatus::Cancelled => "cancelled",
            OrderStatus::Rejected => "rejected",
        }
    }
}

/// Why a [`NewOrder`] could not be constructed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum InvalidOrder {
    /// A limit order was submitted without a price.
    #[error("limit order requires a price")]
    MissingLimitPrice,
    /// A market order was submitted with a price.
    #[error("market order must not carry a price")]
    MarketWithPrice,
    /// A fill-or-kill market order is not supported (no price to bound it).
    #[error("market fill-or-kill is not supported")]
    MarketFillOrKill,
}

impl InvalidOrder {
    /// A stable machine-readable code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            InvalidOrder::MissingLimitPrice => "missing_limit_price",
            InvalidOrder::MarketWithPrice => "market_with_price",
            InvalidOrder::MarketFillOrKill => "market_fill_or_kill",
        }
    }
}

/// A validated order intent, before the sequencer assigns an id and sequence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewOrder {
    /// The submitting account.
    pub client: ClientId,
    /// The instrument.
    pub symbol: Symbol,
    /// Buy or sell.
    pub side: Side,
    /// Limit or market.
    pub order_type: OrderType,
    /// Limit price (present iff `order_type == Limit`).
    pub price: Option<Price>,
    /// Requested quantity.
    pub quantity: Quantity,
    /// Lifetime discipline.
    pub time_in_force: TimeInForce,
}

impl NewOrder {
    /// Validate and construct a new order intent.
    ///
    /// # Errors
    /// Returns [`InvalidOrder`] if the type/price/tif combination is illegal.
    pub fn new(
        client: ClientId,
        symbol: Symbol,
        side: Side,
        order_type: OrderType,
        price: Option<Price>,
        quantity: Quantity,
        time_in_force: TimeInForce,
    ) -> Result<NewOrder, InvalidOrder> {
        match (order_type, price) {
            (OrderType::Limit, None) => return Err(InvalidOrder::MissingLimitPrice),
            (OrderType::Market, Some(_)) => return Err(InvalidOrder::MarketWithPrice),
            _ => {}
        }
        if order_type == OrderType::Market && time_in_force == TimeInForce::Fok {
            return Err(InvalidOrder::MarketFillOrKill);
        }
        Ok(NewOrder {
            client,
            symbol,
            side,
            order_type,
            price,
            quantity,
            time_in_force,
        })
    }
}

/// A resting order inside the book: a [`NewOrder`] the sequencer has admitted,
/// carrying its assigned id, sequence, and remaining quantity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    /// Exchange-assigned id.
    pub id: OrderId,
    /// Total order sequence (price-time priority tiebreaker).
    pub sequence: Sequence,
    /// Submitting account.
    pub client: ClientId,
    /// Instrument.
    pub symbol: Symbol,
    /// Side.
    pub side: Side,
    /// Resting limit price (market orders never rest).
    pub price: Price,
    /// Quantity still open.
    pub remaining: Quantity,
    /// Current status.
    pub status: OrderStatus,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client() -> ClientId {
        ClientId::new("acct").unwrap()
    }
    fn sym() -> Symbol {
        Symbol::new("SOL-USDC").unwrap()
    }

    #[test]
    fn limit_requires_price() {
        let e = NewOrder::new(
            client(),
            sym(),
            Side::Buy,
            OrderType::Limit,
            None,
            Quantity::new(1).unwrap(),
            TimeInForce::Gtc,
        )
        .unwrap_err();
        assert_eq!(e, InvalidOrder::MissingLimitPrice);
        assert_eq!(e.code(), "missing_limit_price");
    }

    #[test]
    fn market_rejects_price_and_fok() {
        assert_eq!(
            NewOrder::new(
                client(),
                sym(),
                Side::Buy,
                OrderType::Market,
                Price::new(10),
                Quantity::new(1).unwrap(),
                TimeInForce::Ioc,
            )
            .unwrap_err(),
            InvalidOrder::MarketWithPrice
        );
        assert_eq!(
            NewOrder::new(
                client(),
                sym(),
                Side::Buy,
                OrderType::Market,
                None,
                Quantity::new(1).unwrap(),
                TimeInForce::Fok,
            )
            .unwrap_err(),
            InvalidOrder::MarketFillOrKill
        );
    }

    #[test]
    fn valid_limit_builds() {
        let o = NewOrder::new(
            client(),
            sym(),
            Side::Sell,
            OrderType::Limit,
            Price::new(100),
            Quantity::new(5).unwrap(),
            TimeInForce::Gtc,
        )
        .unwrap();
        assert_eq!(o.side, Side::Sell);
        assert_eq!(o.price.unwrap().value(), 100);
    }

    #[test]
    fn side_and_status_helpers() {
        assert_eq!(Side::Buy.opposite(), Side::Sell);
        assert_eq!(Side::Sell.name(), "sell");
        assert!(OrderStatus::Filled.is_terminal());
        assert!(!OrderStatus::Open.is_terminal());
        assert_eq!(OrderStatus::PartiallyFilled.name(), "partially_filled");
    }
}
