//! GraphQL input and output types, plus conversions to and from domain types.

use async_graphql::{Enum, InputObject, SimpleObject};

use matchcore_ai::{Advice, PressureSignal};
use matchcore_types::ids::{ClientId, Price, Quantity, Symbol};
use matchcore_types::{
    EngineEvent, ExchangeStats, InvalidOrder, NewOrder, OrderStatus, OrderType, Side, TimeInForce,
    Trade,
};

/// Which side of the book.
#[derive(Enum, Copy, Clone, Eq, PartialEq)]
pub enum SideInput {
    /// Buy (bid).
    Buy,
    /// Sell (ask).
    Sell,
}

impl From<SideInput> for Side {
    fn from(s: SideInput) -> Self {
        match s {
            SideInput::Buy => Side::Buy,
            SideInput::Sell => Side::Sell,
        }
    }
}

/// Order type.
#[derive(Enum, Copy, Clone, Eq, PartialEq)]
pub enum OrderTypeInput {
    /// Limit order.
    Limit,
    /// Market order.
    Market,
}

impl From<OrderTypeInput> for OrderType {
    fn from(t: OrderTypeInput) -> Self {
        match t {
            OrderTypeInput::Limit => OrderType::Limit,
            OrderTypeInput::Market => OrderType::Market,
        }
    }
}

/// Time-in-force discipline.
#[derive(Enum, Copy, Clone, Eq, PartialEq)]
pub enum TimeInForceInput {
    /// Good-till-cancel.
    Gtc,
    /// Immediate-or-cancel.
    Ioc,
    /// Fill-or-kill.
    Fok,
}

impl From<TimeInForceInput> for TimeInForce {
    fn from(t: TimeInForceInput) -> Self {
        match t {
            TimeInForceInput::Gtc => TimeInForce::Gtc,
            TimeInForceInput::Ioc => TimeInForce::Ioc,
            TimeInForceInput::Fok => TimeInForce::Fok,
        }
    }
}

/// Order lifecycle status.
#[derive(Enum, Copy, Clone, Eq, PartialEq)]
pub enum OrderStatusDto {
    /// Resting, unfilled.
    Open,
    /// Partially filled, remainder resting.
    PartiallyFilled,
    /// Fully filled.
    Filled,
    /// Cancelled.
    Cancelled,
    /// Rejected.
    Rejected,
}

impl From<OrderStatus> for OrderStatusDto {
    fn from(s: OrderStatus) -> Self {
        match s {
            OrderStatus::Open => OrderStatusDto::Open,
            OrderStatus::PartiallyFilled => OrderStatusDto::PartiallyFilled,
            OrderStatus::Filled => OrderStatusDto::Filled,
            OrderStatus::Cancelled => OrderStatusDto::Cancelled,
            OrderStatus::Rejected => OrderStatusDto::Rejected,
        }
    }
}

/// Directional pressure read from the advisor.
#[derive(Enum, Copy, Clone, Eq, PartialEq)]
pub enum PressureSignalDto {
    /// Buy pressure.
    Buy,
    /// Neutral.
    Neutral,
    /// Sell pressure.
    Sell,
}

impl From<PressureSignal> for PressureSignalDto {
    fn from(s: PressureSignal) -> Self {
        match s {
            PressureSignal::Buy => PressureSignalDto::Buy,
            PressureSignal::Neutral => PressureSignalDto::Neutral,
            PressureSignal::Sell => PressureSignalDto::Sell,
        }
    }
}

/// A new-order request.
#[derive(InputObject)]
pub struct NewOrderInput {
    /// Submitting account id.
    pub client: String,
    /// Instrument symbol.
    pub symbol: String,
    /// Buy or sell.
    pub side: SideInput,
    /// Limit or market.
    pub order_type: OrderTypeInput,
    /// Limit price in ticks (required for limit orders, omit for market).
    pub price: Option<u64>,
    /// Quantity (must be positive).
    pub quantity: u64,
    /// Time-in-force.
    pub time_in_force: TimeInForceInput,
}

impl NewOrderInput {
    /// Convert to a validated domain [`NewOrder`].
    ///
    /// # Errors
    /// Returns a human-readable message if any field is invalid.
    pub fn into_domain(self) -> Result<NewOrder, String> {
        let client = ClientId::new(self.client).ok_or("client id must be non-empty")?;
        let symbol = Symbol::new(self.symbol).ok_or("symbol must be non-empty")?;
        let price = match self.price {
            Some(p) => Some(Price::new(p).ok_or("price must be non-zero")?),
            None => None,
        };
        let quantity = Quantity::new(self.quantity).ok_or("quantity must be non-zero")?;
        NewOrder::new(
            client,
            symbol,
            self.side.into(),
            self.order_type.into(),
            price,
            quantity,
            self.time_in_force.into(),
        )
        .map_err(|e: InvalidOrder| e.to_string())
    }
}

/// Synchronous acknowledgement of a submitted command.
#[derive(SimpleObject)]
pub struct ReceiptDto {
    /// Assigned order id, if any.
    pub order_id: Option<u64>,
    /// Final status.
    pub status: OrderStatusDto,
    /// Quantity filled immediately.
    pub filled_quantity: u64,
    /// Number of fills.
    pub trades: u32,
    /// Highest event sequence produced.
    pub last_sequence: Option<u64>,
}

/// An executed trade.
#[derive(SimpleObject)]
pub struct TradeDto {
    /// Event sequence.
    pub sequence: u64,
    /// Instrument.
    pub symbol: String,
    /// Aggressing order id.
    pub taker_order: u64,
    /// Resting order id.
    pub maker_order: u64,
    /// Execution price in ticks.
    pub price: u64,
    /// Executed quantity.
    pub quantity: u64,
    /// Notional (price * quantity).
    pub notional: String,
}

impl From<Trade> for TradeDto {
    fn from(t: Trade) -> Self {
        TradeDto {
            sequence: t.sequence.value(),
            symbol: t.symbol.as_str().to_string(),
            taker_order: t.taker_order.value(),
            maker_order: t.maker_order.value(),
            price: t.price.value(),
            quantity: t.quantity.value(),
            notional: t.notional().to_string(),
        }
    }
}

/// Aggregate exchange statistics.
#[derive(SimpleObject)]
pub struct StatsDto {
    /// Commands sequenced.
    pub commands_sequenced: u64,
    /// Orders accepted.
    pub orders_accepted: u64,
    /// Orders rejected.
    pub orders_rejected: u64,
    /// Orders cancelled.
    pub orders_cancelled: u64,
    /// Trades executed.
    pub trades: u64,
    /// Total traded notional.
    pub traded_notional: String,
    /// Acceptance rate in `[0, 1]`.
    pub acceptance_rate: f64,
}

impl From<ExchangeStats> for StatsDto {
    fn from(s: ExchangeStats) -> Self {
        StatsDto {
            commands_sequenced: s.commands_sequenced,
            orders_accepted: s.orders_accepted,
            orders_rejected: s.orders_rejected,
            orders_cancelled: s.orders_cancelled,
            trades: s.trades,
            traded_notional: s.traded_notional.to_string(),
            acceptance_rate: s.acceptance_rate(),
        }
    }
}

/// Best bid/ask for a symbol.
#[derive(SimpleObject)]
pub struct TopOfBookDto {
    /// Instrument.
    pub symbol: String,
    /// Best bid price in ticks, if any.
    pub best_bid: Option<u64>,
    /// Best ask price in ticks, if any.
    pub best_ask: Option<u64>,
}

/// Market advice from the advisor.
#[derive(SimpleObject)]
pub struct AdviceDto {
    /// Natural-language summary.
    pub summary: String,
    /// Directional signal.
    pub signal: PressureSignalDto,
    /// Confidence in `[0, 1]`.
    pub confidence: f64,
}

impl From<Advice> for AdviceDto {
    fn from(a: Advice) -> Self {
        AdviceDto {
            summary: a.summary,
            signal: a.signal.into(),
            confidence: a.confidence,
        }
    }
}

/// A serialized engine event pushed to subscribers.
#[derive(SimpleObject)]
pub struct EventDto {
    /// Event kind (`order_accepted`, `traded`, ...).
    pub kind: String,
    /// Event sequence.
    pub sequence: u64,
    /// Associated order id, if any.
    pub order_id: Option<u64>,
}

impl From<EngineEvent> for EventDto {
    fn from(e: EngineEvent) -> Self {
        let (order_id, kind) = match &e {
            EngineEvent::OrderAccepted { order_id, .. } => {
                (Some(order_id.value()), "order_accepted")
            }
            EngineEvent::Traded { trade } => (Some(trade.taker_order.value()), "traded"),
            EngineEvent::OrderCancelled { order_id, .. } => {
                (Some(order_id.value()), "order_cancelled")
            }
            EngineEvent::OrderRejected { order_id, .. } => {
                (order_id.map(|id| id.value()), "order_rejected")
            }
        };
        EventDto {
            kind: kind.to_string(),
            sequence: e.sequence().value(),
            order_id,
        }
    }
}
