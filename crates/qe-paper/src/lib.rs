use async_trait::async_trait;
use qe_exchange_sim::{
    Command, Config as SimulatorConfig, Delivery, DeliveryOutcome, Fault, Market, OmsDelivery,
    Order as SimOrder, Simulator,
};
use qe_market_data::{
    types::{MarketEvent, MarketEventKind},
    ChannelPublisher, ExchangeMarketDataAdapter, InstrumentSpec, Subscriptions,
};
use qe_oms::{Oms, OmsError, Order, OrderExecutor, PaperJournal, Side, Status, SubmitOrder};
use qe_order_book::{BookKey, BookManager};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use thiserror::Error;
use tokio::{
    sync::{mpsc, watch, Mutex},
    task::JoinHandle,
};
use uuid::Uuid;

const SIMULATOR_VERSION: i32 = 1;
const REPLAY_BATCH: i64 = 128;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PaperRuntimeConfig {
    pub symbol: String,
    pub instrument: InstrumentSpec,
    pub book_stale_after_ms: u64,
    pub readiness_timeout_secs: u64,
    pub event_capacity: usize,
}

#[derive(Debug, Error)]
pub enum PaperError {
    #[error("invalid paper runtime configuration: {0}")]
    Configuration(String),
    #[error(transparent)]
    Oms(#[from] OmsError),
    #[error(transparent)]
    MarketData(#[from] qe_market_data::MarketDataError),
    #[error(transparent)]
    Simulator(#[from] qe_exchange_sim::SimError),
    #[error(transparent)]
    Serialization(#[from] serde_json::Error),
    #[error("system clock is before the Unix epoch")]
    Clock,
    #[error("timed out waiting for a fresh synchronized Binance depth book")]
    StartupTimeout,
    #[error("paper replay disagrees with its durable journal")]
    Diverged,
    #[error("paper worker failed: {0}")]
    Worker(String),
}

impl PaperRuntimeConfig {
    fn validate(&self) -> Result<(), PaperError> {
        if self.symbol != self.instrument.symbol
            || self.symbol.is_empty()
            || self.symbol.len() > 20
            || !self
                .symbol
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() && !byte.is_ascii_lowercase())
            || !(100..=60_000).contains(&self.book_stale_after_ms)
            || !(1..=300).contains(&self.readiness_timeout_secs)
            || !(16..=16_384).contains(&self.event_capacity)
            || self.book_stale_after_ms.checked_mul(1_000_000).is_none()
        {
            return Err(PaperError::Configuration(
                "symbol, freshness, timeout, event capacity, or instrument specification is invalid"
                    .into(),
            ));
        }
        Ok(())
    }

    fn simulator(&self) -> SimulatorConfig {
        SimulatorConfig {
            execution_delay_ms: 0,
            acknowledgement_delay_ms: 0,
            impact_lots_per_tick: u64::MAX,
            depth_levels: 1,
            ..SimulatorConfig::default()
        }
    }

    fn journal_config(&self) -> Result<Value, serde_json::Error> {
        Ok(json!({
            "symbol": self.symbol,
            "instrument": self.instrument,
            "book_stale_after_ms": self.book_stale_after_ms,
            "simulator": self.simulator(),
        }))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum JournalInput {
    MarketData {
        event: MarketEvent,
        processed_at_unix_ns: u64,
    },
    Submit {
        simulator_order_id: u64,
        owner_id: u64,
        side: Side,
        price: Option<i64>,
        quantity: u64,
    },
    Cancel {
        simulator_order_id: u64,
    },
}

struct PaperState {
    simulator: Simulator,
    oms_delivery: OmsDelivery,
    books: BookManager,
    ever_saw_snapshot: bool,
    needs_resnapshot: bool,
}

struct PaperShared {
    oms: Oms,
    journal: PaperJournal,
    config: PaperRuntimeConfig,
    wall_start_ms: i64,
    state: Mutex<PaperState>,
    healthy: AtomicBool,
    market_ready: AtomicBool,
    ready_tx: watch::Sender<bool>,
    restart_tx: watch::Sender<bool>,
    resnapshot_requested: AtomicBool,
}

impl PaperShared {
    fn healthy(&self) -> bool {
        self.healthy.load(Ordering::Acquire)
    }

    fn ready(&self) -> bool {
        self.healthy() && self.market_ready.load(Ordering::Acquire)
    }

    fn fail(&self) {
        self.healthy.store(false, Ordering::Release);
        self.ready_tx.send_replace(false);
    }

    fn set_market_ready(&self, ready: bool) {
        self.market_ready.store(ready, Ordering::Release);
        self.ready_tx.send_replace(self.healthy() && ready);
    }

    fn request_resnapshot(&self) {
        if self
            .resnapshot_requested
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            self.restart_tx.send_replace(true);
        }
    }
}

#[derive(Clone)]
pub struct PaperHandle {
    shared: Arc<PaperShared>,
}

pub struct PaperRuntime {
    handle: PaperHandle,
    shutdown: watch::Sender<bool>,
    tasks: Vec<JoinHandle<Result<(), PaperError>>>,
    guard: Option<qe_oms::PaperRuntimeGuard>,
}

impl PaperRuntime {
    pub async fn start(
        oms: Oms,
        adapter: Arc<dyn ExchangeMarketDataAdapter>,
        config: PaperRuntimeConfig,
    ) -> Result<Self, PaperError> {
        config.validate()?;
        let now = unix_time_ms()?;
        let journal_config = config.journal_config()?;
        let (journal, guard) = oms
            .open_paper_journal(journal_config, SIMULATOR_VERSION, now)
            .await?;
        let run = journal.info().await?;
        let simulator = Simulator::new(config.simulator())?;
        let (ready_tx, _) = watch::channel(false);
        let (restart_tx, restart_rx) = watch::channel(false);
        let shared = Arc::new(PaperShared {
            oms,
            journal,
            config: config.clone(),
            wall_start_ms: run.wall_start_ms,
            state: Mutex::new(PaperState {
                simulator,
                oms_delivery: OmsDelivery::default(),
                books: BookManager::new(config.book_stale_after_ms * 1_000_000),
                ever_saw_snapshot: false,
                needs_resnapshot: false,
            }),
            healthy: AtomicBool::new(true),
            market_ready: AtomicBool::new(false),
            ready_tx,
            restart_tx,
            resnapshot_requested: AtomicBool::new(false),
        });
        let handle = PaperHandle {
            shared: shared.clone(),
        };
        replay(&shared).await?;
        refresh_market_readiness(&shared).await;

        let (shutdown, shutdown_rx) = watch::channel(false);
        let (events_tx, events_rx) = mpsc::channel(config.event_capacity);
        let symbols = vec![config.symbol.clone()];
        let feed_adapter = adapter;
        let feed_shared = shared.clone();
        let feed_stop = shutdown_rx.clone();
        let feed_restart = restart_rx;
        let feed = tokio::spawn(async move {
            let publisher = ChannelPublisher::new(events_tx);
            feed_supervisor(
                feed_shared,
                feed_adapter,
                symbols,
                publisher,
                feed_stop,
                feed_restart,
            )
            .await
        });
        let consumer_shared = shared.clone();
        let consumer_stop = shutdown_rx.clone();
        let consumer = tokio::spawn(async move {
            consume_market_events(consumer_shared.clone(), events_rx, consumer_stop).await
        });
        let timer_shared = shared.clone();
        let timer_stop = shutdown_rx.clone();
        let timer = tokio::spawn(async move { freshness_loop(timer_shared, timer_stop).await });
        let runtime = Self {
            handle: handle.clone(),
            shutdown,
            tasks: vec![feed, consumer, timer],
            guard: Some(guard),
        };

        if tokio::time::timeout(
            Duration::from_secs(config.readiness_timeout_secs),
            wait_until_ready(&shared),
        )
        .await
        .is_err()
        {
            let _ = runtime.shutdown().await;
            return Err(PaperError::StartupTimeout);
        }
        if let Err(error) = recover_unjournaled_oms_changes(&handle).await {
            if let Err(shutdown_error) = runtime.shutdown().await {
                tracing::error!(%shutdown_error, "paper workers failed during startup cleanup");
            }
            return Err(error);
        }
        Ok(runtime)
    }

    pub fn handle(&self) -> PaperHandle {
        self.handle.clone()
    }

    pub async fn shutdown(mut self) -> Result<(), PaperError> {
        let _ = self.shutdown.send(true);
        let mut first_error = None;
        for task in self.tasks.drain(..) {
            match task.await {
                Ok(Ok(())) => {}
                Ok(Err(error)) if first_error.is_none() => first_error = Some(error),
                Err(error) if first_error.is_none() => {
                    first_error = Some(PaperError::Worker(error.to_string()))
                }
                _ => {}
            }
        }
        if let Some(guard) = self.guard.take() {
            if let Err(error) = guard.release().await {
                if first_error.is_none() {
                    first_error = Some(PaperError::Oms(error));
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}

#[async_trait]
impl OrderExecutor for PaperHandle {
    fn is_ready(&self) -> bool {
        self.shared.ready()
    }

    async fn submit(&self, user_id: Uuid, request: SubmitOrder) -> Result<Order, OmsError> {
        validate_request(&self.shared.config, &request)?;
        if !self.shared.healthy() {
            return Err(OmsError::ExecutionUnavailable);
        }
        let mut state = self.shared.state.lock().await;
        ensure_fresh_book(&self.shared, &mut state).map_err(|_| OmsError::ExecutionUnavailable)?;
        let order = self
            .shared
            .oms
            .submit_for_paper_user(request, user_id, self.shared.journal.run_id())
            .await?;
        if let Err(error) =
            submit_existing_locked(&self.shared, &mut state, user_id, order.clone()).await
        {
            self.shared.fail();
            return Err(error);
        }
        self.shared.oms.get_for_user(user_id, order.id).await
    }

    async fn cancel(&self, user_id: Uuid, id: Uuid, key: &str) -> Result<Order, OmsError> {
        if !self.shared.healthy() {
            return Err(OmsError::ExecutionUnavailable);
        }
        let mut state = self.shared.state.lock().await;
        let order = self
            .shared
            .oms
            .cancel_for_paper_user(user_id, self.shared.journal.run_id(), id, key)
            .await?;
        if order.status == Status::PendingCancel {
            if let Err(error) =
                cancel_existing_locked(&self.shared, &mut state, user_id, order, key).await
            {
                self.shared.fail();
                return Err(error);
            }
        }
        self.shared.oms.get_for_user(user_id, id).await
    }

    async fn amend(
        &self,
        _user_id: Uuid,
        _id: Uuid,
        _key: &str,
        _quantity: i64,
        _price: Option<i64>,
    ) -> Result<Order, OmsError> {
        Err(OmsError::PaperUnsupported)
    }
}

fn validate_request(config: &PaperRuntimeConfig, request: &SubmitOrder) -> Result<(), OmsError> {
    request.validate()?;
    if request.venue != "paper" || request.instrument != config.symbol {
        return Err(OmsError::Validation(
            "paper mode accepts only the configured paper instrument".into(),
        ));
    }
    if let Some(price) = request.price {
        let price = u64::try_from(price)
            .map_err(|_| OmsError::Validation("price must be positive".into()))?;
        if price % config.instrument.tick_size_units != 0 {
            return Err(OmsError::Validation(
                "price must be a multiple of the instrument tick size".into(),
            ));
        }
    }
    let quantity = u64::try_from(request.quantity)
        .map_err(|_| OmsError::Validation("quantity must be positive".into()))?;
    if quantity % config.instrument.step_size_units != 0 {
        return Err(OmsError::Validation(
            "quantity must be a multiple of the instrument lot size".into(),
        ));
    }
    Ok(())
}

async fn submit_existing_locked(
    shared: &PaperShared,
    state: &mut PaperState,
    user_id: Uuid,
    order: Order,
) -> Result<(), OmsError> {
    validate_request(&shared.config, &order.request)?;
    ensure_fresh_book(shared, state).map_err(|_| OmsError::ExecutionUnavailable)?;
    let mapping = shared
        .journal
        .get_or_create_order_mapping(order.id, user_id)
        .await?;
    state
        .oms_delivery
        .register(mapping.simulator_order_id, mapping.oms_order_id)?;
    let input = JournalInput::Submit {
        simulator_order_id: mapping.simulator_order_id,
        owner_id: mapping.owner_id,
        side: order.request.side,
        price: order.request.price,
        quantity: u64::try_from(order.request.quantity)
            .map_err(|_| OmsError::Validation("quantity must be positive".into()))?,
    };
    let key = format!("submit:{}", order.id);
    execute_new_operation(shared, state, Some(&key), virtual_now(shared, state), input).await
}

async fn cancel_existing_locked(
    shared: &PaperShared,
    state: &mut PaperState,
    user_id: Uuid,
    order: Order,
    key: &str,
) -> Result<(), OmsError> {
    let mapping = shared
        .journal
        .get_or_create_order_mapping(order.id, user_id)
        .await?;
    state
        .oms_delivery
        .register(mapping.simulator_order_id, mapping.oms_order_id)?;
    let input = JournalInput::Cancel {
        simulator_order_id: mapping.simulator_order_id,
    };
    let operation_key = format!("cancel:{}:{key}", order.id);
    execute_new_operation(
        shared,
        state,
        Some(&operation_key),
        virtual_now(shared, state),
        input,
    )
    .await
}

async fn execute_new_operation(
    shared: &PaperShared,
    state: &mut PaperState,
    idempotency_key: Option<&str>,
    target_time_ms: u64,
    input: JournalInput,
) -> Result<(), OmsError> {
    let target = i64::try_from(target_time_ms).map_err(|_| OmsError::CorruptHistory)?;
    let payload = serde_json::to_value(&input).map_err(OmsError::from)?;
    let appended = match shared
        .journal
        .append_operation(idempotency_key, target, payload)
        .await
    {
        Ok(value) => value,
        Err(error) => return Err(error),
    };
    if !appended.inserted {
        return Ok(());
    }
    let deliveries = match simulate_input(state, &input, target_time_ms, &shared.config) {
        Ok(deliveries) => deliveries,
        Err(error) => {
            shared.fail();
            let _ = shared.journal.mark_diverged(&error.to_string()).await;
            return Err(OmsError::PaperDiverged);
        }
    };
    let encoded: Vec<Value> = deliveries
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<_, _>>()
        .map_err(OmsError::from)?;
    if let Err(error) = shared
        .journal
        .complete_operation(
            appended.sequence,
            target,
            unix_time_ms().map_err(|_| OmsError::CorruptHistory)?,
            &encoded,
        )
        .await
    {
        shared.fail();
        return Err(error);
    }
    deliver_reports(shared, state, appended.sequence, &deliveries).await
}

fn simulate_input(
    state: &mut PaperState,
    input: &JournalInput,
    target_time_ms: u64,
    config: &PaperRuntimeConfig,
) -> Result<Vec<Delivery>, PaperError> {
    match input {
        JournalInput::MarketData {
            event,
            processed_at_unix_ns,
        } => {
            if event.exchange != "binance_spot"
                || event.instrument_id != config.symbol
                || !matches!(
                    event.event_type,
                    MarketEventKind::OrderBookSnapshot(_)
                        | MarketEventKind::OrderBookIncrementalUpdate(_)
                )
            {
                return Err(PaperError::Configuration(
                    "journal contains an unexpected market-data instrument or event".into(),
                ));
            }
            let market = market_from_event(state, event, *processed_at_unix_ns, config);
            if let Some(market) = market {
                state
                    .simulator
                    .schedule(target_time_ms, Command::Market(market))?;
            }
        }
        JournalInput::Submit {
            simulator_order_id,
            owner_id,
            side,
            price,
            quantity,
        } => {
            state.simulator.schedule(
                target_time_ms,
                Command::Submit {
                    order: SimOrder {
                        id: *simulator_order_id,
                        owner: *owner_id,
                        side: *side,
                        price: *price,
                        quantity: *quantity,
                    },
                    fault: Fault::None,
                },
            )?;
        }
        JournalInput::Cancel { simulator_order_id } => state.simulator.schedule(
            target_time_ms,
            Command::Cancel {
                id: *simulator_order_id,
                fault: Fault::None,
            },
        )?,
    }
    let deliveries = state.simulator.advance(target_time_ms)?;
    if state.simulator.next_event_time().is_some() {
        return Err(PaperError::Configuration(
            "paper simulation unexpectedly queued a future action".into(),
        ));
    }
    Ok(deliveries)
}

fn market_from_event(
    state: &mut PaperState,
    event: &MarketEvent,
    processed_at_unix_ns: u64,
    config: &PaperRuntimeConfig,
) -> Option<Market> {
    if event.exchange != "binance_spot" || event.instrument_id != config.symbol {
        return None;
    }
    if !matches!(
        event.event_type,
        MarketEventKind::OrderBookSnapshot(_) | MarketEventKind::OrderBookIncrementalUpdate(_)
    ) {
        return None;
    }
    let result = state.books.apply(event);
    if let Err(error) = result {
        state.needs_resnapshot = true;
        tracing::warn!(%error, symbol = %config.symbol, "paper book invalidated");
        return None;
    }
    if matches!(event.event_type, MarketEventKind::OrderBookSnapshot(_)) {
        state.ever_saw_snapshot = true;
        state.needs_resnapshot = false;
    }
    let key = BookKey {
        exchange: "binance_spot".into(),
        instrument: config.symbol.clone(),
    };
    let quote = match state.books.book_mut(&key) {
        Some(book) => match book.view(processed_at_unix_ns) {
            Ok(view) => view.quote(),
            Err(error) => {
                state.needs_resnapshot = true;
                tracing::warn!(%error, symbol = %config.symbol, "paper book snapshot required");
                None
            }
        },
        None => None,
    };
    quote.and_then(|quote| {
        if quote.bid_quantity == 0
            || quote.ask_quantity == 0
            || quote.bid_quantity > i64::MAX as u64
            || quote.ask_quantity > i64::MAX as u64
        {
            return None;
        }
        Some(Market {
            bid: quote.bid_price,
            ask: quote.ask_price,
            bid_quantity: quote.bid_quantity,
            ask_quantity: quote.ask_quantity,
            volatility_ticks: 0,
        })
    })
}

async fn deliver_reports(
    shared: &PaperShared,
    state: &mut PaperState,
    operation_sequence: i64,
    deliveries: &[Delivery],
) -> Result<(), OmsError> {
    for (index, delivery) in deliveries.iter().enumerate() {
        let outcome = state
            .oms_delivery
            .deliver(&shared.oms, delivery.report.clone())
            .await?;
        if outcome == DeliveryOutcome::Buffered {
            shared.fail();
            return Err(OmsError::CorruptHistory);
        }
        shared
            .journal
            .mark_report_delivered(
                operation_sequence,
                i64::try_from(index).map_err(|_| OmsError::CorruptHistory)?,
                unix_time_ms().map_err(|_| OmsError::CorruptHistory)?,
            )
            .await?;
    }
    Ok(())
}

async fn replay(shared: &Arc<PaperShared>) -> Result<(), PaperError> {
    let mappings = shared.journal.mappings().await?;
    {
        let mut state = shared.state.lock().await;
        for mapping in mappings {
            if let Err(error) = state
                .oms_delivery
                .register(mapping.simulator_order_id, mapping.oms_order_id)
            {
                return diverged(shared, &error.to_string()).await;
            }
        }
    }

    let mut after = 0_i64;
    loop {
        let page = shared.journal.operations_after(after, REPLAY_BATCH).await?;
        if page.is_empty() {
            break;
        }
        for (index, operation) in page.iter().enumerate() {
            if operation.sequence != after + 1 {
                return diverged(shared, "operation sequence is discontinuous").await;
            }
            if !operation.completed
                && (!shared
                    .journal
                    .operations_after(operation.sequence, 1)
                    .await?
                    .is_empty()
                    || index + 1 < page.len())
            {
                return diverged(shared, "an incomplete operation is not the journal tail").await;
            }
            let expected = shared.journal.reports(operation.sequence).await?;
            if !operation.completed && !expected.is_empty() {
                return diverged(shared, "incomplete operation has persisted reports").await;
            }
            let input: JournalInput = match serde_json::from_value(operation.payload.clone()) {
                Ok(input) => input,
                Err(error) => return diverged(shared, &error.to_string()).await,
            };
            let target = match u64::try_from(operation.target_time_ms) {
                Ok(target) => target,
                Err(_) => return diverged(shared, "negative operation time").await,
            };
            let actual = {
                let mut state = shared.state.lock().await;
                match simulate_input(&mut state, &input, target, &shared.config) {
                    Ok(deliveries) => deliveries,
                    Err(error) => return diverged(shared, &error.to_string()).await,
                }
            };
            let actual_values: Vec<Value> = actual
                .iter()
                .map(serde_json::to_value)
                .collect::<Result<_, _>>()?;
            if operation.completed {
                if expected.len() != actual_values.len()
                    || expected.iter().enumerate().any(|(index, report)| {
                        report.delivery_index != index as i64
                            || report.payload != actual_values[index]
                    })
                {
                    return diverged(shared, "replayed reports differ from durable reports").await;
                }
            } else {
                shared
                    .journal
                    .complete_operation(
                        operation.sequence,
                        operation.target_time_ms,
                        unix_time_ms()?,
                        &actual_values,
                    )
                    .await?;
            }
            after = operation.sequence;
        }
        if page.len() < REPLAY_BATCH as usize {
            break;
        }
    }

    let info = shared.journal.info().await?;
    let simulated_time = {
        let state = shared.state.lock().await;
        state.simulator.now_ms()
    };
    if i64::try_from(simulated_time).ok() != Some(info.virtual_time_ms) {
        return diverged(shared, "replayed time does not match durable run watermark").await;
    }
    replay_deliveries(shared).await?;
    Ok(())
}

async fn replay_deliveries(shared: &Arc<PaperShared>) -> Result<(), PaperError> {
    let mut after_operation = 0_i64;
    loop {
        let operations = shared
            .journal
            .operations_after(after_operation, REPLAY_BATCH)
            .await?;
        if operations.is_empty() {
            break;
        }
        for operation in &operations {
            let reports = shared.journal.reports(operation.sequence).await?;
            for report in reports {
                let delivery: Delivery = match serde_json::from_value(report.payload) {
                    Ok(delivery) => delivery,
                    Err(error) => return diverged(shared, &error.to_string()).await,
                };
                let mut state = shared.state.lock().await;
                let outcome = match state
                    .oms_delivery
                    .deliver(&shared.oms, delivery.report)
                    .await
                {
                    Ok(outcome) => outcome,
                    Err(error) => return diverged(shared, &error.to_string()).await,
                };
                if outcome != DeliveryOutcome::Buffered {
                    shared
                        .journal
                        .mark_report_delivered(
                            operation.sequence,
                            report.delivery_index,
                            unix_time_ms()?,
                        )
                        .await?;
                } else {
                    return diverged(
                        shared,
                        "paper report was delivered before its acknowledgement",
                    )
                    .await;
                }
            }
            after_operation = operation.sequence;
        }
        if operations.len() < REPLAY_BATCH as usize {
            break;
        }
    }

    let mut after_operation = 0_i64;
    loop {
        let operations = shared
            .journal
            .operations_after(after_operation, REPLAY_BATCH)
            .await?;
        if operations.is_empty() {
            break;
        }
        for operation in &operations {
            for report in shared.journal.reports(operation.sequence).await? {
                if report.delivered {
                    continue;
                }
                let delivery: Delivery = serde_json::from_value(report.payload)?;
                let mut state = shared.state.lock().await;
                let outcome = state
                    .oms_delivery
                    .deliver(&shared.oms, delivery.report)
                    .await?;
                if outcome == DeliveryOutcome::Buffered {
                    return diverged(
                        shared,
                        "paper report remains buffered without acknowledgement",
                    )
                    .await;
                }
                shared
                    .journal
                    .mark_report_delivered(
                        operation.sequence,
                        report.delivery_index,
                        unix_time_ms()?,
                    )
                    .await?;
            }
            after_operation = operation.sequence;
        }
        if operations.len() < REPLAY_BATCH as usize {
            break;
        }
    }
    Ok(())
}

async fn diverged<T>(shared: &PaperShared, reason: &str) -> Result<T, PaperError> {
    shared.fail();
    shared.journal.mark_diverged(reason).await?;
    Err(PaperError::Diverged)
}

async fn recover_unjournaled_oms_changes(handle: &PaperHandle) -> Result<(), PaperError> {
    let mut after = None;
    loop {
        let candidates = handle
            .shared
            .journal
            .recovery_candidates(after, 1000)
            .await?;
        if candidates.is_empty() {
            break;
        }
        for candidate in &candidates {
            let mut state = handle.shared.state.lock().await;
            match candidate.order.status {
                Status::PendingNew => {
                    let mapping = handle
                        .shared
                        .journal
                        .get_or_create_order_mapping(candidate.order.id, candidate.user_id)
                        .await?;
                    state
                        .oms_delivery
                        .register(mapping.simulator_order_id, mapping.oms_order_id)?;
                    if !handle
                        .shared
                        .journal
                        .has_submit_operation(mapping.simulator_order_id)
                        .await?
                    {
                        submit_existing_locked(
                            &handle.shared,
                            &mut state,
                            candidate.user_id,
                            candidate.order.clone(),
                        )
                        .await?;
                    }
                }
                Status::PendingCancel => {
                    let mapping = handle
                        .shared
                        .journal
                        .get_or_create_order_mapping(candidate.order.id, candidate.user_id)
                        .await?;
                    state
                        .oms_delivery
                        .register(mapping.simulator_order_id, mapping.oms_order_id)?;
                    if !handle
                        .shared
                        .journal
                        .has_cancel_operation(mapping.simulator_order_id)
                        .await?
                    {
                        let key = format!("recovery-{}", candidate.order.version);
                        let order = handle
                            .shared
                            .oms
                            .cancel_for_paper_user(
                                candidate.user_id,
                                handle.shared.journal.run_id(),
                                candidate.order.id,
                                &key,
                            )
                            .await?;
                        cancel_existing_locked(
                            &handle.shared,
                            &mut state,
                            candidate.user_id,
                            order,
                            &key,
                        )
                        .await?;
                    }
                }
                _ => {}
            }
        }
        after = candidates.last().map(|candidate| candidate.order.id);
        if candidates.len() < 1000 {
            break;
        }
    }
    Ok(())
}

async fn consume_market_events(
    shared: Arc<PaperShared>,
    mut events: mpsc::Receiver<MarketEvent>,
    mut shutdown: watch::Receiver<bool>,
) -> Result<(), PaperError> {
    loop {
        tokio::select! {
            _ = shutdown.changed() => {
                if shutdown.has_changed().is_err() || *shutdown.borrow() {
                    return Ok(());
                }
            }
            event = events.recv() => {
                let Some(event) = event else {
                    return if *shutdown.borrow() {
                        Ok(())
                    } else {
                        shared.fail();
                        Err(PaperError::Worker("market-data event stream ended".into()))
                    };
                };
                if event.exchange != "binance_spot" || event.instrument_id != shared.config.symbol {
                    shared.fail();
                    return Err(PaperError::Configuration("adapter published an unexpected instrument".into()));
                }
                if !matches!(
                    event.event_type,
                    MarketEventKind::OrderBookSnapshot(_) | MarketEventKind::OrderBookIncrementalUpdate(_)
                ) {
                    continue;
                }
                let processed_at = unix_time_ns()?;
                let mut state = shared.state.lock().await;
                let input = JournalInput::MarketData {
                    event: event.clone(),
                    processed_at_unix_ns: processed_at,
                };
                let key = format!("market:{}", event.event_id);
                let target = virtual_now(&shared, &state);
                if let Err(error) = execute_new_operation(
                    &shared,
                    &mut state,
                    Some(&key),
                    target,
                    input,
                )
                .await
                {
                    shared.fail();
                    return Err(PaperError::Oms(error));
                }
                let fresh = fresh_quote(&shared, &mut state, unix_time_ns()?);
                shared.set_market_ready(fresh);
                if state.needs_resnapshot {
                    shared.request_resnapshot();
                } else if matches!(event.event_type, MarketEventKind::OrderBookSnapshot(_)) {
                    shared.resnapshot_requested.store(false, Ordering::Release);
                    shared.restart_tx.send_replace(false);
                }
            }
        }
    }
}

async fn feed_supervisor(
    shared: Arc<PaperShared>,
    adapter: Arc<dyn ExchangeMarketDataAdapter>,
    symbols: Vec<String>,
    publisher: ChannelPublisher,
    mut shutdown: watch::Receiver<bool>,
    mut restart: watch::Receiver<bool>,
) -> Result<(), PaperError> {
    loop {
        if *shutdown.borrow() {
            return Ok(());
        }
        let (session_stop, session_rx) = watch::channel(false);
        let run = adapter.run(
            &symbols,
            Subscriptions {
                trades: false,
                tickers: false,
                best_bid_ask: false,
                depth: true,
            },
            &publisher,
            session_rx,
        );
        tokio::pin!(run);
        tokio::select! {
            result = &mut run => {
                if *shutdown.borrow() {
                    return result.map_err(PaperError::from);
                }
                shared.fail();
                return match result {
                    Ok(()) => Err(PaperError::Worker("market-data adapter stopped unexpectedly".into())),
                    Err(error) => Err(PaperError::MarketData(error)),
                };
            }
            changed = shutdown.changed() => {
                let _ = session_stop.send(true);
                let result = run.await;
                if changed.is_err() || *shutdown.borrow() {
                    return result.map_err(PaperError::from);
                }
            }
            changed = restart.changed() => {
                if changed.is_err() {
                    shared.fail();
                    return Err(PaperError::Worker("market-data restart signal closed".into()));
                }
                if *shutdown.borrow() {
                    let _ = session_stop.send(true);
                    return run.await.map_err(PaperError::from);
                }
                if *restart.borrow() {
                    shared.restart_tx.send_replace(false);
                    let _ = session_stop.send(true);
                    if let Err(error) = run.await {
                        shared.fail();
                        return Err(PaperError::MarketData(error));
                    }
                    let _ = restart.borrow_and_update();
                }
            }
        }
    }
}

async fn freshness_loop(
    shared: Arc<PaperShared>,
    mut shutdown: watch::Receiver<bool>,
) -> Result<(), PaperError> {
    let mut interval = tokio::time::interval_at(
        tokio::time::Instant::now() + Duration::from_millis(100),
        Duration::from_millis(100),
    );
    loop {
        tokio::select! {
            _ = shutdown.changed() => {
                if shutdown.has_changed().is_err() || *shutdown.borrow() {
                    return Ok(());
                }
            }
            _ = interval.tick() => refresh_market_readiness(&shared).await,
        }
    }
}

async fn refresh_market_readiness(shared: &Arc<PaperShared>) {
    let now = match unix_time_ns() {
        Ok(now) => now,
        Err(error) => {
            tracing::error!(%error, "paper book freshness clock failed");
            shared.set_market_ready(false);
            return;
        }
    };
    let mut state = shared.state.lock().await;
    let (fresh, needs_resnapshot) = book_readiness(shared, &mut state, now);
    shared.set_market_ready(fresh);
    if state.ever_saw_snapshot && needs_resnapshot {
        shared.request_resnapshot();
    }
}

fn fresh_quote(shared: &PaperShared, state: &mut PaperState, now_ns: u64) -> bool {
    book_readiness(shared, state, now_ns).0
}

fn book_readiness(shared: &PaperShared, state: &mut PaperState, now_ns: u64) -> (bool, bool) {
    let key = BookKey {
        exchange: "binance_spot".into(),
        instrument: shared.config.symbol.clone(),
    };
    let Some(book) = state.books.book_mut(&key) else {
        return (false, false);
    };
    let view = match book.view(now_ns) {
        Ok(view) => view,
        Err(_) => return (false, true),
    };
    let Some(quote) = view.quote() else {
        return (false, false);
    };
    (
        quote.bid_quantity > 0
            && quote.ask_quantity > 0
            && quote.bid_quantity <= i64::MAX as u64
            && quote.ask_quantity <= i64::MAX as u64,
        false,
    )
}

fn ensure_fresh_book(
    shared: &PaperShared,
    state: &mut PaperState,
) -> Result<(), qe_order_book::BookError> {
    let now = unix_time_ns().map_err(|_| qe_order_book::BookError::Stale)?;
    if fresh_quote(shared, state, now) {
        Ok(())
    } else {
        shared.set_market_ready(false);
        if state.ever_saw_snapshot {
            shared.request_resnapshot();
        }
        Err(qe_order_book::BookError::Stale)
    }
}

async fn wait_until_ready(shared: &PaperShared) {
    let mut ready = shared.ready_tx.subscribe();
    while !*ready.borrow() {
        if ready.changed().await.is_err() {
            return;
        }
    }
}

fn virtual_now(shared: &PaperShared, state: &PaperState) -> u64 {
    let wall_now = unix_time_ms()
        .ok()
        .and_then(|now| now.checked_sub(shared.wall_start_ms))
        .and_then(|elapsed| u64::try_from(elapsed.max(0)).ok())
        .unwrap_or_else(|| state.simulator.now_ms());
    wall_now.max(state.simulator.now_ms())
}

fn unix_time_ms() -> Result<i64, PaperError> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| PaperError::Clock)?;
    i64::try_from(elapsed.as_millis()).map_err(|_| PaperError::Clock)
}

fn unix_time_ns() -> Result<u64, PaperError> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| PaperError::Clock)?;
    u64::try_from(elapsed.as_nanos()).map_err(|_| PaperError::Clock)
}
