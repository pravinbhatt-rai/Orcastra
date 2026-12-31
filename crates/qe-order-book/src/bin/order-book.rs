//! Consume gateway JSON lines and emit derived book observations.
use qe_market_data::types::{MarketEvent, MarketEventKind};
use qe_order_book::{ApplyOutcome, BookKey, BookManager, BookMetrics, Quote};
use serde::Serialize;
use std::{
    collections::HashMap,
    io::{self, BufRead, Write},
    sync::mpsc::{self, RecvTimeoutError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Serialize)]
struct Observation<'a> {
    exchange: &'a str,
    instrument: &'a str,
    received_at_unix_ns: u64,
    sequence: Option<u64>,
    quote: Option<Quote>,
    metrics: Option<BookMetrics>,
    error: Option<String>,
}

fn now_ns() -> Result<u64, Box<dyn std::error::Error>> {
    Ok(u64::try_from(
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
    )?)
}

fn emit(output: &mut impl Write, observation: &Observation<'_>) -> io::Result<()> {
    serde_json::to_writer(&mut *output, observation)?;
    writeln!(output)?;
    output.flush()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let stale_ns = std::env::var("BOOK_STALE_NS")
        .unwrap_or_else(|_| "30000000000".into())
        .parse::<u64>()?;
    if stale_ns == 0 {
        return Err("BOOK_STALE_NS must be positive".into());
    }
    let clock = std::env::var("BOOK_CLOCK").unwrap_or_else(|_| "live".into());
    let live = match clock.as_str() {
        "live" => true,
        "event" => false,
        _ => return Err("BOOK_CLOCK must be live or event".into()),
    };
    let mut books = BookManager::new(stale_ns);
    let mut active: HashMap<BookKey, u64> = HashMap::new();
    let (tx, rx) = mpsc::sync_channel(1024);
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let interval = Duration::from_nanos((stale_ns / 2).clamp(1_000_000, 1_000_000_000));
    let mut last_check = Instant::now();
    let mut output = io::BufWriter::new(io::stdout().lock());
    loop {
        if live && last_check.elapsed() >= interval {
            let now = now_ns()?;
            let mut expired = Vec::new();
            for (key, received) in &active {
                let book = books.book_mut(key).expect("active book exists");
                if let Err(error) = book.check_freshness(now) {
                    emit(
                        &mut output,
                        &Observation {
                            exchange: &key.exchange,
                            instrument: &key.instrument,
                            received_at_unix_ns: *received,
                            sequence: book.last_sequence(),
                            quote: None,
                            metrics: None,
                            error: Some(error.to_string()),
                        },
                    )?;
                    expired.push(key.clone());
                }
            }
            for key in expired {
                active.remove(&key);
            }
            last_check = Instant::now();
        }
        let line = match rx.recv_timeout(interval) {
            Ok(line) => line?,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let event: MarketEvent = match serde_json::from_str(&line) {
            Ok(event) => event,
            Err(error) => {
                eprintln!("invalid market event: {error}");
                return Err("input integrity lost; restart with fresh snapshots".into());
            }
        };
        if !matches!(
            event.event_type,
            MarketEventKind::OrderBookSnapshot(_) | MarketEventKind::OrderBookIncrementalUpdate(_)
        ) {
            continue;
        }
        let result = books.apply(&event);
        let key = BookKey {
            exchange: event.exchange.clone(),
            instrument: event.instrument_id.clone(),
        };
        let book = books.book_mut(&key).expect("depth event creates a book");
        let sequence = book.last_sequence();
        let applied = matches!(
            result,
            Ok(ApplyOutcome::SnapshotApplied | ApplyOutcome::UpdateApplied)
        );
        let mut error = result.err().map(|e| e.to_string());
        let (quote, metrics) = if error.is_none() {
            let now = if live {
                now_ns()?
            } else {
                event.received_at_unix_ns
            };
            match book.view(now) {
                Ok(view) => (view.quote(), Some(view.metrics(10, 1))),
                Err(e) => {
                    error = Some(e.to_string());
                    (None, None)
                }
            }
        } else {
            (None, None)
        };
        if error.is_some() {
            active.remove(&key);
        } else if applied {
            active.insert(key, event.received_at_unix_ns);
        }
        emit(
            &mut output,
            &Observation {
                exchange: &event.exchange,
                instrument: &event.instrument_id,
                received_at_unix_ns: event.received_at_unix_ns,
                sequence,
                quote,
                metrics,
                error,
            },
        )?;
    }
    Ok(())
}
