//! # matchcore-infra
//!
//! Concrete adapters implementing the `matchcore-core` ports. In-memory
//! variants back tests and single-node runs; the `postgres` feature adds a
//! durable, range-partitioned write-ahead log.

#![forbid(unsafe_code)]

pub mod read_model;
pub mod sink;
pub mod wal;

#[cfg(feature = "postgres")]
pub mod pg;

pub use read_model::MemoryReadModel;
pub use sink::BroadcastEventSink;
pub use wal::MemoryWriteAheadLog;

#[cfg(feature = "postgres")]
pub use pg::PgWriteAheadLog;
