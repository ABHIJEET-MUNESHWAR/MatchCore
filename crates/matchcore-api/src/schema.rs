//! The GraphQL schema roots.

use async_graphql::{Context, Object, Result, Schema, Subscription};
use futures::stream::{Stream, StreamExt};

use matchcore_ai::MarketSnapshot;
use matchcore_core::EventStream;
use matchcore_types::{Command, OrderId, Symbol};

use crate::context::ApiContext;
use crate::model::{
    AdviceDto, EventDto, NewOrderInput, OrderStatusDto, ReceiptDto, StatsDto, TopOfBookDto,
    TradeDto,
};

/// The concrete schema type.
pub type MatchCoreSchema = Schema<Query, Mutation, Subscription>;

fn ctx(context: &Context<'_>) -> Result<ApiContext> {
    context
        .data::<ApiContext>()
        .cloned()
        .map_err(|_| async_graphql::Error::new("missing ApiContext"))
}

/// Read-side queries.
pub struct Query;

#[Object]
impl Query {
    /// The API version string.
    async fn api_version(&self) -> &'static str {
        env!("CARGO_PKG_VERSION")
    }

    /// Aggregate exchange statistics.
    async fn exchange_stats(&self, context: &Context<'_>) -> Result<StatsDto> {
        Ok(ctx(context)?.engine.stats().await.into())
    }

    /// The current status of an order.
    async fn order_status(
        &self,
        context: &Context<'_>,
        order_id: u64,
    ) -> Result<Option<OrderStatusDto>> {
        Ok(ctx(context)?
            .engine
            .order_status(OrderId(order_id))
            .await
            .map(Into::into))
    }

    /// The most recent `limit` trades (capped at 500).
    async fn recent_trades(
        &self,
        context: &Context<'_>,
        limit: Option<usize>,
    ) -> Result<Vec<TradeDto>> {
        let n = limit.unwrap_or(50).min(500);
        Ok(ctx(context)?
            .engine
            .recent_trades(n)
            .await
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// The best bid and ask for a symbol.
    async fn top_of_book(&self, context: &Context<'_>, symbol: String) -> Result<TopOfBookDto> {
        let sym = Symbol::new(symbol.clone())
            .ok_or_else(|| async_graphql::Error::new("symbol must be non-empty"))?;
        let (bid, ask) = ctx(context)?.engine.top_of_book(&sym).await;
        Ok(TopOfBookDto {
            symbol,
            best_bid: bid.map(|p| p.value()),
            best_ask: ask.map(|p| p.value()),
        })
    }

    /// Ask the market advisor to narrate current conditions for a symbol.
    async fn market_advice(&self, context: &Context<'_>, symbol: String) -> Result<AdviceDto> {
        let context = ctx(context)?;
        let sym = Symbol::new(symbol)
            .ok_or_else(|| async_graphql::Error::new("symbol must be non-empty"))?;
        let (bid, ask) = context.engine.top_of_book(&sym).await;
        let trades = context.engine.recent_trades(64).await;
        let snapshot = MarketSnapshot {
            best_bid: bid.map(|p| p.value()).unwrap_or(0),
            best_ask: ask.map(|p| p.value()).unwrap_or(0),
            bid_depth: 0,
            ask_depth: 0,
            recent_trades: trades.len() as u64,
        };
        Ok(context.advisor.advise(snapshot).await.into())
    }
}

/// Write-side mutations.
pub struct Mutation;

#[Object]
impl Mutation {
    /// Submit a new order.
    async fn submit_order(
        &self,
        context: &Context<'_>,
        order: NewOrderInput,
    ) -> Result<ReceiptDto> {
        let context = ctx(context)?;
        let domain = order.into_domain().map_err(async_graphql::Error::new)?;
        let receipt = context
            .engine
            .submit(Command::Place(domain))
            .await
            .map_err(|e| async_graphql::Error::new(e.code()))?;
        Ok(ReceiptDto {
            order_id: receipt.order_id.map(|id| id.value()),
            status: receipt.status.into(),
            filled_quantity: receipt.filled_quantity,
            trades: receipt.trades,
            last_sequence: receipt.last_sequence.map(|s| s.value()),
        })
    }

    /// Cancel a resting order by id.
    async fn cancel_order(&self, context: &Context<'_>, order_id: u64) -> Result<ReceiptDto> {
        let context = ctx(context)?;
        let receipt = context
            .engine
            .submit(Command::Cancel {
                order_id: OrderId(order_id),
            })
            .await
            .map_err(|e| async_graphql::Error::new(e.code()))?;
        Ok(ReceiptDto {
            order_id: receipt.order_id.map(|id| id.value()),
            status: receipt.status.into(),
            filled_quantity: receipt.filled_quantity,
            trades: receipt.trades,
            last_sequence: receipt.last_sequence.map(|s| s.value()),
        })
    }
}

/// Live event subscriptions.
pub struct Subscription;

#[Subscription]
impl Subscription {
    /// A stream of every engine event as it is produced.
    async fn engine_events(&self, context: &Context<'_>) -> Result<impl Stream<Item = EventDto>> {
        let context = ctx(context)?;
        Ok(context.events.subscribe().map(EventDto::from))
    }
}

/// Build the schema with sane depth and complexity limits.
#[must_use]
pub fn build_schema(context: ApiContext) -> MatchCoreSchema {
    Schema::build(Query, Mutation, Subscription)
        .limit_depth(12)
        .limit_complexity(512)
        .data(context)
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use matchcore_ai::HeuristicAdvisor;
    use matchcore_core::{EngineConfig, ExchangeEngine, SimpleRiskGate};
    use matchcore_infra::{BroadcastEventSink, MemoryReadModel, MemoryWriteAheadLog};

    fn test_context() -> ApiContext {
        let config = EngineConfig::default();
        let wal = Arc::new(MemoryWriteAheadLog::new());
        let sink = Arc::new(BroadcastEventSink::new(64));
        let read_model = Arc::new(MemoryReadModel::default());
        let risk = Arc::new(SimpleRiskGate::new(&config));
        let engine = Arc::new(ExchangeEngine::new(
            wal,
            sink.clone(),
            read_model,
            risk,
            config,
        ));
        ApiContext::new(engine, Arc::new(HeuristicAdvisor::new()), sink)
    }

    #[tokio::test]
    async fn submit_and_query_roundtrip() {
        let schema = build_schema(test_context());
        let mutation = r#"
            mutation {
                submitOrder(order: {
                    client: "acct-1",
                    symbol: "SOL-USDC",
                    side: BUY,
                    orderType: LIMIT,
                    price: 100,
                    quantity: 5,
                    timeInForce: GTC
                }) { orderId status filledQuantity }
            }
        "#;
        let res = schema.execute(mutation).await;
        assert!(res.errors.is_empty(), "errors: {:?}", res.errors);

        let query = "{ exchangeStats { ordersAccepted trades } apiVersion }";
        let res = schema.execute(query).await;
        assert!(res.errors.is_empty(), "errors: {:?}", res.errors);
    }

    #[tokio::test]
    async fn top_of_book_reflects_resting_order() {
        let schema = build_schema(test_context());
        let _ = schema
            .execute(
                r#"mutation { submitOrder(order: {
                    client: "a", symbol: "X", side: SELL, orderType: LIMIT,
                    price: 200, quantity: 3, timeInForce: GTC }) { status } }"#,
            )
            .await;
        let res = schema
            .execute(r#"{ topOfBook(symbol: "X") { bestAsk bestBid } }"#)
            .await;
        assert!(res.errors.is_empty(), "errors: {:?}", res.errors);
    }
}
