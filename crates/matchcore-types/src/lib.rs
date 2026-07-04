//! # matchcore-types
//!
//! Pure, dependency-light domain types for the MatchCore exchange. No I/O, no
//! async — just the newtypes, enums, commands, and events that model a
//! central-limit-order-book (CLOB). Invariants are pushed to the type system:
//! prices and quantities are non-zero integer newtypes, a [`Side`] is a closed
//! enum, and an [`Order`] can only be built through validation.

#![forbid(unsafe_code)]

pub mod command;
pub mod event;
pub mod ids;
pub mod order;
pub mod stats;
pub mod trade;

pub use command::Command;
pub use event::{EngineEvent, RejectReason};
pub use ids::{ClientId, OrderId, Price, Quantity, Sequence, Symbol};
pub use order::{InvalidOrder, NewOrder, Order, OrderStatus, OrderType, Side, TimeInForce};
pub use stats::ExchangeStats;
pub use trade::Trade;
