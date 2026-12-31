use proptest::prelude::*;
use qe_market_data::types::{
    BookLevel, InstrumentSpec, MarketEvent, MarketEventKind, OrderBookIncrementalUpdate,
    OrderBookSnapshot, SequenceStatus,
};
use qe_order_book::{ApplyOutcome, BookError, BookKey, BookManager, BookState, OrderBook};
use std::collections::BTreeMap;

fn level(p: i64, q: u64) -> BookLevel {
    BookLevel {
        price_units: p,
        quantity_units: q,
    }
}

fn event(symbol: &str, kind: MarketEventKind, time: u64) -> MarketEvent {
    let spec = InstrumentSpec::from_exchange_rules(symbol, "1", "1").unwrap();
    MarketEvent::new("test", &spec, kind, None, time, SequenceStatus::InOrder)
}

fn snapshot(
    symbol: &str,
    seq: u64,
    bids: Vec<BookLevel>,
    asks: Vec<BookLevel>,
    time: u64,
) -> MarketEvent {
    event(
        symbol,
        MarketEventKind::OrderBookSnapshot(OrderBookSnapshot {
            last_update_id: seq,
            bids,
            asks,
        }),
        time,
    )
}

fn update(
    symbol: &str,
    first: u64,
    last: u64,
    bids: Vec<BookLevel>,
    asks: Vec<BookLevel>,
    time: u64,
) -> MarketEvent {
    event(
        symbol,
        MarketEventKind::OrderBookIncrementalUpdate(OrderBookIncrementalUpdate {
            first_update_id: first,
            final_update_id: last,
            bids,
            asks,
        }),
        time,
    )
}

fn book() -> OrderBook {
    OrderBook::new(
        BookKey {
            exchange: "test".into(),
            instrument: "ABC".into(),
        },
        0,
        0,
        100,
    )
}

fn initial() -> MarketEvent {
    snapshot(
        "ABC",
        10,
        vec![level(100, 6), level(99, 4)],
        vec![level(102, 2), level(103, 8)],
        1,
    )
}

fn close(actual: Option<f64>, expected: f64) {
    assert!((actual.unwrap() - expected).abs() < 1e-10);
}

#[test]
fn snapshot_metrics_and_flow_match_hand_calculation() {
    let mut b = book();
    assert_eq!(b.apply(&initial()), Ok(ApplyOutcome::SnapshotApplied));
    let view = b.view(1).unwrap();
    assert_eq!(view.best_bid(), Some((100, 6)));
    assert_eq!(view.best_ask(), Some((102, 2)));
    assert_eq!(view.total_depth(), (10, 10));
    let m = view.metrics(2, 1);
    close(m.spread, 2.0);
    close(m.relative_spread, 2.0 / 101.0);
    close(m.midprice, 101.0);
    close(m.weighted_midprice, 100.5);
    close(m.microprice, 101.5);
    close(m.l1_imbalance, 0.5);
    close(m.depth_imbalance, 0.0);
    close(m.bid_concentration, 0.6);
    close(m.ask_concentration, 0.2);
    close(m.volume_weighted_pressure, -32.0 / 2024.0);
    assert_eq!(
        b.apply(&update(
            "ABC",
            11,
            12,
            vec![level(100, 8)],
            vec![level(102, 1)],
            2
        )),
        Ok(ApplyOutcome::UpdateApplied)
    );
    let m = b.view(2).unwrap().metrics(2, 1);
    assert_eq!(m.last_ofi, Some(3));
    assert_eq!(m.cumulative_ofi, Some(3));
    b.apply(&update("ABC", 13, 13, vec![level(101, 5)], vec![], 3))
        .unwrap();
    assert_eq!(b.view(3).unwrap().metrics(2, 1).last_ofi, Some(5));
}

#[test]
fn gaps_duplicates_and_snapshot_recovery() {
    let mut b = book();
    assert_eq!(
        b.apply(&update("ABC", 1, 1, vec![], vec![], 1)),
        Err(BookError::SnapshotRequired)
    );
    b.apply(&initial()).unwrap();
    assert_eq!(
        b.apply(&update("ABC", 9, 10, vec![], vec![], 2)),
        Ok(ApplyOutcome::IgnoredOld)
    );
    assert_eq!(
        b.apply(&update("ABC", 10, 12, vec![level(100, 0)], vec![], 3)),
        Ok(ApplyOutcome::UpdateApplied)
    );
    assert_eq!(b.view(3).unwrap().best_bid(), Some((99, 4)));
    assert_eq!(
        b.apply(&update("ABC", 14, 14, vec![], vec![], 4)),
        Err(BookError::Gap {
            expected: 13,
            received: 14
        })
    );
    assert!(b.view(4).is_err());
    assert_eq!(
        b.apply(&update("ABC", 13, 13, vec![], vec![], 5)),
        Err(BookError::SnapshotRequired)
    );
    b.apply(&snapshot(
        "ABC",
        15,
        vec![level(100, 1)],
        vec![level(102, 1)],
        6,
    ))
    .unwrap();
    assert_eq!(b.view(6).unwrap().metrics(1, 1).cumulative_ofi, Some(0));
}

#[test]
fn invalid_batches_staleness_and_clock_regression_are_not_usable() {
    let mut b = book();
    b.apply(&initial()).unwrap();
    assert_eq!(
        b.apply(&update("ABC", 11, 11, vec![level(103, 1)], vec![], 2)),
        Err(BookError::Crossed)
    );
    assert!(matches!(b.state(), BookState::Invalid(BookError::Crossed)));
    assert!(b.view(2).is_err());
    b.apply(&initial_with_time(3)).unwrap();
    assert_eq!(
        b.apply(&update("ABC", 11, 11, vec![level(0, 1)], vec![], 4)),
        Err(BookError::InvalidLevel)
    );
    b.apply(&initial_with_time(5)).unwrap();
    assert_eq!(b.view(106).err(), Some(BookError::Stale));
    b.apply(&initial_with_time(107)).unwrap();
    assert_eq!(
        b.apply(&update("ABC", 11, 11, vec![], vec![], 106)),
        Err(BookError::ClockRegression)
    );
}

fn initial_with_time(time: u64) -> MarketEvent {
    let mut e = initial();
    e.received_at_unix_ns = time;
    e
}

#[test]
fn snapshot_validation_and_independent_instruments() {
    let mut manager = BookManager::new(100);
    assert_eq!(
        manager.apply(&snapshot(
            "ABC",
            1,
            vec![level(100, 1), level(100, 2)],
            vec![],
            1
        )),
        Err(BookError::DuplicateLevel)
    );
    manager.apply(&initial()).unwrap();
    manager
        .apply(&snapshot(
            "XYZ",
            1,
            vec![level(20, 1)],
            vec![level(22, 1)],
            1,
        ))
        .unwrap();
    assert_eq!(manager.len(), 2);
    assert!(manager
        .apply(&update("ABC", 12, 12, vec![], vec![], 2))
        .is_err());
    let key = BookKey {
        exchange: "test".into(),
        instrument: "XYZ".into(),
    };
    assert_eq!(
        manager.book_mut(&key).unwrap().view(2).unwrap().best_bid(),
        Some((20, 1))
    );
}

proptest! {
    #[test]
    fn updates_match_reference(ops in prop::collection::vec((1_i64..100, 0_u64..1000), 1..250)) {
        let mut b = book();
        b.apply(&snapshot("ABC", 0, vec![], vec![level(101, 1)], 0)).unwrap();
        let mut reference = BTreeMap::new();
        for (i, (p, q)) in ops.into_iter().enumerate() {
            let seq = i as u64 + 1;
            b.apply(&update("ABC", seq, seq, vec![level(p, q)], vec![], seq)).unwrap();
            if q == 0 { reference.remove(&p); } else { reference.insert(p, q); }
            let view = b.view(seq).unwrap();
            let actual: Vec<_> = view.bid_levels(usize::MAX).collect();
            let expected: Vec<_> = reference.iter().rev().map(|(&p, &q)| (p, q)).collect();
            prop_assert_eq!(actual, expected);
            prop_assert_eq!(view.best_ask(), Some((101, 1)));
        }
    }
}

#[test]
fn rejects_unknown_schema_and_upstream_gap() {
    let mut b = book();
    b.apply(&initial()).unwrap();
    let mut e = update("ABC", 11, 11, vec![], vec![], 2);
    e.schema_version = 2;
    assert_eq!(b.apply(&e), Err(BookError::UnsupportedSchema(2)));
    assert!(b.view(2).is_err());
    b.apply(&initial_with_time(3)).unwrap();
    e.schema_version = 1;
    e.sequence_status = SequenceStatus::Gap;
    e.received_at_unix_ns = 4;
    assert_eq!(b.apply(&e), Err(BookError::UpstreamGap));
}

#[test]
fn spread_preserves_single_unit_at_large_prices() {
    let mut b = book();
    b.apply(&snapshot(
        "ABC",
        1,
        vec![level(i64::MAX - 2, 1)],
        vec![level(i64::MAX - 1, 1)],
        1,
    ))
    .unwrap();
    close(b.view(1).unwrap().metrics(1, 1).spread, 1.0);
}

#[test]
fn ask_flow_and_depth_imbalance_follow_quote_changes() {
    let mut b = book();
    b.apply(&snapshot(
        "ABC",
        1,
        vec![level(100, 9)],
        vec![level(102, 3), level(104, 1)],
        1,
    ))
    .unwrap();
    close(b.view(1).unwrap().metrics(2, 1).depth_imbalance, 5.0 / 13.0);
    // A better ask adds supply at the new best price.
    b.apply(&update("ABC", 2, 2, vec![], vec![level(101, 2)], 2))
        .unwrap();
    assert_eq!(b.view(2).unwrap().metrics(2, 1).last_ofi, Some(-2));
    // Removing the best ask exposes the next level.
    b.apply(&update("ABC", 3, 3, vec![], vec![level(101, 0)], 3))
        .unwrap();
    assert_eq!(b.view(3).unwrap().metrics(2, 1).last_ofi, Some(2));
}
