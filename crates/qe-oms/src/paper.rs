use crate::{model::Order, Oms, OmsError};
use serde_json::Value;
use sqlx::{pool::PoolConnection, postgres::PgRow, types::Json, PgPool, Postgres, Row};
use uuid::Uuid;

const PAPER_RUNTIME_LOCK: i64 = 71_620_451_002;

pub struct PaperRuntimeGuard {
    connection: Option<PoolConnection<Postgres>>,
}

impl PaperRuntimeGuard {
    pub async fn release(mut self) -> Result<(), OmsError> {
        let connection = self.connection.as_mut().ok_or(OmsError::CorruptHistory)?;
        let unlocked: bool = sqlx::query_scalar("SELECT pg_advisory_unlock($1)")
            .bind(PAPER_RUNTIME_LOCK)
            .fetch_one(&mut **connection)
            .await?;
        if !unlocked {
            return Err(OmsError::CorruptHistory);
        }
        self.connection.take();
        Ok(())
    }
}

impl Drop for PaperRuntimeGuard {
    fn drop(&mut self) {
        if let Some(connection) = &mut self.connection {
            connection.close_on_drop();
        }
    }
}

#[derive(Clone)]
pub struct PaperJournal {
    pool: PgPool,
    run_id: Uuid,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PaperRunInfo {
    pub run_id: Uuid,
    pub wall_start_ms: i64,
    pub virtual_time_ms: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PaperOrderMapping {
    pub simulator_order_id: u64,
    pub owner_id: u64,
    pub oms_order_id: Uuid,
    pub user_id: Uuid,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PaperOmsCandidate {
    pub user_id: Uuid,
    pub order: Order,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaperOperationRecord {
    pub sequence: i64,
    pub target_time_ms: i64,
    pub payload: Value,
    pub completed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaperReportRecord {
    pub delivery_index: i64,
    pub payload: Value,
    pub delivered: bool,
}

pub struct PaperAppendResult {
    pub sequence: i64,
    pub inserted: bool,
}

impl Oms {
    pub async fn open_paper_journal(
        &self,
        config: Value,
        simulator_version: i32,
        wall_start_ms: i64,
    ) -> Result<(PaperJournal, PaperRuntimeGuard), OmsError> {
        let mut connection = self.pool().acquire().await?;
        connection.close_on_drop();
        let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
            .bind(PAPER_RUNTIME_LOCK)
            .fetch_one(&mut *connection)
            .await?;
        if !locked {
            return Err(OmsError::PaperRuntimeBusy);
        }
        let guard = PaperRuntimeGuard {
            connection: Some(connection),
        };

        let pool = self.pool();
        let existing = sqlx::query(
            "SELECT run_id, simulator_version, config, status \
             FROM qe_paper_runs WHERE status IN ('active', 'diverged')",
        )
        .fetch_optional(&pool)
        .await?;
        let run_id = if let Some(row) = existing {
            let status: String = row.try_get("status")?;
            if status == "diverged" {
                return Err(OmsError::PaperDiverged);
            }
            let stored_version: i32 = row.try_get("simulator_version")?;
            let stored_config: Json<Value> = row.try_get("config")?;
            if stored_version != simulator_version || stored_config.0 != config {
                return Err(OmsError::PaperConfigurationMismatch);
            }
            row.try_get("run_id")?
        } else {
            let run_id = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO qe_paper_runs \
                 (run_id, simulator_version, config, status, wall_start_ms, created_at_ms) \
                 VALUES ($1, $2, $3, 'active', $4, $4)",
            )
            .bind(run_id)
            .bind(simulator_version)
            .bind(Json(config))
            .bind(wall_start_ms)
            .execute(&pool)
            .await?;
            run_id
        };
        Ok((PaperJournal { pool, run_id }, guard))
    }
}

impl PaperJournal {
    pub fn run_id(&self) -> Uuid {
        self.run_id
    }

    pub async fn info(&self) -> Result<PaperRunInfo, OmsError> {
        sqlx::query(
            "SELECT run_id, wall_start_ms, virtual_time_ms FROM qe_paper_runs WHERE run_id=$1",
        )
        .bind(self.run_id)
        .fetch_one(&self.pool)
        .await
        .map(|row| PaperRunInfo {
            run_id: row.get("run_id"),
            wall_start_ms: row.get("wall_start_ms"),
            virtual_time_ms: row.get("virtual_time_ms"),
        })
        .map_err(OmsError::from)
    }

    pub async fn mark_diverged(&self, reason: &str) -> Result<(), OmsError> {
        let reason = reason.chars().take(500).collect::<String>();
        sqlx::query(
            "UPDATE qe_paper_runs SET status='diverged', divergence_reason=$2 WHERE run_id=$1",
        )
        .bind(self.run_id)
        .bind(reason)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_or_create_order_mapping(
        &self,
        oms_order_id: Uuid,
        user_id: Uuid,
    ) -> Result<PaperOrderMapping, OmsError> {
        let mut tx = self.pool.begin().await?;
        let order: Option<PgRow> = sqlx::query(
            "SELECT owner_id, execution_mode, execution_run_id FROM oms_orders \
             WHERE order_id=$1 FOR UPDATE",
        )
        .bind(oms_order_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(order) = order else {
            return Err(OmsError::NotFound);
        };
        let owner: Option<Uuid> = order.try_get("owner_id")?;
        let mode: String = order.try_get("execution_mode")?;
        let run_id: Option<Uuid> = order.try_get("execution_run_id")?;
        if owner != Some(user_id) || mode != "paper" || run_id != Some(self.run_id) {
            return Err(OmsError::NotFound);
        }

        if let Some(row) = sqlx::query(
            "SELECT simulator_order_id, owner_id, user_id FROM qe_paper_orders \
             WHERE run_id=$1 AND oms_order_id=$2",
        )
        .bind(self.run_id)
        .bind(oms_order_id)
        .fetch_optional(&mut *tx)
        .await?
        {
            let mapping = mapping_from_row(row, oms_order_id)?;
            if mapping.user_id != user_id {
                return Err(OmsError::CorruptHistory);
            }
            tx.commit().await?;
            return Ok(mapping);
        }

        let existing_owner_id: Option<i64> = sqlx::query_scalar(
            "SELECT owner_id FROM qe_paper_user_owners WHERE run_id=$1 AND user_id=$2",
        )
        .bind(self.run_id)
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?;
        let owner_id = match existing_owner_id {
            Some(id) => id,
            None => {
                let id: i64 = sqlx::query_scalar(
                    "UPDATE qe_paper_runs SET next_owner_id=next_owner_id+1 \
                 WHERE run_id=$1 RETURNING next_owner_id-1",
                )
                .bind(self.run_id)
                .fetch_one(&mut *tx)
                .await?;
                sqlx::query(
                    "INSERT INTO qe_paper_user_owners(run_id,user_id,owner_id) VALUES($1,$2,$3)",
                )
                .bind(self.run_id)
                .bind(user_id)
                .bind(id)
                .execute(&mut *tx)
                .await?;
                id
            }
        };
        if owner_id <= 0 {
            return Err(OmsError::CorruptHistory);
        }

        let simulator_order_id: i64 = sqlx::query_scalar(
            "UPDATE qe_paper_runs SET next_simulator_order_id=next_simulator_order_id+1 \
             WHERE run_id=$1 RETURNING next_simulator_order_id-1",
        )
        .bind(self.run_id)
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO qe_paper_orders \
             (run_id,simulator_order_id,oms_order_id,user_id,owner_id) VALUES($1,$2,$3,$4,$5)",
        )
        .bind(self.run_id)
        .bind(simulator_order_id)
        .bind(oms_order_id)
        .bind(user_id)
        .bind(owner_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(PaperOrderMapping {
            simulator_order_id: u64::try_from(simulator_order_id)
                .map_err(|_| OmsError::CorruptHistory)?,
            owner_id: u64::try_from(owner_id).map_err(|_| OmsError::CorruptHistory)?,
            oms_order_id,
            user_id,
        })
    }

    pub async fn mappings(&self) -> Result<Vec<PaperOrderMapping>, OmsError> {
        let rows = sqlx::query(
            "SELECT simulator_order_id, owner_id, oms_order_id, user_id \
             FROM qe_paper_orders WHERE run_id=$1 ORDER BY simulator_order_id",
        )
        .bind(self.run_id)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|row| {
                let order_id = row.try_get("oms_order_id")?;
                mapping_from_row(row, order_id)
            })
            .collect()
    }

    pub async fn recovery_candidates(
        &self,
        after: Option<Uuid>,
        limit: i64,
    ) -> Result<Vec<PaperOmsCandidate>, OmsError> {
        if !(1..=1000).contains(&limit) {
            return Err(OmsError::Validation("limit must be 1–1000".into()));
        }
        let rows = sqlx::query(
            "SELECT owner_id, state FROM oms_orders WHERE execution_mode='paper' \
             AND execution_run_id=$1 AND ($2::uuid IS NULL OR order_id>$2) \
             AND state->>'status' IN ('pending_new','pending_cancel') \
             ORDER BY order_id LIMIT $3",
        )
        .bind(self.run_id)
        .bind(after)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|row| {
                let user_id: Option<Uuid> = row.try_get("owner_id")?;
                let state: Json<Order> = row.try_get("state")?;
                let user_id = user_id.ok_or(OmsError::CorruptHistory)?;
                Ok(PaperOmsCandidate {
                    user_id,
                    order: state.0,
                })
            })
            .collect()
    }

    pub async fn has_submit_operation(&self, simulator_order_id: u64) -> Result<bool, OmsError> {
        self.has_operation("submit", simulator_order_id).await
    }

    pub async fn has_cancel_operation(&self, simulator_order_id: u64) -> Result<bool, OmsError> {
        self.has_operation("cancel", simulator_order_id).await
    }

    async fn has_operation(&self, kind: &str, simulator_order_id: u64) -> Result<bool, OmsError> {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM qe_paper_operations \
             WHERE run_id=$1 AND payload->>'kind'=$2 \
               AND payload->>'simulator_order_id'=$3)",
        )
        .bind(self.run_id)
        .bind(kind)
        .bind(simulator_order_id.to_string())
        .fetch_one(&self.pool)
        .await?;
        Ok(exists)
    }

    pub async fn append_operation(
        &self,
        idempotency_key: Option<&str>,
        target_time_ms: i64,
        payload: Value,
    ) -> Result<PaperAppendResult, OmsError> {
        if target_time_ms < 0 {
            return Err(OmsError::Validation(
                "paper time must be nonnegative".into(),
            ));
        }
        let mut tx = self.pool.begin().await?;
        if let Some(key) = idempotency_key {
            if let Some(row) = sqlx::query(
                "SELECT sequence, target_time_ms, payload FROM qe_paper_operations \
                 WHERE run_id=$1 AND idempotency_key=$2",
            )
            .bind(self.run_id)
            .bind(key)
            .fetch_optional(&mut *tx)
            .await?
            {
                let sequence: i64 = row.try_get("sequence")?;
                let previous_time: i64 = row.try_get("target_time_ms")?;
                let previous_payload: Json<Value> = row.try_get("payload")?;
                if previous_time != target_time_ms || previous_payload.0 != payload {
                    return Err(OmsError::Conflict);
                }
                tx.commit().await?;
                return Ok(PaperAppendResult {
                    sequence,
                    inserted: false,
                });
            }
        }

        let row = sqlx::query(
            "SELECT status, virtual_time_ms, next_operation_sequence \
             FROM qe_paper_runs WHERE run_id=$1 FOR UPDATE",
        )
        .bind(self.run_id)
        .fetch_one(&mut *tx)
        .await?;
        let status: String = row.try_get("status")?;
        let virtual_time_ms: i64 = row.try_get("virtual_time_ms")?;
        let sequence: i64 = row.try_get("next_operation_sequence")?;
        if status != "active" {
            return Err(OmsError::PaperDiverged);
        }
        if target_time_ms < virtual_time_ms {
            return Err(OmsError::CorruptHistory);
        }
        sqlx::query(
            "UPDATE qe_paper_runs SET next_operation_sequence=next_operation_sequence+1 \
             WHERE run_id=$1",
        )
        .bind(self.run_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO qe_paper_operations \
             (run_id,sequence,target_time_ms,idempotency_key,payload) VALUES($1,$2,$3,$4,$5)",
        )
        .bind(self.run_id)
        .bind(sequence)
        .bind(target_time_ms)
        .bind(idempotency_key)
        .bind(Json(payload))
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(PaperAppendResult {
            sequence,
            inserted: true,
        })
    }

    pub async fn operations_after(
        &self,
        after: i64,
        limit: i64,
    ) -> Result<Vec<PaperOperationRecord>, OmsError> {
        let rows = sqlx::query(
            "SELECT sequence,target_time_ms,payload,completed FROM qe_paper_operations \
             WHERE run_id=$1 AND sequence>$2 ORDER BY sequence LIMIT $3",
        )
        .bind(self.run_id)
        .bind(after)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(operation_from_row).collect()
    }

    pub async fn reports(
        &self,
        operation_sequence: i64,
    ) -> Result<Vec<PaperReportRecord>, OmsError> {
        let rows = sqlx::query(
            "SELECT delivery_index,payload,delivered FROM qe_paper_reports \
             WHERE run_id=$1 AND operation_sequence=$2 ORDER BY delivery_index",
        )
        .bind(self.run_id)
        .bind(operation_sequence)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|row| {
                let payload: Json<Value> = row.try_get("payload")?;
                Ok(PaperReportRecord {
                    delivery_index: row.try_get("delivery_index")?,
                    payload: payload.0,
                    delivered: row.try_get("delivered")?,
                })
            })
            .collect()
    }

    pub async fn complete_operation(
        &self,
        sequence: i64,
        target_time_ms: i64,
        completed_at_ms: i64,
        reports: &[Value],
    ) -> Result<(), OmsError> {
        let mut tx = self.pool.begin().await?;
        let run = sqlx::query(
            "SELECT status,virtual_time_ms FROM qe_paper_runs WHERE run_id=$1 FOR UPDATE",
        )
        .bind(self.run_id)
        .fetch_one(&mut *tx)
        .await?;
        let status: String = run.try_get("status")?;
        let virtual_time_ms: i64 = run.try_get("virtual_time_ms")?;
        if status != "active" {
            return Err(OmsError::PaperDiverged);
        }
        let operation = sqlx::query(
            "SELECT target_time_ms,completed FROM qe_paper_operations \
             WHERE run_id=$1 AND sequence=$2 FOR UPDATE",
        )
        .bind(self.run_id)
        .bind(sequence)
        .fetch_one(&mut *tx)
        .await?;
        let stored_time: i64 = operation.try_get("target_time_ms")?;
        let completed: bool = operation.try_get("completed")?;
        if completed || stored_time != target_time_ms || target_time_ms < virtual_time_ms {
            return Err(OmsError::CorruptHistory);
        }
        let earlier_pending: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM qe_paper_operations \
             WHERE run_id=$1 AND sequence<$2 AND NOT completed)",
        )
        .bind(self.run_id)
        .bind(sequence)
        .fetch_one(&mut *tx)
        .await?;
        if earlier_pending {
            return Err(OmsError::CorruptHistory);
        }
        for (index, report) in reports.iter().enumerate() {
            sqlx::query(
                "INSERT INTO qe_paper_reports \
                 (run_id,operation_sequence,delivery_index,payload) VALUES($1,$2,$3,$4)",
            )
            .bind(self.run_id)
            .bind(sequence)
            .bind(i64::try_from(index).map_err(|_| OmsError::CorruptHistory)?)
            .bind(Json(report))
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query(
            "UPDATE qe_paper_operations SET completed=TRUE,completed_at_ms=$3 \
             WHERE run_id=$1 AND sequence=$2",
        )
        .bind(self.run_id)
        .bind(sequence)
        .bind(completed_at_ms)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE qe_paper_runs SET virtual_time_ms=$2 WHERE run_id=$1")
            .bind(self.run_id)
            .bind(target_time_ms)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn mark_report_delivered(
        &self,
        operation_sequence: i64,
        delivery_index: i64,
        delivered_at_ms: i64,
    ) -> Result<(), OmsError> {
        sqlx::query(
            "UPDATE qe_paper_reports SET delivered=TRUE,delivered_at_ms=$4 \
             WHERE run_id=$1 AND operation_sequence=$2 AND delivery_index=$3",
        )
        .bind(self.run_id)
        .bind(operation_sequence)
        .bind(delivery_index)
        .bind(delivered_at_ms)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

fn mapping_from_row(row: PgRow, oms_order_id: Uuid) -> Result<PaperOrderMapping, OmsError> {
    Ok(PaperOrderMapping {
        simulator_order_id: u64::try_from(row.try_get::<i64, _>("simulator_order_id")?)
            .map_err(|_| OmsError::CorruptHistory)?,
        owner_id: u64::try_from(row.try_get::<i64, _>("owner_id")?)
            .map_err(|_| OmsError::CorruptHistory)?,
        oms_order_id,
        user_id: row.try_get("user_id")?,
    })
}

fn operation_from_row(row: PgRow) -> Result<PaperOperationRecord, OmsError> {
    let payload: Json<Value> = row.try_get("payload")?;
    Ok(PaperOperationRecord {
        sequence: row.try_get("sequence")?,
        target_time_ms: row.try_get("target_time_ms")?,
        payload: payload.0,
        completed: row.try_get("completed")?,
    })
}
