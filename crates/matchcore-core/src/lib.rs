//! # matchcore-core
//!
//! The heart of the exchange: a deterministic, price-time-priority CLOB
//! matching engine driven by a single-writer sequencer, guarded by a
//! pre-trade risk gate, and event-sourced through pluggable ports (a
//! write-ahead log, an event sink, and a read model). The engine is pure
//! domain logic — all I/O lives behind the [`ports`] traits so it can be
//! unit-tested and deterministically replayed.

#![forbid(unsafe_code)]

pub mod book;
pub mod config;
pub mod engine;
pub mod error;
pub mod ports;
pub mod risk;

pub use book::{Fill, MatchOutcome, OrderBook, RestingOrder};
pub use config::EngineConfig;
pub use engine::{ExchangeEngine, SubmitReceipt};
pub use error::{CoreError, PortError};
pub use ports::{EventSink, EventStream, JournalEntry, ReadModel, WriteAheadLog};
pub use risk::{RiskDecision, RiskGate, SimpleRiskGate};
