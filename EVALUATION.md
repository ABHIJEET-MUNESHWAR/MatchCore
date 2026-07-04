# MatchCore — Self-Evaluation

How MatchCore satisfies each production-engineering guideline.

| # | Guideline | Where / How |
|---|---|---|
| 1 | SOLID principles | Ports (`WriteAheadLog`, `EventSink`, `ReadModel`, `RiskGate`) invert dependencies; each crate has one responsibility. |
| 2 | Microservices patterns | **Event sourcing** (command journal) + **CQRS** (WAL write-side, read model query-side); single-writer sequencer for total order. |
| 3 | Partitioning & sharding | `migrations/0001_init.sql` — `wal_journal` is `PARTITION BY RANGE (index)`; segments detachable without locking the tail. |
| 4 | Timeouts / retry / fault tolerance | `matchcore-resilience`: `with_timeout`, `retry` (equal-jitter, no RNG); WAL append wrapped in timeout + retry in `engine.rs`. |
| 5 | Rate limiting / circuit breaker | `RateLimiter` (token bucket) guards admission; `CircuitBreaker` available for outbound calls. |
| 6 | Error handling & recovery | `thiserror` domain errors (`CoreError`, `PortError`, `InvalidOrder`); no `unwrap` on runtime paths; crash recovery via `recover()` replay. |
| 7 | GraphQL over REST | `matchcore-api` with `async-graphql` 7 (>5 operations): 6 queries, 2 mutations, 1 subscription. |
| 8 | 100% meaningful test coverage | 60 tests across unit (types, book, risk, resilience), integration (GraphQL roundtrip), and determinism (demo replay). |
| 9 | Modular, composable structure | 7-crate hexagonal workspace; domain crates free of web/DB deps. |
| 10 | Idiomatic Rust | Newtypes with invariants (`Price`, `Quantity` non-zero), closed enums, `#[must_use]`, `#![forbid(unsafe_code)]`. |
| 11 | Canonical crate stack | tokio, serde, thiserror, async-graphql, axum, sqlx, tracing, metrics, criterion, proptest, mockall. |
| 12 | Generative / agentic AI | `matchcore-ai` heuristic advisor + optional LLM (`llm` feature) with graceful fallback on any error. |
| 13 | Generics / trait bounds | `ExchangeEngine<C: Clock>`, `RateLimiter<C>` generic over clock for deterministic tests. |
| 14 | Type-state / compile-time safety | `NewOrder::new` rejects illegal type/price/TIF combos; only valid orders are representable. |
| 15 | README + setup | Root README with TOC, mermaid diagrams, complexity table, real demo output, badges. |
| 16 | Performance | `BTreeMap` + `VecDeque` price-time book; release profile LTO + `codegen-units=1` + `panic=abort`. |
| 17 | Tokio runtime | Async I/O boundaries; single-writer lock never blocks the executor on CPU work. |
| 18 | Concurrency / batching | Broadcast fan-out to subscribers; read model folds events lock-guarded via `parking_lot`. |
| 19 | Logging & observability | `tracing` JSON logs, Prometheus `/metrics`, `/health`. |
| 20 | Edge cases | FOK unfilled, market-with-price, rate-limited, unknown-order cancel, empty book all covered by tests. |
| 21 | Composability | Adapters swap freely (memory vs Postgres WAL) behind ports. |
| 22 | Clean interfaces | Thin `SubmitReceipt` / DTO boundary; domain types never leak framework concerns. |
| 23 | Reusable components | `matchcore-resilience` reused verbatim across services. |
| 24 | Benchmarks + complexity | Criterion `matching_bench` + documented Big-O in README and bench header. |
| 25 | CI/CD | `.github/workflows/ci.yml`: fmt, clippy `-D warnings` (all features), test, `cargo audit`. |
| 26 | Docker | Multi-stage Dockerfile, non-root uid 10001, docker-compose with monitoring + postgres profiles. |
| 27 | Postman collection | `postman/MatchCore.postman_collection.json` covering every endpoint. |
| 28 | Self-evaluation | This document. |

## Verification snapshot

```text
cargo fmt --all --check          # clean
cargo clippy --all-features      # 0 warnings (-D warnings)
cargo test --workspace           # 60 passed; 0 failed
cargo run -p matchcore-node -- demo --orders 5000
  -> 5000 commands, 3142 trades, notional 9585763, acceptance 1.0000
```
