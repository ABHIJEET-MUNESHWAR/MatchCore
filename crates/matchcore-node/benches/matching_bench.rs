//! Criterion benchmark for the price-time matching hot path.
//!
//! ## What is measured
//! * `rest_orders` - inserting N resting limit orders (BTreeMap + VecDeque).
//! * `match_sweep` - a single large taker sweeping N price levels.
//!
//! ## Complexity
//! * Insert / best-price lookup: `O(log P)` in the number of price levels `P`.
//! * A taker producing `F` fills across `L` levels: `O(F + L log P)`.
//!
//! Run with `cargo bench -p matchcore-node`.

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};

use matchcore_core::{OrderBook, RestingOrder};
use matchcore_types::ids::{ClientId, OrderId, Price, Quantity, Sequence};
use matchcore_types::Side;

fn resting(id: u64, qty: u64) -> RestingOrder {
    RestingOrder {
        id: OrderId(id),
        sequence: Sequence(id),
        client: ClientId::new("bench").expect("client"),
        remaining: Quantity::new(qty).expect("qty"),
    }
}

fn build_book(levels: u64) -> OrderBook {
    let mut book = OrderBook::new();
    for i in 0..levels {
        // Ask side, ascending prices, one order per level.
        book.rest(
            Side::Sell,
            Price::new(1_000 + i).expect("price"),
            resting(i + 1, 1),
        );
    }
    book
}

fn bench_rest(c: &mut Criterion) {
    let mut group = c.benchmark_group("rest_orders");
    for &levels in &[100u64, 1_000, 10_000] {
        group.throughput(Throughput::Elements(levels));
        group.bench_with_input(
            BenchmarkId::from_parameter(levels),
            &levels,
            |b, &levels| {
                b.iter(|| build_book(levels));
            },
        );
    }
    group.finish();
}

fn bench_match_sweep(c: &mut Criterion) {
    let mut group = c.benchmark_group("match_sweep");
    for &levels in &[100u64, 1_000, 10_000] {
        group.throughput(Throughput::Elements(levels));
        group.bench_with_input(
            BenchmarkId::from_parameter(levels),
            &levels,
            |b, &levels| {
                b.iter_batched(
                    || build_book(levels),
                    |mut book| {
                        // A buy taker priced above the top of book sweeps every level.
                        book.match_taker(
                            Side::Buy,
                            Some(Price::new(1_000 + levels + 1).expect("price")),
                            Quantity::new(levels).expect("qty"),
                        )
                    },
                    criterion::BatchSize::SmallInput,
                );
            },
        );
    }
    group.finish();
}

criterion_group!(benches, bench_rest, bench_match_sweep);
criterion_main!(benches);
