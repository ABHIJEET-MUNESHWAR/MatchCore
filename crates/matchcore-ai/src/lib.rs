//! # matchcore-ai
//!
//! A generative-AI market advisor for the exchange. The [`MarketAdvisor`] trait
//! turns a [`MarketSnapshot`] (spread, depth imbalance, recent activity) into a
//! human-readable [`Advice`]. [`HeuristicAdvisor`] is always available and
//! dependency-free; the optional `llm` feature adds [`LlmAdvisor`], which calls
//! an OpenAI-compatible endpoint and **degrades to the heuristic on any
//! failure** so the network is never on the critical path.

#![forbid(unsafe_code)]

pub mod advisor;
#[cfg(feature = "llm")]
pub mod llm;

pub use advisor::{Advice, HeuristicAdvisor, MarketAdvisor, MarketSnapshot, PressureSignal};
#[cfg(feature = "llm")]
pub use llm::{LlmAdvisor, LlmConfig};
