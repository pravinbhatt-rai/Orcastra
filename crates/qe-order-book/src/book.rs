use qe_market_data::types::{
    BookLevel, MarketEvent, MarketEventKind, OrderBookIncrementalUpdate, OrderBookSnapshot,
    SequenceStatus,
};
use std::collections::{BTreeMap, HashMap};
use thiserror::Error;

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct BookKey {
    pub exchange: String,
    pub instrument: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Side {
    Bid,
    Ask,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BookState {
    AwaitingSnapshot,
    Valid,
    Invalid(BookError),
}

#[derive(Clone, Debug, Error, Eq, PartialEq)]
pub enum BookError {
    #[error("a snapshot is required")]
    SnapshotRequired,
    #[error("invalid price or quantity")]
    InvalidLevel,
    #[error("duplicate price in snapshot")]
    DuplicateLevel,
    #[error("locked or crossed book")]
    Crossed,
    #[error("sequence gap: expected {expected}, received {received}")]
    Gap { expected: u64, received: u64 },
    #[error("invalid sequence range")]
    InvalidSequence,
    #[error("snapshot older than current sequence")]
    OldSnapshot,
    #[error("instrument or decimal scale changed")]
    IdentityMismatch,
    #[error("book is stale")]
    Stale,
    #[error("event is not a depth snapshot or update")]
    UnsupportedEvent,
    #[error("unsupported market event schema version {0}")]
    UnsupportedSchema(u16),
    #[error("upstream reported a sequence gap")]
    UpstreamGap,
    #[error("receive timestamp moved backwards")]
    ClockRegression,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ApplyOutcome {
    SnapshotApplied,
    UpdateApplied,
    IgnoredOld,
}

#[derive(Clone, Debug)]
pub struct OrderBook {
    key: BookKey,
    price_scale: u8,
    quantity_scale: u8,
    bids: BTreeMap<i64, u64>,
    asks: BTreeMap<i64, u64>,
    state: BookState,
    last_sequence: Option<u64>,
    last_received_ns: Option<u64>,
    stale_after_ns: u64,
    last_ofi: Option<i128>,
    cumulative_ofi: Option<i128>,
}

impl OrderBook {
    pub fn new(key: BookKey, price_scale: u8, quantity_scale: u8, stale_after_ns: u64) -> Self {
        Self {
            key,
            price_scale,
            quantity_scale,
            bids: BTreeMap::new(),
            asks: BTreeMap::new(),
            state: BookState::AwaitingSnapshot,
            last_sequence: None,
            last_received_ns: None,
            stale_after_ns,
            last_ofi: None,
            cumulative_ofi: None,
        }
    }

    pub fn key(&self) -> &BookKey {
        &self.key
    }
    pub fn state(&self) -> &BookState {
        &self.state
    }
    pub fn last_sequence(&self) -> Option<u64> {
        self.last_sequence
    }
    pub fn scales(&self) -> (u8, u8) {
        (self.price_scale, self.quantity_scale)
    }

    fn invalidate<T>(&mut self, error: BookError) -> Result<T, BookError> {
        self.state = BookState::Invalid(error.clone());
        Err(error)
    }

    /// Call with the same local clock domain as received_at_unix_ns.
    pub fn check_freshness(&mut self, now_ns: u64) -> Result<(), BookError> {
        if self.state != BookState::Valid {
            return Err(BookError::SnapshotRequired);
        }
        let Some(last) = self.last_received_ns else {
            return Err(BookError::SnapshotRequired);
        };
        if now_ns < last {
            return self.invalidate(BookError::ClockRegression);
        }
        if now_ns - last > self.stale_after_ns {
            return self.invalidate(BookError::Stale);
        }
        Ok(())
    }

    pub fn apply(&mut self, event: &MarketEvent) -> Result<ApplyOutcome, BookError> {
        if event.schema_version != 1 {
            return self.invalidate(BookError::UnsupportedSchema(event.schema_version));
        }
        if event.sequence_status == SequenceStatus::Gap {
            return self.invalidate(BookError::UpstreamGap);
        }
        if event.exchange != self.key.exchange
            || event.instrument_id != self.key.instrument
            || event.price_scale != self.price_scale
            || event.quantity_scale != self.quantity_scale
        {
            return self.invalidate(BookError::IdentityMismatch);
        }
        match &event.event_type {
            MarketEventKind::OrderBookSnapshot(snapshot) => {
                self.replace_snapshot(snapshot, event.received_at_unix_ns)
            }
            MarketEventKind::OrderBookIncrementalUpdate(update) => {
                self.apply_update(update, event.received_at_unix_ns)
            }
            _ => Err(BookError::UnsupportedEvent),
        }
    }

    fn validate_time(&mut self, received: u64) -> Result<(), BookError> {
        if self.last_received_ns.is_some_and(|last| received < last) {
            return self.invalidate(BookError::ClockRegression);
        }
        Ok(())
    }

    fn replace_snapshot(
        &mut self,
        snapshot: &OrderBookSnapshot,
        received: u64,
    ) -> Result<ApplyOutcome, BookError> {
        self.validate_time(received)?;
        if self.state == BookState::Valid
            && self
                .last_sequence
                .is_some_and(|last| snapshot.last_update_id < last)
        {
            return self.invalidate(BookError::OldSnapshot);
        }
        let build = |levels: &[BookLevel]| -> Result<BTreeMap<i64, u64>, BookError> {
            let mut side = BTreeMap::new();
            for level in levels {
                if level.price_units <= 0 || level.quantity_units == 0 {
                    return Err(BookError::InvalidLevel);
                }
                if side
                    .insert(level.price_units, level.quantity_units)
                    .is_some()
                {
                    return Err(BookError::DuplicateLevel);
                }
            }
            Ok(side)
        };
        let (bids, asks) = match (build(&snapshot.bids), build(&snapshot.asks)) {
            (Ok(b), Ok(a)) => (b, a),
            (Err(e), _) | (_, Err(e)) => return self.invalidate(e),
        };
        if crossed(&bids, &asks) {
            return self.invalidate(BookError::Crossed);
        }
        self.bids = bids;
        self.asks = asks;
        self.last_sequence = Some(snapshot.last_update_id);
        self.last_received_ns = Some(received);
        self.state = BookState::Valid;
        self.last_ofi = None;
        self.cumulative_ofi = Some(0);
        Ok(ApplyOutcome::SnapshotApplied)
    }

    fn apply_update(
        &mut self,
        update: &OrderBookIncrementalUpdate,
        received: u64,
    ) -> Result<ApplyOutcome, BookError> {
        if self.state != BookState::Valid {
            return Err(BookError::SnapshotRequired);
        }
        self.validate_time(received)?;
        if self
            .last_received_ns
            .is_some_and(|last| received.saturating_sub(last) > self.stale_after_ns)
        {
            return self.invalidate(BookError::Stale);
        }
        let last = self.last_sequence.ok_or(BookError::SnapshotRequired)?;
        if update.first_update_id > update.final_update_id {
            return self.invalidate(BookError::InvalidSequence);
        }
        if update.final_update_id <= last {
            return Ok(ApplyOutcome::IgnoredOld);
        }
        let expected = last.checked_add(1).ok_or(BookError::InvalidSequence)?;
        if update.first_update_id > expected {
            return self.invalidate(BookError::Gap {
                expected,
                received: update.first_update_id,
            });
        }
        if update
            .bids
            .iter()
            .chain(&update.asks)
            .any(|l| l.price_units <= 0)
        {
            return self.invalidate(BookError::InvalidLevel);
        }
        // Validate the final state, allowing a batch to move both sides at once.
        // Keep a small undo log so a rejected batch never partially changes levels.
        let previous_quote = crate::metrics::quote(&self.bids, &self.asks);
        let mut undo = Vec::with_capacity(update.bids.len() + update.asks.len());
        for (side, levels) in [(Side::Bid, &update.bids), (Side::Ask, &update.asks)] {
            let map = match side {
                Side::Bid => &mut self.bids,
                Side::Ask => &mut self.asks,
            };
            for level in levels {
                let previous = if level.quantity_units == 0 {
                    map.remove(&level.price_units)
                } else {
                    map.insert(level.price_units, level.quantity_units)
                };
                undo.push((side, level.price_units, previous));
            }
        }
        if crossed(&self.bids, &self.asks) {
            for (side, price, previous) in undo.into_iter().rev() {
                let map = match side {
                    Side::Bid => &mut self.bids,
                    Side::Ask => &mut self.asks,
                };
                match previous {
                    Some(qty) => {
                        map.insert(price, qty);
                    }
                    None => {
                        map.remove(&price);
                    }
                }
            }
            return self.invalidate(BookError::Crossed);
        }
        let current_quote = crate::metrics::quote(&self.bids, &self.asks);
        self.last_ofi = previous_quote
            .zip(current_quote)
            .map(|(a, b)| crate::metrics::ofi(a, b));
        self.cumulative_ofi = match (self.cumulative_ofi, self.last_ofi) {
            (Some(total), Some(flow)) => total.checked_add(flow),
            _ => None,
        };
        self.last_sequence = Some(update.final_update_id);
        self.last_received_ns = Some(received);
        Ok(ApplyOutcome::UpdateApplied)
    }

    /// A view is only available after a valid snapshot and before the stale deadline.
    pub fn view(&mut self, now_ns: u64) -> Result<crate::metrics::BookView<'_>, BookError> {
        self.check_freshness(now_ns)?;
        Ok(crate::metrics::BookView {
            bids: &self.bids,
            asks: &self.asks,
            last_ofi: self.last_ofi,
            cumulative_ofi: self.cumulative_ofi,
        })
    }
}

fn crossed(bids: &BTreeMap<i64, u64>, asks: &BTreeMap<i64, u64>) -> bool {
    matches!((bids.last_key_value(), asks.first_key_value()), (Some((b,_)), Some((a,_))) if b >= a)
}

pub struct BookManager {
    books: HashMap<BookKey, OrderBook>,
    stale_after_ns: u64,
}

impl BookManager {
    pub fn new(stale_after_ns: u64) -> Self {
        Self {
            books: HashMap::new(),
            stale_after_ns,
        }
    }

    pub fn apply(&mut self, event: &MarketEvent) -> Result<ApplyOutcome, BookError> {
        if !matches!(
            event.event_type,
            MarketEventKind::OrderBookSnapshot(_) | MarketEventKind::OrderBookIncrementalUpdate(_)
        ) {
            return Err(BookError::UnsupportedEvent);
        }
        let key = BookKey {
            exchange: event.exchange.clone(),
            instrument: event.instrument_id.clone(),
        };
        let book = self.books.entry(key.clone()).or_insert_with(|| {
            OrderBook::new(
                key,
                event.price_scale,
                event.quantity_scale,
                self.stale_after_ns,
            )
        });
        book.apply(event)
    }

    pub fn book_mut(&mut self, key: &BookKey) -> Option<&mut OrderBook> {
        self.books.get_mut(key)
    }
    pub fn len(&self) -> usize {
        self.books.len()
    }
    pub fn is_empty(&self) -> bool {
        self.books.is_empty()
    }
}
