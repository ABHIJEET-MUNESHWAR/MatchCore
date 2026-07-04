//! A single-instrument central-limit-order-book with price-time priority.
//!
//! Bids and asks are kept in [`BTreeMap`]s keyed by [`Price`]; each price level
//! is a FIFO [`VecDeque`] so orders at the same price match in sequence
//! (arrival) order. An `OrderId -> (Side, Price)` index makes cancellation
//! `O(log P + K)` rather than a full scan.
//!
//! ## Complexity
//! - `best_bid` / `best_ask`: `O(log P)` (P = distinct price levels)
//! - `rest`: `O(log P)`
//! - `cancel`: `O(log P + Q)` (Q = orders at that level)
//! - `match_taker`: `O(F log P)` (F = fills produced)

use std::collections::{BTreeMap, HashMap, VecDeque};

use matchcore_types::{ClientId, OrderId, Price, Quantity, Sequence, Side};

/// A resting order occupying book space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestingOrder {
    /// Exchange id.
    pub id: OrderId,
    /// Total-order sequence (time priority).
    pub sequence: Sequence,
    /// Owner.
    pub client: ClientId,
    /// Quantity still open.
    pub remaining: Quantity,
}

/// One execution against a resting maker order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fill {
    /// The resting order that was hit.
    pub maker_order: OrderId,
    /// Maker owner.
    pub maker_client: ClientId,
    /// Execution price (the maker's price).
    pub price: Price,
    /// Executed quantity.
    pub quantity: Quantity,
}

/// The result of crossing a taker against the book.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchOutcome {
    /// Fills produced, in execution order.
    pub fills: Vec<Fill>,
    /// Quantity the taker could not fill (`None` if fully filled).
    pub remaining: Option<Quantity>,
}

/// A price-time-priority order book for one symbol.
#[derive(Debug, Default)]
pub struct OrderBook {
    bids: BTreeMap<Price, VecDeque<RestingOrder>>,
    asks: BTreeMap<Price, VecDeque<RestingOrder>>,
    index: HashMap<OrderId, (Side, Price)>,
}

impl OrderBook {
    /// An empty book.
    #[must_use]
    pub fn new() -> Self {
        OrderBook::default()
    }

    /// The highest bid price, if any.
    #[must_use]
    pub fn best_bid(&self) -> Option<Price> {
        self.bids.keys().next_back().copied()
    }

    /// The lowest ask price, if any.
    #[must_use]
    pub fn best_ask(&self) -> Option<Price> {
        self.asks.keys().next().copied()
    }

    /// Number of distinct resting orders.
    #[must_use]
    pub fn order_count(&self) -> usize {
        self.index.len()
    }

    /// Whether the book holds no orders.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// The quantity a taker at `limit` could immediately fill, capped at `want`.
    /// Used for the fill-or-kill pre-check — it never mutates the book.
    ///
    /// Complexity: `O(F log P)` where F is the number of crossing orders scanned.
    #[must_use]
    pub fn fillable(&self, side: Side, limit: Option<Price>, want: Quantity) -> u64 {
        let want = want.value();
        let levels = match side {
            Side::Buy => &self.asks,
            Side::Sell => &self.bids,
        };
        let mut acc: u64 = 0;
        let ordered: Box<dyn Iterator<Item = (&Price, &VecDeque<RestingOrder>)>> = match side {
            Side::Buy => Box::new(levels.iter()),
            Side::Sell => Box::new(levels.iter().rev()),
        };
        for (price, queue) in ordered {
            if !crosses(side, limit, *price) {
                break;
            }
            for order in queue {
                acc = acc.saturating_add(order.remaining.value());
                if acc >= want {
                    return want;
                }
            }
        }
        acc.min(want)
    }

    /// Cross a taker order against the opposite side, consuming liquidity by
    /// strict price-time priority. Returns the fills and any unfilled quantity.
    ///
    /// `limit` is `None` for a market order (crosses any price).
    #[must_use]
    pub fn match_taker(
        &mut self,
        side: Side,
        limit: Option<Price>,
        quantity: Quantity,
    ) -> MatchOutcome {
        let mut need = quantity.value();
        let mut fills = Vec::new();
        let mut filled_ids: Vec<OrderId> = Vec::new();

        while need > 0 {
            let Some(level_price) = self.best_opposite(side) else {
                break;
            };
            if !crosses(side, limit, level_price) {
                break;
            }
            let queue = self
                .opposite_mut(side)
                .get_mut(&level_price)
                .expect("level exists");
            while need > 0 {
                let Some(front) = queue.front_mut() else {
                    break;
                };
                let avail = front.remaining.value();
                let exec = need.min(avail);
                // exec > 0: both operands are > 0.
                fills.push(Fill {
                    maker_order: front.id,
                    maker_client: front.client.clone(),
                    price: level_price,
                    quantity: Quantity::new(exec).expect("exec is non-zero"),
                });
                need -= exec;
                let remaining = avail - exec;
                if remaining == 0 {
                    let done = queue.pop_front().expect("front present");
                    filled_ids.push(done.id);
                } else {
                    front.remaining = Quantity::new(remaining).expect("remaining is non-zero");
                }
            }
            if self
                .opposite_mut(side)
                .get(&level_price)
                .is_some_and(VecDeque::is_empty)
            {
                self.opposite_mut(side).remove(&level_price);
            }
        }

        for id in filled_ids {
            self.index.remove(&id);
        }

        MatchOutcome {
            fills,
            remaining: Quantity::new(need),
        }
    }

    /// Rest an order on the book at `price`. The caller guarantees the order
    /// does not cross (any crossing quantity was already matched).
    pub fn rest(&mut self, side: Side, price: Price, order: RestingOrder) {
        self.index.insert(order.id, (side, price));
        let levels = match side {
            Side::Buy => &mut self.bids,
            Side::Sell => &mut self.asks,
        };
        levels.entry(price).or_default().push_back(order);
    }

    /// Cancel a resting order, returning its `(price, remaining)` if present.
    pub fn cancel(&mut self, id: OrderId) -> Option<(Price, Quantity)> {
        let (side, price) = self.index.remove(&id)?;
        let levels = match side {
            Side::Buy => &mut self.bids,
            Side::Sell => &mut self.asks,
        };
        let queue = levels.get_mut(&price)?;
        let pos = queue.iter().position(|o| o.id == id)?;
        let removed = queue.remove(pos)?;
        if queue.is_empty() {
            levels.remove(&price);
        }
        Some((price, removed.remaining))
    }

    fn best_opposite(&self, taker_side: Side) -> Option<Price> {
        match taker_side {
            Side::Buy => self.best_ask(),
            Side::Sell => self.best_bid(),
        }
    }

    fn opposite_mut(&mut self, taker_side: Side) -> &mut BTreeMap<Price, VecDeque<RestingOrder>> {
        match taker_side {
            Side::Buy => &mut self.asks,
            Side::Sell => &mut self.bids,
        }
    }
}

/// Whether a taker at `limit` crosses a resting `level` price.
fn crosses(taker_side: Side, limit: Option<Price>, level: Price) -> bool {
    match (taker_side, limit) {
        (_, None) => true,
        (Side::Buy, Some(l)) => l.value() >= level.value(),
        (Side::Sell, Some(l)) => l.value() <= level.value(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resting(id: u64, seq: u64, qty: u64) -> RestingOrder {
        RestingOrder {
            id: OrderId(id),
            sequence: Sequence(seq),
            client: ClientId::new("maker").unwrap(),
            remaining: Quantity::new(qty).unwrap(),
        }
    }

    fn p(v: u64) -> Price {
        Price::new(v).unwrap()
    }
    fn q(v: u64) -> Quantity {
        Quantity::new(v).unwrap()
    }

    #[test]
    fn empty_book_no_fills() {
        let mut book = OrderBook::new();
        let out = book.match_taker(Side::Buy, Some(p(100)), q(5));
        assert!(out.fills.is_empty());
        assert_eq!(out.remaining, Some(q(5)));
        assert!(book.is_empty());
    }

    #[test]
    fn best_prices_track_levels() {
        let mut book = OrderBook::new();
        book.rest(Side::Sell, p(101), resting(1, 1, 10));
        book.rest(Side::Sell, p(102), resting(2, 2, 10));
        book.rest(Side::Buy, p(99), resting(3, 3, 10));
        assert_eq!(book.best_ask(), Some(p(101)));
        assert_eq!(book.best_bid(), Some(p(99)));
        assert_eq!(book.order_count(), 3);
    }

    #[test]
    fn buy_taker_sweeps_asks_price_priority() {
        let mut book = OrderBook::new();
        book.rest(Side::Sell, p(102), resting(2, 2, 5));
        book.rest(Side::Sell, p(101), resting(1, 1, 5));
        // Buy 8 @ limit 102 should take 5@101 then 3@102.
        let out = book.match_taker(Side::Buy, Some(p(102)), q(8));
        assert_eq!(out.fills.len(), 2);
        assert_eq!(out.fills[0].price, p(101));
        assert_eq!(out.fills[0].quantity, q(5));
        assert_eq!(out.fills[1].price, p(102));
        assert_eq!(out.fills[1].quantity, q(3));
        assert_eq!(out.remaining, None);
        // 2 left resting at 102.
        assert_eq!(book.best_ask(), Some(p(102)));
    }

    #[test]
    fn time_priority_within_level() {
        let mut book = OrderBook::new();
        book.rest(Side::Sell, p(100), resting(1, 1, 5));
        book.rest(Side::Sell, p(100), resting(2, 2, 5));
        let out = book.match_taker(Side::Buy, Some(p(100)), q(6));
        assert_eq!(out.fills[0].maker_order, OrderId(1));
        assert_eq!(out.fills[0].quantity, q(5));
        assert_eq!(out.fills[1].maker_order, OrderId(2));
        assert_eq!(out.fills[1].quantity, q(1));
    }

    #[test]
    fn limit_stops_at_price() {
        let mut book = OrderBook::new();
        book.rest(Side::Sell, p(101), resting(1, 1, 5));
        book.rest(Side::Sell, p(103), resting(2, 2, 5));
        let out = book.match_taker(Side::Buy, Some(p(101)), q(8));
        assert_eq!(out.fills.len(), 1);
        assert_eq!(out.remaining, Some(q(3)));
    }

    #[test]
    fn market_order_crosses_any_price() {
        let mut book = OrderBook::new();
        book.rest(Side::Sell, p(500), resting(1, 1, 4));
        let out = book.match_taker(Side::Buy, None, q(4));
        assert_eq!(out.fills.len(), 1);
        assert_eq!(out.remaining, None);
        assert!(book.is_empty());
    }

    #[test]
    fn cancel_removes_order() {
        let mut book = OrderBook::new();
        book.rest(Side::Buy, p(99), resting(1, 1, 10));
        assert_eq!(book.cancel(OrderId(1)), Some((p(99), q(10))));
        assert!(book.is_empty());
        assert_eq!(book.cancel(OrderId(1)), None);
    }

    #[test]
    fn sell_taker_sweeps_bids() {
        let mut book = OrderBook::new();
        book.rest(Side::Buy, p(99), resting(1, 1, 5));
        book.rest(Side::Buy, p(100), resting(2, 2, 5));
        // Sell 6 @ limit 99 -> hits 100 first (best bid), then 99.
        let out = book.match_taker(Side::Sell, Some(p(99)), q(6));
        assert_eq!(out.fills[0].price, p(100));
        assert_eq!(out.fills[1].price, p(99));
        assert_eq!(out.remaining, None);
    }

    #[test]
    fn fillable_respects_limit_and_want() {
        let mut book = OrderBook::new();
        book.rest(Side::Sell, p(101), resting(1, 1, 4));
        book.rest(Side::Sell, p(103), resting(2, 2, 4));
        // Want 10 but only 4 cross at limit 101.
        assert_eq!(book.fillable(Side::Buy, Some(p(101)), q(10)), 4);
        // Want 10, both levels cross at 103 -> 8 available.
        assert_eq!(book.fillable(Side::Buy, Some(p(103)), q(10)), 8);
        // Want 5, capped at want when liquidity is deeper.
        assert_eq!(book.fillable(Side::Buy, None, q(5)), 5);
    }
}
