//! Outbound ports (hexagonal boundaries) the engine depends on.
//!
//! The engine never names a concrete database, broker, or socket — only these
//! traits. Adapters live in `matchcore-infra`. Keeping the boundary this thin
//! is what lets the engine be unit-tested with mocks and replayed offline.

use async_trait::async_trait;
use futures::stream::BoxStream;
use serde::{Deserialize, Serialize};

use matchcore_types::{Command, EngineEvent, ExchangeStats, OrderId, OrderStatus, Trade};

use crate::error::PortError;

/// One durable entry in the command journal (write-ahead log).
///
/// MatchCore is *command-sourced*: the WAL stores the ordered stream of
/// state-changing commands, not their effects. Because the matching engine is a
/// deterministic state machine, replaying this journal through the same `apply`
/// path rebuilds byte-identical book and read-model state after a crash. This
/// same journal is what a consensus layer (see the sibling RaftBook project)
/// would replicate across nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalEntry {
    /// Monotonic index giving the total order of applied commands.
    pub index: u64,
    /// The command that was applied.
    pub command: Command,
}

/// The durable, append-only write-ahead log of commands.
#[async_trait]
pub trait WriteAheadLog: Send + Sync + 'static {
    /// Durably append one entry *before* it is applied. Must be atomic.
    async fn append(&self, entry: &JournalEntry) -> Result<(), PortError>;

    /// Replay the entire journal in order, for crash recovery.
    async fn replay(&self) -> Result<Vec<JournalEntry>, PortError>;

    /// The highest index durably stored (`None` if empty).
    async fn last_index(&self) -> Result<Option<u64>, PortError>;
}

/// A fan-out sink for engine events feeding the CQRS read model and subscribers.
#[async_trait]
pub trait EventSink: Send + Sync + 'static {
    /// Publish an already-durable event to downstream consumers.
    async fn publish(&self, event: EngineEvent);
}

/// A subscribable stream of engine events (used by GraphQL subscriptions).
pub trait EventStream: Send + Sync + 'static {
    /// Subscribe to all future events.
    fn subscribe(&self) -> BoxStream<'static, EngineEvent>;
}

/// The CQRS read model: query-optimized projections built from the event log.
#[async_trait]
pub trait ReadModel: Send + Sync + 'static {
    /// Apply one event to the projection.
    async fn apply(&self, event: &EngineEvent);

    /// Current aggregate statistics.
    async fn stats(&self) -> ExchangeStats;

    /// The last `n` trades, most recent first.
    async fn recent_trades(&self, n: usize) -> Vec<Trade>;

    /// The current status of an order, if known.
    async fn order_status(&self, id: OrderId) -> Option<OrderStatus>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use matchcore_types::{RejectReason, Sequence};
    use mockall::mock;

    mock! {
        Wal {}
        #[async_trait]
        impl WriteAheadLog for Wal {
            async fn append(&self, entry: &JournalEntry) -> Result<(), PortError>;
            async fn replay(&self) -> Result<Vec<JournalEntry>, PortError>;
            async fn last_index(&self) -> Result<Option<u64>, PortError>;
        }
    }

    #[tokio::test]
    async fn mock_wal_appends() {
        let mut wal = MockWal::new();
        wal.expect_append().returning(|_| Ok(()));
        let entry = JournalEntry {
            index: 0,
            command: Command::Cancel {
                order_id: OrderId(1),
            },
        };
        assert!(wal.append(&entry).await.is_ok());
        let _ = EngineEvent::OrderRejected {
            sequence: Sequence(1),
            order_id: None,
            reason: RejectReason::NoLiquidity,
        };
    }
}
