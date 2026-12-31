use qe_market_data::types::{
    BookLevel, InstrumentSpec, MarketEvent, MarketEventKind, OrderBookIncrementalUpdate,
    OrderBookSnapshot, SequenceStatus,
};
use qe_order_book::{BookKey, BookManager, OrderBook};
use std::{hint::black_box, time::Instant};

fn level(p: i64, q: u64) -> BookLevel {
    BookLevel {
        price_units: p,
        quantity_units: q,
    }
}

fn event(spec: &InstrumentSpec, kind: MarketEventKind, time: u64) -> MarketEvent {
    MarketEvent::new("bench", spec, kind, None, time, SequenceStatus::InOrder)
}

fn snapshot(spec: &InstrumentSpec, n: i64) -> MarketEvent {
    event(
        spec,
        MarketEventKind::OrderBookSnapshot(OrderBookSnapshot {
            last_update_id: 0,
            bids: (0..n).map(|i| level(100_000 - i, 10)).collect(),
            asks: (0..n).map(|i| level(100_002 + i, 10)).collect(),
        }),
        0,
    )
}

fn fresh(spec: &InstrumentSpec) -> OrderBook {
    OrderBook::new(
        BookKey {
            exchange: "bench".into(),
            instrument: spec.symbol.clone(),
        },
        0,
        0,
        u64::MAX,
    )
}

fn measure(name: &str, iterations: u64, mut f: impl FnMut(u64)) {
    let start = Instant::now();
    for i in 0..iterations {
        f(i);
    }
    let elapsed = start.elapsed();
    println!(
        "{name}: {iterations} iterations, {:.1} ns/op",
        elapsed.as_nanos() as f64 / iterations as f64
    );
}

fn main() {
    let spec = InstrumentSpec::from_exchange_rules("ABC", "1", "1").unwrap();
    for n in [100, 1000] {
        let snap = snapshot(&spec, n);
        measure(&format!("snapshot/{n}_per_side"), 1000, |_| {
            let mut b = fresh(&spec);
            black_box(b.apply(black_box(&snap)).unwrap());
        });
        let mut b = fresh(&spec);
        b.apply(&snap).unwrap();
        measure(&format!("incremental/{n}_per_side"), 100_000, |i| {
            let seq = i + 1;
            let e = event(
                &spec,
                MarketEventKind::OrderBookIncrementalUpdate(OrderBookIncrementalUpdate {
                    first_update_id: seq,
                    final_update_id: seq,
                    bids: vec![level(100_000, 10 + i % 2)],
                    asks: vec![],
                }),
                seq,
            );
            black_box(b.apply(&e).unwrap());
        });
        measure(&format!("best_bid_ask/{n}_per_side"), 1_000_000, |i| {
            black_box(b.view(100_000 + i).unwrap().quote());
        });
        measure(&format!("metrics_top_10/{n}_per_side"), 100_000, |i| {
            black_box(b.view(100_000 + i).unwrap().metrics(10, 1));
        });
    }
    let specs: Vec<_> = (0..100)
        .map(|i| InstrumentSpec::from_exchange_rules(&format!("S{i}"), "1", "1").unwrap())
        .collect();
    let mut manager = BookManager::new(u64::MAX);
    for spec in &specs {
        manager.apply(&snapshot(spec, 100)).unwrap();
    }
    measure("multi_instrument/100", 100_000, |i| {
        let spec = &specs[i as usize % specs.len()];
        let seq = i / specs.len() as u64 + 1;
        let e = event(
            spec,
            MarketEventKind::OrderBookIncrementalUpdate(OrderBookIncrementalUpdate {
                first_update_id: seq,
                final_update_id: seq,
                bids: vec![level(100_000, 10)],
                asks: vec![],
            }),
            i + 1,
        );
        black_box(manager.apply(&e).unwrap());
    });
}
