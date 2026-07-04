//! A broadcast-based event sink that is also a subscribable event stream.

use async_trait::async_trait;
use futures::stream::{BoxStream, StreamExt};
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;

use matchcore_core::{EventSink, EventStream};
use matchcore_types::EngineEvent;

/// A fan-out sink built on a Tokio broadcast channel. Publishing is lock-free
/// for readers; each subscriber receives every event published after it joined.
#[derive(Debug, Clone)]
pub struct BroadcastEventSink {
    tx: broadcast::Sender<EngineEvent>,
}

impl BroadcastEventSink {
    /// Create a sink with the given per-subscriber buffer capacity.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        let (tx, _rx) = broadcast::channel(capacity);
        BroadcastEventSink { tx }
    }

    /// The number of active subscribers.
    #[must_use]
    pub fn subscriber_count(&self) -> usize {
        self.tx.receiver_count()
    }
}

impl Default for BroadcastEventSink {
    fn default() -> Self {
        BroadcastEventSink::new(1024)
    }
}

#[async_trait]
impl EventSink for BroadcastEventSink {
    async fn publish(&self, event: EngineEvent) {
        // A send error only means there are no subscribers; that is fine.
        let _ = self.tx.send(event);
    }
}

impl EventStream for BroadcastEventSink {
    fn subscribe(&self) -> BoxStream<'static, EngineEvent> {
        BroadcastStream::new(self.tx.subscribe())
            .filter_map(|r| async move { r.ok() })
            .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use matchcore_types::{OrderId, OrderStatus, Sequence};

    fn ev(seq: u64) -> EngineEvent {
        EngineEvent::OrderAccepted {
            sequence: Sequence(seq),
            order_id: OrderId(seq),
            status: OrderStatus::Open,
            remaining: 1,
        }
    }

    #[tokio::test]
    async fn subscribers_receive_published_events() {
        let sink = BroadcastEventSink::new(8);
        let mut stream = sink.subscribe();
        assert_eq!(sink.subscriber_count(), 1);
        sink.publish(ev(1)).await;
        let received = stream.next().await.unwrap();
        assert_eq!(received.sequence(), Sequence(1));
    }

    #[tokio::test]
    async fn publish_without_subscribers_is_ok() {
        let sink = BroadcastEventSink::new(8);
        sink.publish(ev(1)).await;
        assert_eq!(sink.subscriber_count(), 0);
    }
}
