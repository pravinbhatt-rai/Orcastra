use crate::{Oms, OmsError, ReconciliationResult, VenueAdapter};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};
use thiserror::Error;
use tokio::{sync::watch, task::JoinSet};
use tracing::{debug, warn};
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct ReconciliationWorkerConfig {
    pub interval: Duration,
    pub lookup_timeout: Duration,
    pub retry_base: Duration,
    pub retry_max: Duration,
    pub batch_size: i64,
    pub concurrency: usize,
}

impl Default for ReconciliationWorkerConfig {
    fn default() -> Self {
        Self {
            interval: Duration::from_secs(1),
            lookup_timeout: Duration::from_secs(5),
            retry_base: Duration::from_secs(1),
            retry_max: Duration::from_secs(30),
            batch_size: 100,
            concurrency: 4,
        }
    }
}

impl ReconciliationWorkerConfig {
    fn validate(&self) -> Result<(), WorkerError> {
        if self.interval.is_zero()
            || self.lookup_timeout.is_zero()
            || self.retry_base.is_zero()
            || self.retry_max < self.retry_base
            || !(1..=1000).contains(&self.batch_size)
            || self.concurrency == 0
            || self.concurrency > 64
        {
            return Err(WorkerError::InvalidConfiguration);
        }
        Ok(())
    }
}

#[derive(Debug, Error)]
pub enum WorkerError {
    #[error("invalid reconciliation worker configuration")]
    InvalidConfiguration,
    #[error(transparent)]
    Oms(#[from] OmsError),
    #[error("reconciliation task failed: {0}")]
    Task(String),
}

struct RetryState {
    attempts: u32,
    retry_at: Instant,
}

fn retry_delay(base: Duration, max: Duration, attempts: u32) -> Duration {
    let shift = attempts.saturating_sub(1).min(31);
    base.saturating_mul(1_u32 << shift).min(max)
}

pub struct ReconciliationWorker {
    oms: Oms,
    venues: Arc<HashMap<String, Arc<dyn VenueAdapter>>>,
    config: ReconciliationWorkerConfig,
    cursor: Option<Uuid>,
    retries: HashMap<Uuid, RetryState>,
    missing_venues: HashSet<String>,
}

impl ReconciliationWorker {
    pub fn new(
        oms: Oms,
        venues: HashMap<String, Arc<dyn VenueAdapter>>,
        config: ReconciliationWorkerConfig,
    ) -> Result<Self, WorkerError> {
        config.validate()?;
        Ok(Self {
            oms,
            venues: Arc::new(venues),
            config,
            cursor: None,
            retries: HashMap::new(),
            missing_venues: HashSet::new(),
        })
    }

    pub async fn run(&mut self, mut shutdown: watch::Receiver<bool>) -> Result<(), WorkerError> {
        loop {
            if *shutdown.borrow() {
                return Ok(());
            }
            tokio::select! {
                result = self.run_once() => {
                    result?;
                }
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        return Ok(());
                    }
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(self.config.interval) => {}
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        return Ok(());
                    }
                }
            }
        }
    }

    pub async fn run_once(&mut self) -> Result<usize, WorkerError> {
        let orders = self
            .oms
            .reconciliation_candidates(self.cursor, self.config.batch_size)
            .await?;
        if orders.is_empty() {
            self.cursor = None;
            return Ok(0);
        }
        self.cursor = orders.last().map(|order| order.id);

        let now = Instant::now();
        let mut tasks = JoinSet::new();
        let concurrency = Arc::new(tokio::sync::Semaphore::new(self.config.concurrency));
        for order in orders {
            if self
                .retries
                .get(&order.id)
                .is_some_and(|retry| retry.retry_at > now)
            {
                continue;
            }
            let Some(venue) = self.venues.get(&order.request.venue).cloned() else {
                if self.missing_venues.insert(order.request.venue.clone()) {
                    warn!(venue = %order.request.venue, "no reconciliation adapter is configured");
                }
                continue;
            };
            let oms = self.oms.clone();
            let timeout = self.config.lookup_timeout;
            let id = order.id;
            let permit = concurrency
                .clone()
                .acquire_owned()
                .await
                .map_err(|error| WorkerError::Task(error.to_string()))?;
            tasks.spawn(async move {
                let _permit = permit;
                (id, oms.reconcile(id, venue.as_ref(), timeout).await)
            });
        }

        let mut processed = 0;
        while let Some(joined) = tasks.join_next().await {
            let (id, result) = joined.map_err(|error| WorkerError::Task(error.to_string()))?;
            match result? {
                ReconciliationResult::Resolved => {
                    self.retries.remove(&id);
                    processed += 1;
                }
                ReconciliationResult::Unresolved(issue) => {
                    self.schedule_retry(id)?;
                    debug!(order_id = %id, ?issue, "reconciliation remains unresolved");
                    processed += 1;
                }
                ReconciliationResult::Busy => {
                    self.schedule_retry(id)?;
                    processed += 1;
                }
            }
        }
        Ok(processed)
    }

    fn schedule_retry(&mut self, id: Uuid) -> Result<(), WorkerError> {
        let state = self.retries.entry(id).or_insert(RetryState {
            attempts: 0,
            retry_at: Instant::now(),
        });
        state.attempts = state.attempts.saturating_add(1);
        state.retry_at = Instant::now()
            .checked_add(retry_delay(
                self.config.retry_base,
                self.config.retry_max,
                state.attempts,
            ))
            .ok_or(WorkerError::InvalidConfiguration)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unbounded_or_zero_worker_settings() {
        let config = ReconciliationWorkerConfig {
            concurrency: 0,
            ..ReconciliationWorkerConfig::default()
        };
        assert!(matches!(
            config.validate(),
            Err(WorkerError::InvalidConfiguration)
        ));
    }

    #[test]
    fn retry_backoff_grows_and_is_capped() {
        let base = Duration::from_millis(100);
        let maximum = Duration::from_secs(1);
        assert_eq!(retry_delay(base, maximum, 1), base);
        assert_eq!(retry_delay(base, maximum, 2), Duration::from_millis(200));
        assert_eq!(retry_delay(base, maximum, 20), maximum);
    }
}
