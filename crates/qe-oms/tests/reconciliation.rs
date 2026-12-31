use async_trait::async_trait;
use qe_oms::{
    Event, Oms, OrderType, ReconciliationIssue as Issue, ReconciliationResult as Outcome,
    ReconciliationWorker, ReconciliationWorkerConfig, Side, Status, SubmitOrder, VenueAdapter,
    VenueError, VenueFill, VenueOrder, VenueState,
};
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::sync::Notify;
use uuid::Uuid;

struct FakeVenue {
    observation: Mutex<Option<VenueOrder>>,
    lookup_calls: AtomicUsize,
    calls_to_submit_or_cancel: AtomicUsize,
    started: Notify,
    release: Notify,
    gated: bool,
}

impl FakeVenue {
    fn new(gated: bool) -> Self {
        Self {
            observation: Mutex::new(None),
            lookup_calls: AtomicUsize::new(0),
            calls_to_submit_or_cancel: AtomicUsize::new(0),
            started: Notify::new(),
            release: Notify::new(),
            gated,
        }
    }
    fn set(&self, observation: VenueOrder) {
        *self.observation.lock().unwrap() = Some(observation);
    }
}

#[async_trait]
impl VenueAdapter for FakeVenue {
    async fn lookup(&self, _: &str) -> Result<Option<VenueOrder>, VenueError> {
        self.lookup_calls.fetch_add(1, Ordering::SeqCst);
        if self.gated {
            self.started.notify_one();
            self.release.notified().await;
        }
        Ok(self.observation.lock().unwrap().clone())
    }
    async fn submit(&self, _: &SubmitOrder) -> Result<VenueOrder, VenueError> {
        self.calls_to_submit_or_cancel
            .fetch_add(1, Ordering::SeqCst);
        Err(VenueError::Uncertain)
    }
    async fn cancel(&self, _: &str) -> Result<VenueOrder, VenueError> {
        self.calls_to_submit_or_cancel
            .fetch_add(1, Ordering::SeqCst);
        Err(VenueError::Uncertain)
    }
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL in QE_OMS_TEST_DATABASE_URL"]
async fn reconciliation_worker_processes_orders_and_shuts_down() {
    let url = std::env::var("QE_OMS_TEST_DATABASE_URL").unwrap();
    let oms = Oms::open(&url).await.unwrap();
    let mut request = request();
    request.venue = format!("worker-{}", Uuid::new_v4());
    let order_id = oms.submit(request.clone()).await.unwrap().id;
    let venue = Arc::new(FakeVenue::new(false));
    venue.set(observation(&request, VenueState::New, vec![]));
    let venues = [(
        request.venue.clone(),
        Arc::clone(&venue) as Arc<dyn VenueAdapter>,
    )]
    .into();
    let config = ReconciliationWorkerConfig {
        interval: Duration::from_millis(10),
        lookup_timeout: Duration::from_secs(1),
        retry_base: Duration::from_millis(10),
        retry_max: Duration::from_millis(50),
        batch_size: 1000,
        concurrency: 2,
    };
    let mut worker = ReconciliationWorker::new(oms.clone(), venues, config).unwrap();
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let task = tokio::spawn(async move { worker.run(shutdown_rx).await });
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if oms.get(order_id).await.unwrap().status == Status::New {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("worker should reconcile the pending order");
    shutdown_tx.send(true).unwrap();
    task.await.unwrap().unwrap();
    assert!(venue.lookup_calls.load(Ordering::SeqCst) > 0);
    oms.close().await;
}

fn request() -> SubmitOrder {
    let id = Uuid::new_v4().to_string();
    SubmitOrder {
        client_order_id: id.clone(),
        venue: "simulation".into(),
        instrument: id,
        side: Side::Buy,
        order_type: OrderType::Limit,
        price: Some(100),
        quantity: 10,
    }
}

fn observation(request: &SubmitOrder, state: VenueState, fills: Vec<VenueFill>) -> VenueOrder {
    VenueOrder {
        client_order_id: request.client_order_id.clone(),
        exchange_order_id: Some(format!("exchange-{}", request.client_order_id)),
        state,
        fills,
    }
}

fn fill(id: &str, quantity: i64) -> VenueFill {
    VenueFill {
        id: id.into(),
        quantity,
        price: 99,
    }
}

const TIMEOUT: Duration = Duration::from_secs(5);

#[tokio::test]
#[ignore = "requires disposable PostgreSQL in QE_OMS_TEST_DATABASE_URL"]
async fn simulated_reconciliation_and_restart() {
    let url = std::env::var("QE_OMS_TEST_DATABASE_URL").unwrap();
    let oms = Oms::open(&url).await.unwrap();
    let request = request();
    let id = oms.submit(request.clone()).await.unwrap().id;
    let venue = FakeVenue::new(false);

    // A lost acknowledgement and a missing lookup never cause a resend.
    assert_eq!(
        oms.reconcile(id, &venue, TIMEOUT).await.unwrap(),
        Outcome::Unresolved(Issue::UnknownVenueState)
    );
    let version = oms.get(id).await.unwrap().version;
    assert_eq!(
        oms.reconcile(id, &venue, TIMEOUT).await.unwrap(),
        Outcome::Unresolved(Issue::UnknownVenueState)
    );
    assert_eq!(oms.get(id).await.unwrap().version, version);
    assert_eq!(oms.get(id).await.unwrap().status, Status::PendingNew);
    let timeout_venue = FakeVenue::new(true);
    assert_eq!(
        oms.reconcile(id, &timeout_venue, Duration::from_millis(10))
            .await
            .unwrap(),
        Outcome::Unresolved(Issue::VenueUnavailable)
    );
    assert_eq!(
        timeout_venue
            .calls_to_submit_or_cancel
            .load(Ordering::SeqCst),
        0
    );
    let restarted = Oms::open(&url).await.unwrap();
    assert_eq!(
        restarted.get(id).await.unwrap().reconciliation_issue,
        Some(Issue::VenueUnavailable)
    );

    venue.set(observation(&request, VenueState::New, vec![]));
    assert_eq!(
        restarted.reconcile(id, &venue, TIMEOUT).await.unwrap(),
        Outcome::Resolved
    );
    assert_eq!(restarted.get(id).await.unwrap().status, Status::New);
    restarted.cancel(id, "cancel").await.unwrap();
    // The venue still reports a live order, so cancellation is unconfirmed.
    assert_eq!(
        restarted.reconcile(id, &venue, TIMEOUT).await.unwrap(),
        Outcome::Unresolved(Issue::CancellationUnconfirmed)
    );
    venue.set(observation(
        &request,
        VenueState::PartiallyFilled,
        vec![fill("f1", 3), fill("f1", 3)],
    ));
    assert_eq!(
        restarted.reconcile(id, &venue, TIMEOUT).await.unwrap(),
        Outcome::Unresolved(Issue::CancellationUnconfirmed)
    );
    assert_eq!(restarted.get(id).await.unwrap().filled_quantity, 3);
    venue.set(observation(
        &request,
        VenueState::Canceled,
        vec![fill("f1", 3)],
    ));
    assert_eq!(
        restarted.reconcile(id, &venue, TIMEOUT).await.unwrap(),
        Outcome::Resolved
    );
    assert_eq!(restarted.get(id).await.unwrap().status, Status::Canceled);
    // A late confirmed fill is appended after cancellation.
    venue.set(observation(
        &request,
        VenueState::Canceled,
        vec![fill("f1", 3), fill("f2", 2)],
    ));
    assert_eq!(
        restarted.reconcile(id, &venue, TIMEOUT).await.unwrap(),
        Outcome::Resolved
    );
    let late = restarted.get(id).await.unwrap();
    assert_eq!(late.status, Status::Canceled);
    assert_eq!(late.filled_quantity, 5);
    let history = restarted.history(id).await.unwrap();
    assert_eq!(
        restarted.reconcile(id, &venue, TIMEOUT).await.unwrap(),
        Outcome::Resolved
    );
    assert_eq!(restarted.history(id).await.unwrap(), history);
    assert_eq!(
        history
            .iter()
            .filter(|e| matches!(e.event, Event::Fill { .. }))
            .count(),
        2
    );

    // Missing historical fills and unknown states remain explicitly unresolved.
    venue.set(observation(
        &request,
        VenueState::Canceled,
        vec![fill("f1", 3)],
    ));
    assert_eq!(
        restarted.reconcile(id, &venue, TIMEOUT).await.unwrap(),
        Outcome::Unresolved(Issue::InconsistentVenueReport)
    );
    venue.set(observation(&request, VenueState::Unknown, vec![]));
    assert_eq!(
        restarted.reconcile(id, &venue, TIMEOUT).await.unwrap(),
        Outcome::Unresolved(Issue::UnknownVenueState)
    );
    assert_eq!(restarted.get(id).await.unwrap().filled_quantity, 5);
    assert_eq!(venue.calls_to_submit_or_cancel.load(Ordering::SeqCst), 0);

    let rejected_request = self::request();
    let rejected_id = oms.submit(rejected_request.clone()).await.unwrap().id;
    venue.set(VenueOrder {
        client_order_id: rejected_request.client_order_id,
        exchange_order_id: None,
        state: VenueState::Rejected {
            reason: "venue rejection".into(),
        },
        fills: vec![],
    });
    assert_eq!(
        oms.reconcile(rejected_id, &venue, TIMEOUT).await.unwrap(),
        Outcome::Resolved
    );
    assert_eq!(oms.get(rejected_id).await.unwrap().status, Status::Rejected);
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL in QE_OMS_TEST_DATABASE_URL"]
async fn concurrent_workers_and_database_failure() {
    let url = std::env::var("QE_OMS_TEST_DATABASE_URL").unwrap();
    let first = Oms::open(&url).await.unwrap();
    let second = Oms::connect(&url).await.unwrap();
    let request = request();
    let id = first.submit(request.clone()).await.unwrap().id;
    let venue = FakeVenue::new(true);
    venue.set(observation(&request, VenueState::New, vec![]));
    let worker = first.reconcile(id, &venue, TIMEOUT);
    let contender = async {
        venue.started.notified().await;
        assert_eq!(
            second.reconcile(id, &venue, TIMEOUT).await.unwrap(),
            Outcome::Busy
        );
        let bytes: [u8; 8] = id.as_bytes()[..8].try_into().unwrap();
        let key = i64::from_be_bytes(bytes);
        let observer = sqlx::PgPool::connect(&url).await.unwrap();
        let transaction_open: Option<bool> = sqlx::query_scalar(
            "SELECT a.xact_start IS NOT NULL \
             FROM pg_locks l JOIN pg_stat_activity a USING (pid) \
             WHERE l.locktype='advisory' AND l.granted AND l.objsubid=1 \
             AND l.classid::bigint=(($1::bigint >> 32) & 4294967295) \
             AND l.objid::bigint=($1::bigint & 4294967295) \
             AND a.datname=current_database() AND a.pid<>pg_backend_pid()",
        )
        .bind(key)
        .fetch_optional(&observer)
        .await
        .unwrap();
        assert_eq!(transaction_open, Some(false));
        observer.close().await;
        venue.release.notify_one();
    };
    let (result, ()) = tokio::join!(worker, contender);
    assert_eq!(result.unwrap(), Outcome::Resolved);

    let cancelled_venue = Arc::new(FakeVenue::new(true));
    cancelled_venue.set(observation(&request, VenueState::New, vec![]));
    let cancelled = {
        let oms = first.clone();
        let venue = Arc::clone(&cancelled_venue);
        tokio::spawn(async move { oms.reconcile(id, venue.as_ref(), TIMEOUT).await })
    };
    cancelled_venue.started.notified().await;
    cancelled.abort();
    let _ = cancelled.await;
    let after_cancel = FakeVenue::new(false);
    after_cancel.set(observation(&request, VenueState::New, vec![]));
    let mut cancellation_result = Outcome::Busy;
    for _ in 0..20 {
        cancellation_result = first.reconcile(id, &after_cancel, TIMEOUT).await.unwrap();
        if cancellation_result != Outcome::Busy {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(cancellation_result, Outcome::Resolved);

    // Closing a pool during venue I/O makes the subsequent write fail.
    let failing = Oms::connect(&url).await.unwrap();
    let failing_venue = FakeVenue::new(true);
    failing_venue.set(observation(
        &request,
        VenueState::PartiallyFilled,
        vec![fill("f1", 2)],
    ));
    let work = failing.reconcile(id, &failing_venue, TIMEOUT);
    let close = async {
        failing_venue.started.notified().await;
        let close = failing.close();
        tokio::pin!(close);
        let close_completed = tokio::select! {
            _ = &mut close => true,
            _ = tokio::time::sleep(Duration::from_millis(50)) => false,
        };
        failing_venue.release.notify_one();
        if !close_completed {
            close.await;
        }
    };
    let (result, ()) = tokio::join!(work, close);
    assert!(result.is_err());
    assert_eq!(first.get(id).await.unwrap().filled_quantity, 0);
    assert_eq!(
        failing_venue
            .calls_to_submit_or_cancel
            .load(Ordering::SeqCst),
        0
    );
}
