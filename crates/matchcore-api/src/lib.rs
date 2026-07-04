//! # matchcore-api
//!
//! The GraphQL surface for the exchange. [`build_schema`] wires the
//! [`Query`](schema::Query), [`Mutation`](schema::Mutation), and
//! [`Subscription`](schema::Subscription) roots to an [`ApiContext`].

#![forbid(unsafe_code)]

pub mod context;
pub mod model;
pub mod schema;

pub use context::ApiContext;
pub use schema::{build_schema, MatchCoreSchema, Mutation, Query, Subscription};
