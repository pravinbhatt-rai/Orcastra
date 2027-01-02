use crate::model::{identifier, Event, OmsError, Order, RecordedEvent, SubmitOrder};
use serde_json::Value;
use sqlx::{
    pool::PoolConnection, postgres::PgPoolOptions, types::Json, PgPool, Postgres, Row, Transaction,
};
use std::{
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use uuid::Uuid;

const MIGRATION: &str = include_str!("../../../db/migrations/0002_order_management.sql");
const LEDGER: &str = include_str!("../../../db/migrations/0001_schema_migrations.sql");
const OWNERSHIP: &str = include_str!("../../../db/migrations/0003_supabase_users.sql");
const RUNTIME_ROLE: &str = include_str!("../../../db/migrations/0004_runtime_role.sql");
const PAPER: &str = include_str!("../../../db/migrations/0005_paper_execution.sql");

#[derive(Clone)]
pub struct Oms {
    pool: PgPool,
    reconciliation_slots: Arc<Semaphore>,
}

pub(crate) struct ReconciliationGuard {
    connection: Option<PoolConnection<Postgres>>,
    key: i64,
}

impl ReconciliationGuard {
    pub(crate) async fn release(mut self) -> Result<(), OmsError> {
        let connection = self.connection.as_mut().ok_or(OmsError::CorruptHistory)?;
        let unlocked: bool = sqlx::query_scalar("SELECT pg_advisory_unlock($1)")
            .bind(self.key)
            .fetch_one(&mut **connection)
            .await?;
        if !unlocked {
            return Err(OmsError::CorruptHistory);
        }
        self.connection.take();
        Ok(())
    }
}

impl Drop for ReconciliationGuard {
    fn drop(&mut self) {
        if let Some(connection) = &mut self.connection {
            // A cancelled reconciliation must not return a session-locked
            // connection to the pool.
            connection.close_on_drop();
        }
    }
}

fn now_ms() -> Result<i64, OmsError> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| OmsError::CorruptHistory)?;
    i64::try_from(elapsed.as_millis()).map_err(|_| OmsError::CorruptHistory)
}

impl Oms {
    pub async fn connect(url: &str) -> Result<Self, OmsError> {
        let pool = PgPoolOptions::new()
            .max_connections(10)
            .acquire_timeout(Duration::from_secs(5))
            .connect(url)
            .await?;
        Ok(Self {
            pool,
            reconciliation_slots: Arc::new(Semaphore::new(4)),
        })
    }

    /// Open the store, migrate and rebuild snapshots before serving requests.
    pub async fn open(url: &str) -> Result<Self, OmsError> {
        Self::open_with_connections(url, url).await
    }

    /// Apply migrations with a privileged connection, then retain only the
    /// runtime connection for request processing.
    pub async fn open_with_connections(
        migration_url: &str,
        runtime_url: &str,
    ) -> Result<Self, OmsError> {
        let migrator = Self::connect(migration_url).await?;
        if let Err(error) = migrator.migrate().await {
            migrator.close().await;
            return Err(error);
        }
        migrator.close().await;
        let oms = Self::connect(runtime_url).await?;
        if let Err(error) = oms.recover().await {
            oms.close().await;
            return Err(error);
        }
        Ok(oms)
    }

    /// Apply the repository migrations before accepting requests.
    pub async fn migrate(&self) -> Result<(), OmsError> {
        let mut tx = self.pool.begin().await?;
        // Serialize migration initialization even on a fresh database.
        sqlx::query("SELECT pg_advisory_xact_lock(71620451001)")
            .execute(&mut *tx)
            .await?;
        sqlx::raw_sql(LEDGER).execute(&mut *tx).await?;
        sqlx::query("LOCK TABLE qe_schema_migrations IN EXCLUSIVE MODE")
            .execute(&mut *tx)
            .await?;
        for (version, sql) in [
            ("0001_schema_migrations", ""),
            ("0002_order_management", MIGRATION),
            ("0003_supabase_users", OWNERSHIP),
            ("0004_runtime_role", RUNTIME_ROLE),
            ("0005_paper_execution", PAPER),
        ] {
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM qe_schema_migrations WHERE version=$1)",
            )
            .bind(version)
            .fetch_one(&mut *tx)
            .await?;
            if !exists {
                if !sql.is_empty() {
                    sqlx::raw_sql(sql).execute(&mut *tx).await?;
                }
                sqlx::query("INSERT INTO qe_schema_migrations(version) VALUES ($1)")
                    .bind(version)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn submit(&self, request: SubmitOrder) -> Result<Order, OmsError> {
        self.submit_for_owner(request, None, None).await
    }

    pub async fn submit_for_user(
        &self,
        request: SubmitOrder,
        owner_id: Uuid,
    ) -> Result<Order, OmsError> {
        self.submit_for_owner(request, Some(owner_id), None).await
    }

    pub async fn submit_for_paper_user(
        &self,
        request: SubmitOrder,
        owner_id: Uuid,
        run_id: Uuid,
    ) -> Result<Order, OmsError> {
        self.submit_for_owner(request, Some(owner_id), Some(run_id))
            .await
    }

    async fn submit_for_owner(
        &self,
        request: SubmitOrder,
        owner_id: Option<Uuid>,
        execution_run_id: Option<Uuid>,
    ) -> Result<Order, OmsError> {
        request.validate()?;
        let id = Uuid::new_v4();
        let at = now_ms()?;
        let state = Order::initial(id, request.clone(), at)?;
        let mut tx = self.pool.begin().await?;
        let query = if owner_id.is_some() {
            "INSERT INTO oms_orders(order_id,owner_id,client_order_id,venue,original_request,version,state,execution_mode,execution_run_id) \
             VALUES($1,$2,$3,$4,$5,1,$6,$7,$8) \
             ON CONFLICT (owner_id,client_order_id) WHERE owner_id IS NOT NULL DO NOTHING"
        } else {
            "INSERT INTO oms_orders(order_id,owner_id,client_order_id,venue,original_request,version,state,execution_mode,execution_run_id) \
             VALUES($1,$2,$3,$4,$5,1,$6,$7,$8) \
             ON CONFLICT (client_order_id) WHERE owner_id IS NULL DO NOTHING"
        };
        let inserted = sqlx::query(query)
            .bind(id)
            .bind(owner_id)
            .bind(&request.client_order_id)
            .bind(&request.venue)
            .bind(Json(&request))
            .bind(Json(&state))
            .bind(if execution_run_id.is_some() {
                "paper"
            } else {
                "manual"
            })
            .bind(execution_run_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if inserted == 0 {
            let query = if owner_id.is_some() {
                "SELECT original_request,state,execution_mode,execution_run_id FROM oms_orders WHERE owner_id=$1 AND client_order_id=$2"
            } else {
                "SELECT original_request,state,execution_mode,execution_run_id FROM oms_orders WHERE owner_id IS NULL AND client_order_id=$1"
            };
            let mut query = sqlx::query(query);
            if let Some(owner_id) = owner_id {
                query = query.bind(owner_id);
            }
            let row = query
                .bind(&request.client_order_id)
                .fetch_one(&mut *tx)
                .await?;
            let original: Json<SubmitOrder> = row.try_get("original_request")?;
            let prior_mode: String = row.try_get("execution_mode")?;
            let prior_run: Option<Uuid> = row.try_get("execution_run_id")?;
            if original.0 != request
                || prior_mode
                    != if execution_run_id.is_some() {
                        "paper"
                    } else {
                        "manual"
                    }
                || prior_run != execution_run_id
            {
                return Err(OmsError::Conflict);
            }
            let existing: Json<Order> = row.try_get("state")?;
            tx.commit().await?;
            return Ok(existing.0);
        }
        let event = RecordedEvent {
            id: Uuid::new_v4(),
            order_id: id,
            version: 1,
            occurred_at_ms: at,
            event: Event::Submitted { request },
        };
        append(&mut tx, &event).await?;
        tx.commit().await?;
        Ok(state)
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }

    pub(crate) fn pool(&self) -> PgPool {
        self.pool.clone()
    }

    pub async fn check_database(&self) -> Result<(), OmsError> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    pub async fn get(&self, id: Uuid) -> Result<Order, OmsError> {
        let state: Option<Json<Order>> =
            sqlx::query_scalar("SELECT state FROM oms_orders WHERE order_id=$1")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        state.map(|s| s.0).ok_or(OmsError::NotFound)
    }

    pub async fn get_for_user(&self, owner_id: Uuid, id: Uuid) -> Result<Order, OmsError> {
        let state: Option<Json<Order>> =
            sqlx::query_scalar("SELECT state FROM oms_orders WHERE owner_id=$1 AND order_id=$2")
                .bind(owner_id)
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        state.map(|s| s.0).ok_or(OmsError::NotFound)
    }

    /// Keyset pagination by UUID. Ordering is stable, not chronological.
    pub async fn list(&self, after: Option<Uuid>, limit: i64) -> Result<Vec<Order>, OmsError> {
        if !(1..=1000).contains(&limit) {
            return Err(OmsError::Validation("limit must be 1–1000".into()));
        }
        let states: Vec<Json<Order>> = sqlx::query_scalar("SELECT state FROM oms_orders WHERE ($1::uuid IS NULL OR order_id > $1) ORDER BY order_id LIMIT $2")
            .bind(after).bind(limit).fetch_all(&self.pool).await?;
        Ok(states.into_iter().map(|s| s.0).collect())
    }

    pub async fn list_for_user(
        &self,
        owner_id: Uuid,
        after: Option<Uuid>,
        limit: i64,
    ) -> Result<Vec<Order>, OmsError> {
        if !(1..=1000).contains(&limit) {
            return Err(OmsError::Validation("limit must be 1–1000".into()));
        }
        let states: Vec<Json<Order>> = sqlx::query_scalar(
            "SELECT state FROM oms_orders WHERE owner_id=$1 \
             AND ($2::uuid IS NULL OR order_id > $2) ORDER BY order_id LIMIT $3",
        )
        .bind(owner_id)
        .bind(after)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(states.into_iter().map(|s| s.0).collect())
    }

    /// Return nonterminal orders for venue reconciliation after a restart.
    /// Pagination follows the same UUID ordering as list.
    pub async fn reconciliation_candidates(
        &self,
        after: Option<Uuid>,
        limit: i64,
    ) -> Result<Vec<Order>, OmsError> {
        if !(1..=1000).contains(&limit) {
            return Err(OmsError::Validation("limit must be 1–1000".into()));
        }
        let states: Vec<Json<Order>> = sqlx::query_scalar(
            "SELECT state FROM oms_orders WHERE ($1::uuid IS NULL OR order_id > $1) \
             AND (state->>'status' IN ('pending_new','new','partially_filled','pending_cancel')
                  OR state->>'reconciliation_issue' IS NOT NULL) \
             ORDER BY order_id LIMIT $2",
        )
        .bind(after)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(states.into_iter().map(|s| s.0).collect())
    }

    pub async fn history(&self, id: Uuid) -> Result<Vec<RecordedEvent>, OmsError> {
        let mut tx = self.pool.begin().await?;
        lock(&mut tx, id).await?;
        let events = history(&mut tx, id).await?;
        tx.commit().await?;
        Ok(events)
    }

    pub async fn history_for_user(
        &self,
        owner_id: Uuid,
        id: Uuid,
    ) -> Result<Vec<RecordedEvent>, OmsError> {
        self.require_owner(owner_id, id).await?;
        self.history(id).await
    }

    pub async fn cancel_for_user(
        &self,
        owner_id: Uuid,
        id: Uuid,
        key: &str,
    ) -> Result<Order, OmsError> {
        self.require_owner(owner_id, id).await?;
        self.cancel(id, key).await
    }

    pub async fn cancel_for_paper_user(
        &self,
        owner_id: Uuid,
        run_id: Uuid,
        id: Uuid,
        key: &str,
    ) -> Result<Order, OmsError> {
        self.require_paper_owner(owner_id, run_id, id).await?;
        self.cancel(id, key).await
    }

    pub async fn amend_for_user(
        &self,
        owner_id: Uuid,
        id: Uuid,
        key: &str,
        quantity: i64,
        price: Option<i64>,
    ) -> Result<Order, OmsError> {
        self.require_owner(owner_id, id).await?;
        self.amend(id, key, quantity, price).await
    }

    async fn require_owner(&self, owner_id: Uuid, id: Uuid) -> Result<(), OmsError> {
        let owns_order: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM oms_orders WHERE owner_id=$1 AND order_id=$2)",
        )
        .bind(owner_id)
        .bind(id)
        .fetch_one(&self.pool)
        .await?;
        if owns_order {
            Ok(())
        } else {
            Err(OmsError::NotFound)
        }
    }

    async fn require_paper_owner(
        &self,
        owner_id: Uuid,
        run_id: Uuid,
        id: Uuid,
    ) -> Result<(), OmsError> {
        let owns_order: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM oms_orders \
             WHERE owner_id=$1 AND order_id=$2 AND execution_mode='paper' AND execution_run_id=$3)",
        )
        .bind(owner_id)
        .bind(id)
        .bind(run_id)
        .fetch_one(&self.pool)
        .await?;
        if owns_order {
            Ok(())
        } else {
            Err(OmsError::NotFound)
        }
    }

    pub async fn cancel(&self, id: Uuid, key: &str) -> Result<Order, OmsError> {
        identifier(key)?;
        self.apply(id, &format!("cancel:{key}"), Event::CancelRequested)
            .await
    }

    /// Local limit amendments only. Venue-confirmed amendments need a separate adapter.
    pub async fn amend(
        &self,
        id: Uuid,
        key: &str,
        quantity: i64,
        price: Option<i64>,
    ) -> Result<Order, OmsError> {
        identifier(key)?;
        self.apply(
            id,
            &format!("amend:{key}"),
            Event::Amended { quantity, price },
        )
        .await
    }

    /// Apply a normalized execution report. The report ID is stable per order.
    pub async fn report(&self, id: Uuid, report_id: &str, event: Event) -> Result<Order, OmsError> {
        identifier(report_id)?;
        if matches!(
            event,
            Event::Submitted { .. }
                | Event::CancelRequested
                | Event::Amended { .. }
                | Event::ReconciliationFlagged { .. }
                | Event::ReconciliationResolved
        ) {
            return Err(OmsError::Validation(
                "event is not an execution report".into(),
            ));
        }
        self.apply(id, &format!("report:{report_id}"), event).await
    }

    pub(crate) async fn apply(&self, id: Uuid, key: &str, event: Event) -> Result<Order, OmsError> {
        let payload = serde_json::to_value(&event)?;
        let mut tx = self.pool.begin().await?;
        let mut state = lock(&mut tx, id).await?;
        let receipt: Option<Json<Value>> = sqlx::query_scalar(
            "SELECT payload FROM oms_receipts WHERE order_id=$1 AND receipt_key=$2",
        )
        .bind(id)
        .bind(key)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(previous) = receipt {
            if previous.0 != payload {
                return Err(OmsError::Conflict);
            }
            tx.commit().await?;
            return Ok(state);
        }
        let mut duplicate_fill = false;
        if let Event::Fill { fill_id, .. } = &event {
            identifier(fill_id)?;
            let prior: Option<Json<Event>> = sqlx::query_scalar(
                "SELECT payload FROM oms_order_events WHERE order_id=$1 AND fill_id=$2",
            )
            .bind(id)
            .bind(fill_id)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some(prior) = prior {
                if prior.0 != event {
                    return Err(OmsError::Conflict);
                }
                duplicate_fill = true;
            }
        }
        if !duplicate_fill {
            let at = now_ms()?.max(state.updated_at_ms);
            if state.apply(&event, at)? {
                if let Event::Fill { fill_id, .. } = &event {
                    let inserted = sqlx::query("INSERT INTO oms_fills(venue,instrument,fill_id,order_id) VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING")
                        .bind(&state.request.venue).bind(&state.request.instrument).bind(fill_id).bind(id)
                        .execute(&mut *tx).await?.rows_affected();
                    if inserted == 0 {
                        return Err(OmsError::Conflict);
                    }
                }
                let recorded = RecordedEvent {
                    id: Uuid::new_v4(),
                    order_id: id,
                    version: state.version,
                    occurred_at_ms: at,
                    event,
                };
                append(&mut tx, &recorded).await?;
                save(&mut tx, &state).await?;
            }
        }
        sqlx::query("INSERT INTO oms_receipts(order_id,receipt_key,payload) VALUES($1,$2,$3)")
            .bind(id)
            .bind(key)
            .bind(Json(payload))
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(state)
    }

    /// Coordinate reconciliation across processes without holding an order row
    /// lock during venue I/O. The slot limit leaves pool capacity for writes.
    pub(crate) async fn reconciliation_lock(
        &self,
        id: Uuid,
    ) -> Result<Option<(OwnedSemaphorePermit, ReconciliationGuard)>, OmsError> {
        let permit = self
            .reconciliation_slots
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| OmsError::CorruptHistory)?;
        let mut connection = self.pool.acquire().await?;
        connection.close_on_drop();
        let bytes: [u8; 8] = id.as_bytes()[..8]
            .try_into()
            .map_err(|_| OmsError::CorruptHistory)?;
        let key = i64::from_be_bytes(bytes);
        let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
            .bind(key)
            .fetch_one(&mut *connection)
            .await?;
        if !locked {
            return Ok(None);
        }
        Ok(Some((
            permit,
            ReconciliationGuard {
                connection: Some(connection),
                key,
            },
        )))
    }

    /// Replay immutable history under a row lock, repairing derived snapshots.
    pub async fn recover(&self) -> Result<usize, OmsError> {
        let ids: Vec<Uuid> =
            sqlx::query_scalar("SELECT order_id FROM oms_orders ORDER BY order_id")
                .fetch_all(&self.pool)
                .await?;
        let mut count = 0;
        for id in ids {
            let mut tx = self.pool.begin().await?;
            // Lock without decoding the snapshot so even an unreadable snapshot
            // can be rebuilt from the authoritative event history.
            sqlx::query("SELECT order_id FROM oms_orders WHERE order_id=$1 FOR UPDATE")
                .bind(id)
                .fetch_one(&mut *tx)
                .await?;
            let events = history(&mut tx, id).await?;
            let rebuilt = replay(id, &events)?;
            save(&mut tx, &rebuilt).await?;
            tx.commit().await?;
            count += 1;
        }
        Ok(count)
    }
}

fn replay(id: Uuid, events: &[RecordedEvent]) -> Result<Order, OmsError> {
    let Some(first) = events.first() else {
        return Err(OmsError::CorruptHistory);
    };
    let Event::Submitted { request } = &first.event else {
        return Err(OmsError::CorruptHistory);
    };
    if first.version != 1 || first.order_id != id {
        return Err(OmsError::CorruptHistory);
    }
    let mut state = Order::initial(id, request.clone(), first.occurred_at_ms)
        .map_err(|_| OmsError::CorruptHistory)?;
    for event in &events[1..] {
        if event.order_id != id
            || event.version != state.version + 1
            || event.occurred_at_ms < state.updated_at_ms
        {
            return Err(OmsError::CorruptHistory);
        }
        if !state
            .apply(&event.event, event.occurred_at_ms)
            .map_err(|_| OmsError::CorruptHistory)?
        {
            return Err(OmsError::CorruptHistory);
        }
    }
    Ok(state)
}

async fn lock(tx: &mut Transaction<'_, Postgres>, id: Uuid) -> Result<Order, OmsError> {
    let state: Option<Json<Order>> =
        sqlx::query_scalar("SELECT state FROM oms_orders WHERE order_id=$1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?;
    state.map(|s| s.0).ok_or(OmsError::NotFound)
}

async fn save(tx: &mut Transaction<'_, Postgres>, state: &Order) -> Result<(), OmsError> {
    sqlx::query("UPDATE oms_orders SET version=$2,state=$3,exchange_order_id=$4 WHERE order_id=$1")
        .bind(state.id)
        .bind(state.version)
        .bind(Json(state))
        .bind(&state.exchange_order_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn append(tx: &mut Transaction<'_, Postgres>, event: &RecordedEvent) -> Result<(), OmsError> {
    let fill_id = match &event.event {
        Event::Fill { fill_id, .. } => Some(fill_id),
        _ => None,
    };
    sqlx::query("INSERT INTO oms_order_events(order_id,version,event_id,occurred_at_ms,payload,fill_id) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(event.order_id).bind(event.version).bind(event.id).bind(event.occurred_at_ms)
        .bind(Json(&event.event)).bind(fill_id).execute(&mut **tx).await?;
    Ok(())
}

async fn history(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<Vec<RecordedEvent>, OmsError> {
    let rows = sqlx::query("SELECT event_id,version,occurred_at_ms,payload FROM oms_order_events WHERE order_id=$1 ORDER BY version")
        .bind(id).fetch_all(&mut **tx).await?;
    rows.into_iter()
        .map(|row| {
            let event: Json<Event> = row.try_get("payload")?;
            Ok(RecordedEvent {
                id: row.try_get("event_id")?,
                order_id: id,
                version: row.try_get("version")?,
                occurred_at_ms: row.try_get("occurred_at_ms")?,
                event: event.0,
            })
        })
        .collect()
}
