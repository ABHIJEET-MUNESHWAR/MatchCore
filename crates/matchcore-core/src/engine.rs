//! The exchange engine: a single-writer sequencer that journals every command
//! to the write-ahead log, deterministically applies it to per-symbol order
//! books through a pre-trade risk gate, and fans the resulting events out to
//! the CQRS read model and subscribers.
//!
//! ## Ordering & determinism
//! A single [`tokio::sync::Mutex`] serializes all submissions, giving a total
//! order. Every command is appended to the WAL *before* it mutates state
//! (write-ahead), so a crash-restart replays the journal through the same
//! [`Writer::apply`] path and rebuilds byte-identical state. Rate limiting is
//! an admission decision taken *outside* the journal and is therefore the only
//! non-deterministic input — it is never replayed.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::Utc;
use tokio::sync::Mutex;

use matchcore_resilience::{retry, with_timeout, Clock, RateLimiter, RetryPolicy, SystemClock};
use matchcore_types::{
    Command, EngineEvent, ExchangeStats, NewOrder, OrderId, OrderStatus, OrderType, Price,
    Quantity, RejectReason, Sequence, Symbol, TimeInForce, Trade,
};

use crate::book::{OrderBook, RestingOrder};
use crate::config::EngineConfig;
use crate::error::{CoreError, PortError};
use crate::ports::{EventSink, JournalEntry, ReadModel, WriteAheadLog};
use crate::risk::RiskGate;

/// Synchronous acknowledgement returned to the caller of [`ExchangeEngine::submit`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmitReceipt {
    /// The assigned order id, if one was allocated.
    pub order_id: Option<OrderId>,
    /// Final fill/lifecycle status of the command.
    pub status: OrderStatus,
    /// Total quantity that traded immediately.
    pub filled_quantity: u64,
    /// Number of fills produced.
    pub trades: u32,
    /// The highest event sequence produced.
    pub last_sequence: Option<Sequence>,
}

/// The single-writer mutable state, guarded by the engine's mutex.
struct Writer {
    next_sequence: u64,
    next_order_id: u64,
    next_index: u64,
    books: HashMap<Symbol, OrderBook>,
}

impl Writer {
    fn new() -> Self {
        Writer {
            next_sequence: 1,
            next_order_id: 1,
            next_index: 0,
            books: HashMap::new(),
        }
    }

    fn alloc_sequence(&mut self) -> Sequence {
        let s = Sequence(self.next_sequence);
        self.next_sequence += 1;
        s
    }

    fn alloc_order_id(&mut self) -> OrderId {
        let id = OrderId(self.next_order_id);
        self.next_order_id += 1;
        id
    }

    fn apply(&mut self, command: &Command, risk: &dyn RiskGate) -> Vec<EngineEvent> {
        match command {
            Command::Place(order) => self.apply_place(order, risk),
            Command::Cancel { order_id } => self.apply_cancel(*order_id),
        }
    }

    fn apply_place(&mut self, o: &NewOrder, risk: &dyn RiskGate) -> Vec<EngineEvent> {
        let order_id = self.alloc_order_id();

        if !risk.evaluate(o).is_accept() {
            let sequence = self.alloc_sequence();
            return vec![EngineEvent::OrderRejected {
                sequence,
                order_id: Some(order_id),
                reason: RejectReason::RiskBlocked,
            }];
        }

        // Scope the book borrow so it is released before we allocate sequences.
        enum Pre {
            FokUnfilled,
            Matched(Vec<crate::book::Fill>, Option<Quantity>),
        }
        let pre = {
            let book = self.books.entry(o.symbol.clone()).or_default();
            if o.time_in_force == TimeInForce::Fok
                && book.fillable(o.side, o.price, o.quantity) < o.quantity.value()
            {
                Pre::FokUnfilled
            } else {
                let outcome = book.match_taker(o.side, o.price, o.quantity);
                Pre::Matched(outcome.fills, outcome.remaining)
            }
        };

        let (fills, remaining) = match pre {
            Pre::FokUnfilled => {
                let sequence = self.alloc_sequence();
                return vec![EngineEvent::OrderRejected {
                    sequence,
                    order_id: Some(order_id),
                    reason: RejectReason::FillOrKillUnfilled,
                }];
            }
            Pre::Matched(fills, remaining) => (fills, remaining),
        };

        let mut events = Vec::with_capacity(fills.len() + 1);
        let mut filled: u64 = 0;
        for fill in &fills {
            filled += fill.quantity.value();
            let sequence = self.alloc_sequence();
            events.push(EngineEvent::Traded {
                trade: Trade {
                    sequence,
                    symbol: o.symbol.clone(),
                    taker_order: order_id,
                    maker_order: fill.maker_order,
                    price: fill.price,
                    quantity: fill.quantity,
                    executed_at: Utc::now(),
                },
            });
        }

        let remaining_qty = remaining.map_or(0, Quantity::value);
        let rests = o.order_type == OrderType::Limit
            && o.time_in_force == TimeInForce::Gtc
            && remaining_qty > 0;

        if rests {
            let price = o.price.expect("limit order carries a price");
            let sequence = self.alloc_sequence();
            let rem = remaining.expect("remaining is non-zero when resting");
            self.books.get_mut(&o.symbol).expect("book exists").rest(
                o.side,
                price,
                RestingOrder {
                    id: order_id,
                    sequence,
                    client: o.client.clone(),
                    remaining: rem,
                },
            );
            let status = if filled > 0 {
                OrderStatus::PartiallyFilled
            } else {
                OrderStatus::Open
            };
            events.push(EngineEvent::OrderAccepted {
                sequence,
                order_id,
                status,
                remaining: remaining_qty,
            });
        } else if filled == 0 {
            let sequence = self.alloc_sequence();
            events.push(EngineEvent::OrderRejected {
                sequence,
                order_id: Some(order_id),
                reason: RejectReason::NoLiquidity,
            });
        } else {
            let sequence = self.alloc_sequence();
            let status = if remaining_qty > 0 {
                OrderStatus::PartiallyFilled
            } else {
                OrderStatus::Filled
            };
            events.push(EngineEvent::OrderAccepted {
                sequence,
                order_id,
                status,
                remaining: 0,
            });
        }

        events
    }

    fn apply_cancel(&mut self, id: OrderId) -> Vec<EngineEvent> {
        let mut cancelled = None;
        for book in self.books.values_mut() {
            if let Some((_price, qty)) = book.cancel(id) {
                cancelled = Some(qty);
                break;
            }
        }
        let sequence = self.alloc_sequence();
        match cancelled {
            Some(qty) => vec![EngineEvent::OrderCancelled {
                sequence,
                order_id: id,
                cancelled_quantity: qty,
            }],
            None => vec![EngineEvent::OrderRejected {
                sequence,
                order_id: Some(id),
                reason: RejectReason::UnknownOrder,
            }],
        }
    }
}

/// The exchange engine. Generic over a [`Clock`] so rate-limit behaviour is
/// deterministic in tests.
pub struct ExchangeEngine<C: Clock = SystemClock> {
    writer: Mutex<Writer>,
    wal: Arc<dyn WriteAheadLog>,
    sink: Arc<dyn EventSink>,
    read_model: Arc<dyn ReadModel>,
    risk: Arc<dyn RiskGate>,
    limiter: RateLimiter<C>,
    config: EngineConfig,
}

impl ExchangeEngine<SystemClock> {
    /// Build an engine on the system clock.
    #[must_use]
    pub fn new(
        wal: Arc<dyn WriteAheadLog>,
        sink: Arc<dyn EventSink>,
        read_model: Arc<dyn ReadModel>,
        risk: Arc<dyn RiskGate>,
        config: EngineConfig,
    ) -> Self {
        ExchangeEngine::with_clock(
            wal,
            sink,
            read_model,
            risk,
            config,
            Arc::new(SystemClock::new()),
        )
    }
}

impl<C: Clock> ExchangeEngine<C> {
    /// Build an engine on a specific clock.
    pub fn with_clock(
        wal: Arc<dyn WriteAheadLog>,
        sink: Arc<dyn EventSink>,
        read_model: Arc<dyn ReadModel>,
        risk: Arc<dyn RiskGate>,
        config: EngineConfig,
        clock: Arc<C>,
    ) -> Self {
        let limiter =
            RateLimiter::with_clock(config.rate_limit_capacity, config.rate_limit_per_sec, clock);
        ExchangeEngine {
            writer: Mutex::new(Writer::new()),
            wal,
            sink,
            read_model,
            risk,
            limiter,
            config,
        }
    }

    /// Submit a command. Journals it to the WAL, applies it under the
    /// single-writer lock, then fans events out to the read model and sink.
    ///
    /// # Errors
    /// Returns [`CoreError::Port`] only when the write-ahead log cannot durably
    /// record the command; in that case no state is mutated.
    pub async fn submit(&self, command: Command) -> Result<SubmitReceipt, CoreError> {
        let mut writer = self.writer.lock().await;

        if !self.limiter.try_acquire() {
            metrics::counter!("matchcore_commands_rate_limited_total").increment(1);
            let event = EngineEvent::OrderRejected {
                sequence: Sequence(0),
                order_id: None,
                reason: RejectReason::RateLimited,
            };
            self.sink.publish(event.clone()).await;
            self.read_model.apply(&event).await;
            return Ok(SubmitReceipt {
                order_id: None,
                status: OrderStatus::Rejected,
                filled_quantity: 0,
                trades: 0,
                last_sequence: None,
            });
        }

        let index = writer.next_index;
        let entry = JournalEntry {
            index,
            command: command.clone(),
        };
        self.append_wal(&entry).await?;
        writer.next_index += 1;
        metrics::counter!("matchcore_commands_sequenced_total").increment(1);

        let events = writer.apply(&command, self.risk.as_ref());
        drop(writer);

        let receipt = receipt_from(&events);
        for event in &events {
            record_event_metric(event);
            self.sink.publish(event.clone()).await;
            self.read_model.apply(event).await;
        }
        Ok(receipt)
    }

    /// Rebuild engine state after a crash by replaying the command journal.
    /// Returns the number of commands replayed.
    ///
    /// # Errors
    /// Returns [`CoreError::Port`] if the journal cannot be read.
    pub async fn recover(&self) -> Result<u64, CoreError> {
        let entries = self.wal.replay().await.map_err(CoreError::from)?;
        let mut writer = self.writer.lock().await;
        let mut count = 0u64;
        for entry in &entries {
            let events = writer.apply(&entry.command, self.risk.as_ref());
            writer.next_index = entry.index + 1;
            for event in &events {
                self.read_model.apply(event).await;
            }
            count += 1;
        }
        Ok(count)
    }

    /// Current aggregate statistics from the read model.
    pub async fn stats(&self) -> ExchangeStats {
        self.read_model.stats().await
    }

    /// The most recent `n` trades.
    pub async fn recent_trades(&self, n: usize) -> Vec<Trade> {
        self.read_model.recent_trades(n).await
    }

    /// The current status of an order.
    pub async fn order_status(&self, id: OrderId) -> Option<OrderStatus> {
        self.read_model.order_status(id).await
    }

    /// The best bid and ask for a symbol, if the book exists.
    pub async fn top_of_book(&self, symbol: &Symbol) -> (Option<Price>, Option<Price>) {
        let writer = self.writer.lock().await;
        match writer.books.get(symbol) {
            Some(book) => (book.best_bid(), book.best_ask()),
            None => (None, None),
        }
    }

    async fn append_wal(&self, entry: &JournalEntry) -> Result<(), CoreError> {
        let policy = RetryPolicy::default();
        let result = retry(policy, PortError::is_retryable, || async {
            match with_timeout(self.config.wal_append_timeout, self.wal.append(entry)).await {
                Ok(inner) => inner,
                Err(_) => Err(PortError::Timeout),
            }
        })
        .await;
        result.map_err(CoreError::from)
    }
}

fn record_event_metric(event: &EngineEvent) {
    match event {
        EngineEvent::Traded { .. } => metrics::counter!("matchcore_trades_total").increment(1),
        EngineEvent::OrderAccepted { .. } => {
            metrics::counter!("matchcore_orders_accepted_total").increment(1);
        }
        EngineEvent::OrderRejected { .. } => {
            metrics::counter!("matchcore_orders_rejected_total").increment(1);
        }
        EngineEvent::OrderCancelled { .. } => {
            metrics::counter!("matchcore_orders_cancelled_total").increment(1);
        }
    }
}

fn receipt_from(events: &[EngineEvent]) -> SubmitReceipt {
    let mut order_id = None;
    let mut status = OrderStatus::Open;
    let mut filled_quantity = 0u64;
    let mut trades = 0u32;
    let mut last_sequence = None;

    for event in events {
        let seq = event.sequence();
        if seq.value() != 0 {
            last_sequence = Some(seq);
        }
        match event {
            EngineEvent::Traded { trade } => {
                filled_quantity += trade.quantity.value();
                trades += 1;
                order_id = Some(trade.taker_order);
            }
            EngineEvent::OrderAccepted {
                order_id: id,
                status: s,
                ..
            } => {
                order_id = Some(*id);
                status = *s;
            }
            EngineEvent::OrderRejected { order_id: id, .. } => {
                order_id = *id;
                status = OrderStatus::Rejected;
            }
            EngineEvent::OrderCancelled { order_id: id, .. } => {
                order_id = Some(*id);
                status = OrderStatus::Cancelled;
            }
        }
    }

    SubmitReceipt {
        order_id,
        status,
        filled_quantity,
        trades,
        last_sequence,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk::SimpleRiskGate;
    use async_trait::async_trait;
    use matchcore_resilience::ManualClock;
    use matchcore_types::{ClientId, Side};
    use parking_lot::Mutex as PlMutex;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[derive(Default)]
    struct MemWal {
        entries: PlMutex<Vec<JournalEntry>>,
        fail_next: AtomicU64,
    }
    #[async_trait]
    impl WriteAheadLog for MemWal {
        async fn append(&self, entry: &JournalEntry) -> Result<(), PortError> {
            if self.fail_next.load(Ordering::SeqCst) > 0 {
                self.fail_next.fetch_sub(1, Ordering::SeqCst);
                return Err(PortError::Unavailable("injected".into()));
            }
            self.entries.lock().push(entry.clone());
            Ok(())
        }
        async fn replay(&self) -> Result<Vec<JournalEntry>, PortError> {
            Ok(self.entries.lock().clone())
        }
        async fn last_index(&self) -> Result<Option<u64>, PortError> {
            Ok(self.entries.lock().last().map(|e| e.index))
        }
    }

    #[derive(Default)]
    struct MemRead {
        stats: PlMutex<ExchangeStats>,
        trades: PlMutex<Vec<Trade>>,
        statuses: PlMutex<HashMap<OrderId, OrderStatus>>,
    }
    #[async_trait]
    impl ReadModel for MemRead {
        async fn apply(&self, event: &EngineEvent) {
            let mut s = self.stats.lock();
            match event {
                EngineEvent::Traded { trade } => {
                    s.trades += 1;
                    s.traded_notional += trade.notional();
                    self.trades.lock().push(trade.clone());
                }
                EngineEvent::OrderAccepted {
                    order_id, status, ..
                } => {
                    s.orders_accepted += 1;
                    self.statuses.lock().insert(*order_id, *status);
                }
                EngineEvent::OrderRejected { order_id, .. } => {
                    s.orders_rejected += 1;
                    if let Some(id) = order_id {
                        self.statuses.lock().insert(*id, OrderStatus::Rejected);
                    }
                }
                EngineEvent::OrderCancelled { order_id, .. } => {
                    s.orders_cancelled += 1;
                    self.statuses
                        .lock()
                        .insert(*order_id, OrderStatus::Cancelled);
                }
            }
            s.commands_sequenced = s.orders_accepted + s.orders_rejected + s.orders_cancelled;
        }
        async fn stats(&self) -> ExchangeStats {
            *self.stats.lock()
        }
        async fn recent_trades(&self, n: usize) -> Vec<Trade> {
            let t = self.trades.lock();
            t.iter().rev().take(n).cloned().collect()
        }
        async fn order_status(&self, id: OrderId) -> Option<OrderStatus> {
            self.statuses.lock().get(&id).copied()
        }
    }

    struct NullSink;
    #[async_trait]
    impl EventSink for NullSink {
        async fn publish(&self, _event: EngineEvent) {}
    }

    fn engine_with(
        wal: Arc<MemWal>,
        read: Arc<MemRead>,
        config: EngineConfig,
    ) -> ExchangeEngine<ManualClock> {
        let risk = Arc::new(SimpleRiskGate::new(&config));
        ExchangeEngine::with_clock(
            wal,
            Arc::new(NullSink),
            read,
            risk,
            config,
            Arc::new(ManualClock::new()),
        )
    }

    fn place(side: Side, ot: OrderType, price: Option<u64>, qty: u64, tif: TimeInForce) -> Command {
        Command::Place(
            NewOrder::new(
                ClientId::new("acct").unwrap(),
                Symbol::new("SOL-USDC").unwrap(),
                side,
                ot,
                price.map(|p| Price::new(p).unwrap()),
                Quantity::new(qty).unwrap(),
                tif,
            )
            .unwrap(),
        )
    }

    #[tokio::test]
    async fn resting_limit_then_match() {
        let wal = Arc::new(MemWal::default());
        let read = Arc::new(MemRead::default());
        let engine = engine_with(wal.clone(), read.clone(), EngineConfig::default());

        let r1 = engine
            .submit(place(
                Side::Sell,
                OrderType::Limit,
                Some(100),
                10,
                TimeInForce::Gtc,
            ))
            .await
            .unwrap();
        assert_eq!(r1.status, OrderStatus::Open);

        let r2 = engine
            .submit(place(
                Side::Buy,
                OrderType::Limit,
                Some(100),
                4,
                TimeInForce::Gtc,
            ))
            .await
            .unwrap();
        assert_eq!(r2.status, OrderStatus::Filled);
        assert_eq!(r2.filled_quantity, 4);
        assert_eq!(r2.trades, 1);

        let stats = engine.stats().await;
        assert_eq!(stats.trades, 1);
        assert_eq!(wal.entries.lock().len(), 2);
    }

    #[tokio::test]
    async fn fill_or_kill_unfilled_is_rejected() {
        let engine = engine_with(
            Arc::new(MemWal::default()),
            Arc::new(MemRead::default()),
            EngineConfig::default(),
        );
        engine
            .submit(place(
                Side::Sell,
                OrderType::Limit,
                Some(100),
                3,
                TimeInForce::Gtc,
            ))
            .await
            .unwrap();
        let r = engine
            .submit(place(
                Side::Buy,
                OrderType::Limit,
                Some(100),
                5,
                TimeInForce::Fok,
            ))
            .await
            .unwrap();
        assert_eq!(r.status, OrderStatus::Rejected);
    }

    #[tokio::test]
    async fn market_without_liquidity_is_rejected() {
        let engine = engine_with(
            Arc::new(MemWal::default()),
            Arc::new(MemRead::default()),
            EngineConfig::default(),
        );
        let r = engine
            .submit(place(
                Side::Buy,
                OrderType::Market,
                None,
                5,
                TimeInForce::Ioc,
            ))
            .await
            .unwrap();
        assert_eq!(r.status, OrderStatus::Rejected);
    }

    #[tokio::test]
    async fn risk_gate_blocks_oversized() {
        let config = EngineConfig {
            max_order_quantity: 5,
            ..EngineConfig::default()
        };
        let engine = engine_with(
            Arc::new(MemWal::default()),
            Arc::new(MemRead::default()),
            config,
        );
        let r = engine
            .submit(place(
                Side::Buy,
                OrderType::Limit,
                Some(100),
                10,
                TimeInForce::Gtc,
            ))
            .await
            .unwrap();
        assert_eq!(r.status, OrderStatus::Rejected);
    }

    #[tokio::test]
    async fn cancel_removes_resting_order() {
        let engine = engine_with(
            Arc::new(MemWal::default()),
            Arc::new(MemRead::default()),
            EngineConfig::default(),
        );
        let r = engine
            .submit(place(
                Side::Buy,
                OrderType::Limit,
                Some(99),
                10,
                TimeInForce::Gtc,
            ))
            .await
            .unwrap();
        let id = r.order_id.unwrap();
        let c = engine
            .submit(Command::Cancel { order_id: id })
            .await
            .unwrap();
        assert_eq!(c.status, OrderStatus::Cancelled);
        assert_eq!(engine.order_status(id).await, Some(OrderStatus::Cancelled));
    }

    #[tokio::test]
    async fn rate_limit_rejects_burst() {
        let config = EngineConfig {
            rate_limit_capacity: 1.0,
            rate_limit_per_sec: 0.0,
            ..EngineConfig::default()
        };
        let engine = engine_with(
            Arc::new(MemWal::default()),
            Arc::new(MemRead::default()),
            config,
        );
        let ok = engine
            .submit(place(
                Side::Buy,
                OrderType::Limit,
                Some(99),
                1,
                TimeInForce::Gtc,
            ))
            .await
            .unwrap();
        assert_ne!(ok.status, OrderStatus::Rejected);
        let blocked = engine
            .submit(place(
                Side::Buy,
                OrderType::Limit,
                Some(99),
                1,
                TimeInForce::Gtc,
            ))
            .await
            .unwrap();
        assert_eq!(blocked.status, OrderStatus::Rejected);
    }

    #[tokio::test]
    async fn wal_failure_aborts_without_applying() {
        let wal = Arc::new(MemWal::default());
        wal.fail_next.store(5, Ordering::SeqCst);
        let read = Arc::new(MemRead::default());
        let engine = engine_with(wal.clone(), read.clone(), EngineConfig::default());
        let err = engine
            .submit(place(
                Side::Buy,
                OrderType::Limit,
                Some(99),
                1,
                TimeInForce::Gtc,
            ))
            .await
            .unwrap_err();
        assert!(matches!(err, CoreError::Port(_)));
        assert_eq!(read.stats().await.commands_sequenced, 0);
    }

    #[tokio::test]
    async fn recover_replays_journal_into_read_model() {
        let wal = Arc::new(MemWal::default());
        let read = Arc::new(MemRead::default());
        {
            let engine = engine_with(wal.clone(), read.clone(), EngineConfig::default());
            engine
                .submit(place(
                    Side::Sell,
                    OrderType::Limit,
                    Some(100),
                    10,
                    TimeInForce::Gtc,
                ))
                .await
                .unwrap();
            engine
                .submit(place(
                    Side::Buy,
                    OrderType::Limit,
                    Some(100),
                    4,
                    TimeInForce::Gtc,
                ))
                .await
                .unwrap();
        }
        // Fresh engine + fresh read model, same WAL: recovery rebuilds state.
        let fresh_read = Arc::new(MemRead::default());
        let engine = engine_with(wal.clone(), fresh_read.clone(), EngineConfig::default());
        let replayed = engine.recover().await.unwrap();
        assert_eq!(replayed, 2);
        assert_eq!(fresh_read.stats().await.trades, 1);
    }
}
