//! Commands: the write-side inputs the sequencer totally orders.

use serde::{Deserialize, Serialize};

use crate::ids::OrderId;
use crate::order::NewOrder;

/// A client intent submitted to the exchange. Commands are the only way to
/// mutate the book; the sequencer stamps each with a monotonic sequence,
/// giving a deterministic, replayable command log (the write side of CQRS).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum Command {
    /// Place a new order.
    Place(NewOrder),
    /// Cancel a resting order by id.
    Cancel {
        /// The order to cancel.
        order_id: OrderId,
    },
}

impl Command {
    /// A stable wire name for metrics/logging.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Command::Place(_) => "place",
            Command::Cancel { .. } => "cancel",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{ClientId, Price, Quantity, Symbol};
    use crate::order::{OrderType, Side, TimeInForce};

    #[test]
    fn command_kind() {
        let place = Command::Place(
            NewOrder::new(
                ClientId::new("a").unwrap(),
                Symbol::new("X").unwrap(),
                Side::Buy,
                OrderType::Limit,
                Price::new(1),
                Quantity::new(1).unwrap(),
                TimeInForce::Gtc,
            )
            .unwrap(),
        );
        assert_eq!(place.kind(), "place");
        assert_eq!(
            Command::Cancel {
                order_id: OrderId(1)
            }
            .kind(),
            "cancel"
        );
    }

    #[test]
    fn command_roundtrips_json() {
        let c = Command::Cancel {
            order_id: OrderId(7),
        };
        let json = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Command>(&json).unwrap(), c);
    }
}
