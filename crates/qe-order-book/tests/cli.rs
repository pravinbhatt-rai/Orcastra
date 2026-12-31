use qe_market_data::types::{
    BookLevel, InstrumentSpec, MarketEvent, MarketEventKind, OrderBookIncrementalUpdate,
    OrderBookSnapshot, SequenceStatus,
};
use serde_json::Value;
use std::{
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn consumes_gateway_events_and_suppresses_invalid_observations() {
    let spec = InstrumentSpec::from_exchange_rules("ABC", "1", "1").unwrap();
    let level = |p, q| BookLevel {
        price_units: p,
        quantity_units: q,
    };
    let kinds = [
        MarketEventKind::OrderBookSnapshot(OrderBookSnapshot {
            last_update_id: 10,
            bids: vec![level(100, 2)],
            asks: vec![level(102, 3)],
        }),
        MarketEventKind::OrderBookIncrementalUpdate(OrderBookIncrementalUpdate {
            first_update_id: 12,
            final_update_id: 12,
            bids: vec![],
            asks: vec![],
        }),
        MarketEventKind::OrderBookSnapshot(OrderBookSnapshot {
            last_update_id: 15,
            bids: vec![level(99, 1)],
            asks: vec![level(102, 1)],
        }),
    ];
    let mut child = Command::new(env!("CARGO_BIN_EXE_order-book"))
        .env("BOOK_CLOCK", "event")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let input = child.stdin.as_mut().unwrap();
        for (i, kind) in kinds.into_iter().enumerate() {
            let event =
                MarketEvent::new("test", &spec, kind, None, i as u64, SequenceStatus::InOrder);
            writeln!(input, "{}", serde_json::to_string(&event).unwrap()).unwrap();
        }
    }
    drop(child.stdin.take());
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let observations: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(observations.len(), 3);
    assert_eq!(observations[0]["quote"]["bid_price"], 100);
    assert!(observations[1]["quote"].is_null());
    assert!(observations[1]["error"].is_string());
    assert_eq!(observations[2]["quote"]["bid_price"], 99);
}

#[test]
fn malformed_input_stops_the_stream() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_order-book"))
        .env("BOOK_CLOCK", "event")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"invalid json\n")
        .unwrap();
    drop(child.stdin.take());
    assert!(!child.wait_with_output().unwrap().status.success());
}

#[test]
fn live_mode_emits_staleness_when_input_is_idle() {
    use std::{
        io::{BufRead, BufReader},
        sync::mpsc,
        time::{Duration, SystemTime, UNIX_EPOCH},
    };
    let spec = InstrumentSpec::from_exchange_rules("ABC", "1", "1").unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64;
    let event = MarketEvent::new(
        "test",
        &spec,
        MarketEventKind::OrderBookSnapshot(OrderBookSnapshot {
            last_update_id: 1,
            bids: vec![BookLevel {
                price_units: 100,
                quantity_units: 1,
            }],
            asks: vec![BookLevel {
                price_units: 102,
                quantity_units: 1,
            }],
        }),
        None,
        now,
        SequenceStatus::Initial,
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_order-book"))
        .env("BOOK_CLOCK", "live")
        .env("BOOK_STALE_NS", "2000000000")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let (tx, rx) = mpsc::channel();
    let stdout = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().take(2) {
            let _ = tx.send(line);
        }
    });
    writeln!(
        child.stdin.as_mut().unwrap(),
        "{}",
        serde_json::to_string(&event).unwrap()
    )
    .unwrap();
    let first = rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    let expired = rx.recv_timeout(Duration::from_secs(6)).unwrap().unwrap();
    let first: Value = serde_json::from_str(&first).unwrap();
    let expired: Value = serde_json::from_str(&expired).unwrap();
    assert!(first["quote"].is_object());
    assert!(expired["quote"].is_null());
    assert_eq!(expired["error"], "book is stale");
    drop(child.stdin.take());
    assert!(child.wait().unwrap().success());
}
