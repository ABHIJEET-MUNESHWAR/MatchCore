//! HTTP wiring: builds the engine, GraphQL schema, and axum router.

use std::sync::Arc;

use async_graphql::http::{playground_source, GraphQLPlaygroundConfig};
use async_graphql_axum::{GraphQL, GraphQLSubscription};
use axum::{
    extract::State,
    response::{Html, IntoResponse},
    routing::get,
    Router,
};
use metrics_exporter_prometheus::PrometheusHandle;

use matchcore_ai::MarketAdvisor;
use matchcore_api::{build_schema, ApiContext, MatchCoreSchema};
use matchcore_core::{EngineConfig, ExchangeEngine, SimpleRiskGate};
use matchcore_infra::{BroadcastEventSink, MemoryReadModel, MemoryWriteAheadLog};
use matchcore_resilience::SystemClock;

/// The assembled exchange engine and its broadcast sink.
pub struct EngineBundle {
    /// The exchange engine.
    pub engine: Arc<ExchangeEngine<SystemClock>>,
    /// The broadcast sink used for subscriptions.
    pub events: Arc<BroadcastEventSink>,
}

/// Build an engine backed by in-memory adapters.
#[must_use]
pub fn build_engine(config: EngineConfig) -> EngineBundle {
    let wal = Arc::new(MemoryWriteAheadLog::new());
    let events = Arc::new(BroadcastEventSink::new(4096));
    let read_model = Arc::new(MemoryReadModel::new(2048));
    let risk = Arc::new(SimpleRiskGate::new(&config));
    let engine = Arc::new(ExchangeEngine::new(
        wal,
        events.clone(),
        read_model,
        risk,
        config,
    ));
    EngineBundle { engine, events }
}

/// Shared application state for the router.
#[derive(Clone)]
pub struct AppState {
    /// The GraphQL schema.
    pub schema: MatchCoreSchema,
    /// The Prometheus metrics handle.
    pub metrics: PrometheusHandle,
}

/// Build the full application state (engine + schema + metrics).
#[must_use]
pub fn build_state(advisor: Arc<dyn MarketAdvisor>, metrics: PrometheusHandle) -> AppState {
    let bundle = build_engine(EngineConfig::default());
    let context = ApiContext::new(bundle.engine, advisor, bundle.events);
    AppState {
        schema: build_schema(context),
        metrics,
    }
}

async fn graphql_playground() -> impl IntoResponse {
    Html(playground_source(
        GraphQLPlaygroundConfig::new("/graphql").subscription_endpoint("/graphql/ws"),
    ))
}

async fn health() -> &'static str {
    "ok"
}

async fn metrics_endpoint(State(state): State<AppState>) -> impl IntoResponse {
    state.metrics.render()
}

/// Build the axum router exposing GraphQL, health, and metrics.
pub fn build_router(state: AppState) -> Router {
    let schema = state.schema.clone();
    Router::new()
        .route(
            "/graphql",
            get(graphql_playground).post_service(GraphQL::new(schema.clone())),
        )
        .route_service("/graphql/ws", GraphQLSubscription::new(schema))
        .route("/health", get(health))
        .route("/metrics", get(metrics_endpoint))
        .with_state(state)
}

/// Await a Ctrl-C signal for graceful shutdown.
pub async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("shutdown signal received");
}
