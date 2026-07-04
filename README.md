# MatchCore

[![CI](https://github.com/ABHIJEET-MUNESHWAR/MatchCore/actions/workflows/ci.yml/badge.svg)](https://github.com/ABHIJEET-MUNESHWAR/MatchCore/actions/workflows/ci.yml)
[![Rust](https://img.shields.io/badge/rust-1.89-orange.svg)](https://www.rust-lang.org)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](./LICENSE)
[![Tests](https://img.shields.io/badge/tests-60%20passing-brightgreen.svg)](#test-results)
[![Last commit](https://img.shields.io/github/last-commit/ABHIJEET-MUNESHWAR/MatchCore.svg)](https://github.com/ABHIJEET-MUNESHWAR/MatchCore/commits)

> A **deterministic central-limit-order-book (CLOB) exchange spine**: an order
> gateway feeds a single-writer sequencer that drives a price-time matching
> engine and a pre-trade risk gate, event-sourced to a write-ahead log for exact
> crash replay, with a CQRS read model, GraphQL API, generative-AI market
> advisor, and resilience on every I/O boundary.

---

## Table of Contents

- [Why MatchCore](#why-matchcore)
- [Architecture](#architecture)
- [Crate layout](#crate-layout)
- [Determinism and recovery](#determinism-and-recovery)
- [Order lifecycle](#order-lifecycle)
- [Complexity](#complexity)
- [Getting started](#getting-started)
- [GraphQL API](#graphql-api)
- [Observability](#observability)
- [Test results](#test-results)
- [Benchmarks](#benchmarks)
- [Docker](#docker)
- [Design guidelines mapping](#design-guidelines-mapping)

---

## Why MatchCore

Exchange cores must be **correct, deterministic, and recoverable** before they
are fast. MatchCore is built on three ideas:

1. **Single-writer sequencer.** One `tokio::Mutex` serialises every command,
   producing a total order. There are no data races on the book by construction.
2. **Command sourcing + write-ahead log.** Every command is journaled *before*
   it mutates state. A crash-restart replays the journal through the same code
   path and rebuilds byte-identical state.
3. **Ports and adapters.** The engine depends only on traits (`WriteAheadLog`,
   `EventSink`, `ReadModel`, `RiskGate`). In-memory adapters back tests; a
   range-partitioned Postgres WAL backs durability.

## Architecture

```mermaid
flowchart TD
    Client[GraphQL Client] -->|submitOrder / cancelOrder| API[matchcore-api<br/>async-graphql]
    API --> Engine[matchcore-core<br/>ExchangeEngine]
    subgraph Engine[matchcore-core ExchangeEngine]
        Limiter[Rate limiter] --> Seq[Single-writer sequencer]
        Seq --> Risk[Pre-trade risk gate]
        Risk --> Book[Price-time matching engine]
    end
    Seq -->|append before apply| WAL[(Write-ahead log)]
    Book -->|events| Sink[Event sink / broadcast]
    Sink --> Read[CQRS read model]
    Sink --> Subs[GraphQL subscribers]
    API -->|marketAdvice| AI[matchcore-ai<br/>market advisor]
    Read -->|stats / trades / status| API
    WAL -.->|replay on restart| Seq
```

## Crate layout

Dependencies point inward (hexagonal). Domain crates never depend on web or DB
frameworks.

| Crate | Responsibility | Depends on |
|---|---|---|
| `matchcore-types` | Pure domain: newtypes, orders, commands, events, stats | — |
| `matchcore-resilience` | Clock, timeout, retry, rate limiter, circuit breaker (generic over `Clock`) | — |
| `matchcore-core` | Matching engine, sequencer, risk gate, ports, replay | types, resilience |
| `matchcore-ai` | Heuristic + optional LLM market advisor (graceful fallback) | types, resilience |
| `matchcore-infra` | Memory + Postgres WAL, broadcast sink/stream, read model | types, core |
| `matchcore-api` | GraphQL schema: queries, mutations, subscription | types, core, ai, infra |
| `matchcore-node` | Composition root, axum server, CLI, benchmarks | all of the above |

## Determinism and recovery

```mermaid
sequenceDiagram
    participant C as Client
    participant E as ExchangeEngine
    participant W as WriteAheadLog
    participant B as Order Book
    participant R as Read Model
    C->>E: submit(command)
    E->>E: rate-limit admission
    E->>W: append(index, command)   Note right of W: write-ahead
    W-->>E: durable ack
    E->>B: apply(command) under single-writer lock
    B-->>E: events (accepted / traded / rejected)
    E->>R: project events
    E-->>C: receipt
    Note over E,B: On restart: replay(journal) -> apply() -> identical state
```

Rate limiting is an admission decision taken *outside* the journal, so it is the
only non-deterministic input and is never replayed. Everything downstream of the
WAL is a pure function of the command sequence.

## Order lifecycle

```mermaid
stateDiagram-v2
    [*] --> Open: limit rests
    [*] --> Filled: fully crossed
    [*] --> Rejected: risk / FOK unfilled / rate-limited
    Open --> PartiallyFilled: partial cross
    PartiallyFilled --> Filled: remainder crosses
    Open --> Cancelled: cancelOrder
    PartiallyFilled --> Cancelled: cancelOrder
    Filled --> [*]
    Cancelled --> [*]
    Rejected --> [*]
```

## Complexity

Let `P` = distinct price levels, `F` = fills produced by a taker, `L` = levels a
taker sweeps.

| Operation | Time | Space | Notes |
|---|---|---|---|
| Best bid / ask | `O(log P)` | `O(1)` | `BTreeMap` boundary |
| Rest a limit order | `O(log P)` | `O(1)` | level lookup + `VecDeque` push |
| Cancel by id | `O(log P + k)` | `O(1)` | `k` = queue depth at that level |
| Match a taker | `O(F + L log P)` | `O(F)` | price-time priority sweep |
| FOK pre-check | `O(L)` | `O(1)` | non-mutating fillable scan |
| WAL replay | `O(N (F + L log P))` | `O(P)` | `N` = commands journaled |

## Getting started

```bash
# Build and test the whole workspace
cargo test --workspace --all-features

# Run a deterministic demo (no network, no RNG crate)
cargo run -p matchcore-node -- demo --orders 5000

# Serve the GraphQL API
cargo run -p matchcore-node -- serve --addr 0.0.0.0:8080
# Playground: http://localhost:8080/graphql
```

Demo output (reproducible byte-for-byte):

```text
MatchCore demo complete:
  commands sequenced : 5000
  orders accepted    : 5000
  orders rejected    : 0
  trades executed    : 3142
  traded notional    : 9585763
  acceptance rate    : 1.0000
```

## GraphQL API

The schema is built with `limit_depth(12)` and `limit_complexity(512)`.

| Kind | Field | Purpose |
|---|---|---|
| Query | `apiVersion` | Build version |
| Query | `exchangeStats` | Aggregate counters and acceptance rate |
| Query | `orderStatus(orderId)` | Current lifecycle status of an order |
| Query | `recentTrades(limit)` | Most recent trades (capped at 500) |
| Query | `topOfBook(symbol)` | Best bid / ask for a symbol |
| Query | `marketAdvice(symbol)` | Generative-AI liquidity / pressure read |
| Mutation | `submitOrder(order)` | Place a limit or market order |
| Mutation | `cancelOrder(orderId)` | Cancel a resting order |
| Subscription | `engineEvents` | Live stream of every engine event |

Example:

```graphql
mutation {
  submitOrder(order: {
    client: "acct-1", symbol: "SOL-USDC", side: BUY,
    orderType: LIMIT, price: 1000, quantity: 5, timeInForce: GTC
  }) { orderId status filledQuantity trades }
}
```

A ready-to-import [Postman collection](./postman/MatchCore.postman_collection.json)
covers every endpoint.

## Observability

- **Tracing**: structured JSON logs via `tracing-subscriber`.
- **Metrics**: Prometheus exposition at `/metrics` (commands sequenced, rate-
  limited, orders accepted / rejected / cancelled, trades).
- **Health**: `/health` returns `ok`.

## Test results

```text
cargo test --workspace --all-features
   matchcore-types ......... 23 passed
   matchcore-resilience .... 15 passed
   matchcore-core .......... (engine, book, risk, error) passed
   matchcore-ai ............ passed (heuristic + LLM fallback)
   matchcore-infra ......... passed (WAL, sink, read model)
   matchcore-api ........... passed (GraphQL roundtrip)
   matchcore-node .......... passed (deterministic demo)
   ----------------------------------------------------
   total: 60 passed; 0 failed
```

## Benchmarks

Criterion benchmarks live in `crates/matchcore-node/benches/matching_bench.rs`:

```bash
cargo bench -p matchcore-node
```

- `rest_orders` — inserting `N` resting limit orders (`O(log P)` each).
- `match_sweep` — one taker sweeping `N` price levels (`O(F + L log P)`).

## Docker

```bash
docker compose up --build                 # node only
docker compose --profile monitoring up    # + Prometheus on :9090
docker compose --profile postgres up      # + Postgres with partitioned WAL
```

The image is multi-stage (`rust:1.89-slim` → `debian:bookworm-slim`) and runs as
a non-root user (uid 10001).

## Design guidelines mapping

See [EVALUATION.md](./EVALUATION.md) for a point-by-point mapping of the
production-engineering guidelines to where they are enforced in this repo.
