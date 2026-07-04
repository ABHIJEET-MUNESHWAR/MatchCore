//! An in-memory CQRS read model projected from the engine event stream.

use std::collections::HashMap;

use async_trait::async_trait;
use parking_lot::RwLock;

use matchcore_core::ReadModel;
use matchcore_types::{EngineEvent, ExchangeStats, OrderId, OrderStatus, Trade};

/// Bounded, query-optimized projections built by folding engine events.
#[derive(Debug)]
pub struct MemoryReadModel {
    inner: RwLock<Inner>,
    trade_capacity: usize,
}

#[derive(Debug, Default)]
struct Inner {
    stats: ExchangeStats,
    trades: Vec<Trade>,
    statuses: HashMap<OrderId, OrderStatus>,
}

impl MemoryReadModel {
    /// Create a read model retaining the most recent `trade_capacity` trades.
    #[must_use]
    pub fn new(trade_capacity: usize) -> Self {
        MemoryReadModel {
            inner: RwLock::new(Inner::default()),
            trade_capacity: trade_capacity.max(1),
        }
    }
}

impl Default for MemoryReadModel {
    fn default() -> Self {
        MemoryReadModel::new(1024)
    }
}

#[async_trait]
impl ReadModel for MemoryReadModel {
    async fn apply(&self, event: &EngineEvent) {
        let mut inner = self.inner.write();
        match event {
            EngineEvent::Traded { trade } => {
                inner.stats.trades += 1;
                inner.stats.traded_notional += trade.notional();
                inner.trades.push(trade.clone());
                let overflow = inner.trades.len().saturating_sub(self.trade_capacity);
                if overflow > 0 {
                    inner.trades.drain(0..overflow);
                }
            }
            EngineEvent::OrderAccepted {
                order_id, status, ..
            } => {
                inner.stats.orders_accepted += 1;
                inner.statuses.insert(*order_id, *status);
            }
            EngineEvent::OrderRejected { order_id, .. } => {
                inner.stats.orders_rejected += 1;
                if let Some(id) = order_id {
                    inner.statuses.insert(*id, OrderStatus::Rejected);
                }
            }
            EngineEvent::OrderCancelled { order_id, .. } => {
                inner.stats.orders_cancelled += 1;
                inner.statuses.insert(*order_id, OrderStatus::Cancelled);
            }
        }
        inner.stats.commands_sequenced = inner.stats.orders_accepted
            + inner.stats.orders_rejected
            + inner.stats.orders_cancelled;
    }

    async fn stats(&self) -> ExchangeStats {
        self.inner.read().stats
    }

    async fn recent_trades(&self, n: usize) -> Vec<Trade> {
        let inner = self.inner.read();
        inner.trades.iter().rev().take(n).cloned().collect()
    }

    async fn order_status(&self, id: OrderId) -> Option<OrderStatus> {
        self.inner.read().statuses.get(&id).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use matchcore_types::{Price, Quantity, Sequence, Symbol};

    fn trade(seq: u64) -> EngineEvent {
        EngineEvent::Traded {
            trade: Trade {
                sequence: Sequence(seq),
                symbol: Symbol::new("X").unwrap(),
                taker_order: OrderId(seq),
                maker_order: OrderId(seq + 100),
                price: Price::new(10).unwrap(),
                quantity: Quantity::new(2).unwrap(),
                executed_at: chrono_now(),
            },
        }
    }

    fn chrono_now() -> chrono::DateTime<chrono::Utc> {
        chrono::Utc::now()
    }

    #[tokio::test]
    async fn folds_trades_and_bounds_history() {
        let rm = MemoryReadModel::new(2);
        rm.apply(&trade(1)).await;
        rm.apply(&trade(2)).await;
        rm.apply(&trade(3)).await;
        let stats = rm.stats().await;
        assert_eq!(stats.trades, 3);
        assert_eq!(stats.traded_notional, 60);
        // Only the last 2 retained.
        let recent = rm.recent_trades(10).await;
        assert_eq!(recent.len(), 2);
        assert_eq!(recent[0].sequence, Sequence(3));
    }

    #[tokio::test]
    async fn tracks_order_status() {
        let rm = MemoryReadModel::default();
        rm.apply(&EngineEvent::OrderAccepted {
            sequence: Sequence(1),
            order_id: OrderId(7),
            status: OrderStatus::Open,
            remaining: 5,
        })
        .await;
        assert_eq!(rm.order_status(OrderId(7)).await, Some(OrderStatus::Open));
        rm.apply(&EngineEvent::OrderCancelled {
            sequence: Sequence(2),
            order_id: OrderId(7),
            cancelled_quantity: Quantity::new(5).unwrap(),
        })
        .await;
        assert_eq!(
            rm.order_status(OrderId(7)).await,
            Some(OrderStatus::Cancelled)
        );
        assert_eq!(rm.stats().await.orders_cancelled, 1);
    }
}
