//! Shared request context injected into every resolver.

use std::sync::Arc;

use matchcore_ai::MarketAdvisor;
use matchcore_core::ExchangeEngine;
use matchcore_infra::BroadcastEventSink;
use matchcore_resilience::SystemClock;

/// The dependency bundle exposed to GraphQL resolvers.
#[derive(Clone)]
pub struct ApiContext {
    /// The exchange engine (single-writer sequencer + matching).
    pub engine: Arc<ExchangeEngine<SystemClock>>,
    /// The market advisor (heuristic or LLM-backed).
    pub advisor: Arc<dyn MarketAdvisor>,
    /// The broadcast sink, used to build subscription streams.
    pub events: Arc<BroadcastEventSink>,
}

impl ApiContext {
    /// Assemble a new context.
    #[must_use]
    pub fn new(
        engine: Arc<ExchangeEngine<SystemClock>>,
        advisor: Arc<dyn MarketAdvisor>,
        events: Arc<BroadcastEventSink>,
    ) -> Self {
        ApiContext {
            engine,
            advisor,
            events,
        }
    }
}
