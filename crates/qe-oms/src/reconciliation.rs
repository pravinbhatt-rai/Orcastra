use crate::{Event, Oms, OmsError, Order, ReconciliationIssue, Status, SubmitOrder};
use async_trait::async_trait;
use std::{collections::BTreeMap, time::Duration};
use uuid::Uuid;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VenueState {
    Pending,
    New,
    PartiallyFilled,
    Filled,
    Canceled,
    Rejected { reason: String },
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VenueFill {
    pub id: String,
    pub quantity: i64,
    pub price: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VenueOrder {
    pub client_order_id: String,
    pub exchange_order_id: Option<String>,
    pub state: VenueState,
    /// Complete observed fills, with stable IDs. Missing fills are never inferred.
    pub fills: Vec<VenueFill>,
}

#[derive(Clone, Debug, thiserror::Error, Eq, PartialEq)]
pub enum VenueError {
    #[error("venue unavailable")]
    Unavailable,
    #[error("venue outcome uncertain")]
    Uncertain,
}

#[async_trait]
pub trait VenueAdapter: Send + Sync {
    async fn lookup(&self, client_order_id: &str) -> Result<Option<VenueOrder>, VenueError>;
    async fn submit(&self, request: &SubmitOrder) -> Result<VenueOrder, VenueError>;
    async fn cancel(&self, client_order_id: &str) -> Result<VenueOrder, VenueError>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReconciliationResult {
    Resolved,
    Unresolved(ReconciliationIssue),
    Busy,
}

impl Oms {
    /// Query only. Uncertain submissions and cancellations are never resent.
    pub async fn reconcile(
        &self,
        id: Uuid,
        venue: &dyn VenueAdapter,
        timeout: Duration,
    ) -> Result<ReconciliationResult, OmsError> {
        let Some((_permit, guard)) = self.reconciliation_lock(id).await? else {
            return Ok(ReconciliationResult::Busy);
        };
        let result = match self.reconcile_locked(id, venue, timeout).await {
            Err(OmsError::Conflict | OmsError::Transition(_) | OmsError::Validation(_)) => {
                self.flag(id, ReconciliationIssue::InconsistentVenueReport)
                    .await
            }
            other => other,
        };
        // The transaction owns only the coordination lock.
        guard.rollback().await?;
        result
    }

    async fn reconcile_locked(
        &self,
        id: Uuid,
        venue: &dyn VenueAdapter,
        timeout: Duration,
    ) -> Result<ReconciliationResult, OmsError> {
        let local = self.get(id).await?;
        let observed =
            match tokio::time::timeout(timeout, venue.lookup(&local.request.client_order_id)).await
            {
                Ok(Ok(Some(order))) => order,
                Ok(Ok(None)) => return self.flag(id, ReconciliationIssue::UnknownVenueState).await,
                _ => return self.flag(id, ReconciliationIssue::VenueUnavailable).await,
            };
        if observed.client_order_id != local.request.client_order_id
            || local
                .exchange_order_id
                .as_ref()
                .is_some_and(|id| Some(id) != observed.exchange_order_id.as_ref())
        {
            return self
                .flag(id, ReconciliationIssue::InconsistentVenueReport)
                .await;
        }
        if matches!(observed.state, VenueState::Unknown | VenueState::Pending) {
            return self.flag(id, ReconciliationIssue::UnknownVenueState).await;
        }
        if let VenueState::Rejected { reason } = &observed.state {
            if !observed.fills.is_empty() {
                return self
                    .flag(id, ReconciliationIssue::InconsistentVenueReport)
                    .await;
            }
            if local.status == Status::PendingNew && observed.fills.is_empty() {
                self.report(
                    id,
                    "reconcile:rejected",
                    Event::Rejected {
                        reason: reason.clone(),
                    },
                )
                .await?;
            } else if local.status != Status::Rejected {
                return self
                    .flag(id, ReconciliationIssue::InconsistentVenueReport)
                    .await;
            }
            return self.resolve_flag(id).await;
        }
        // Validate the complete fill set against durable history before
        // applying any new fill. A missing or conflicting fill is unresolved.
        let mut fills = BTreeMap::new();
        let mut total = 0_i64;
        for fill in &observed.fills {
            if fill.id.trim().is_empty()
                || fill.id.len() > 100
                || fill.quantity <= 0
                || fill.price <= 0
                || local
                    .request
                    .price
                    .is_some_and(|limit| match local.request.side {
                        crate::Side::Buy => fill.price > limit,
                        crate::Side::Sell => fill.price < limit,
                    })
            {
                return self
                    .flag(id, ReconciliationIssue::InconsistentVenueReport)
                    .await;
            }
            if let Some(previous) = fills.insert(fill.id.as_str(), fill) {
                if previous != fill {
                    return self
                        .flag(id, ReconciliationIssue::InconsistentVenueReport)
                        .await;
                }
            } else if let Some(sum) = total.checked_add(fill.quantity) {
                total = sum;
            } else {
                return self
                    .flag(id, ReconciliationIssue::InconsistentVenueReport)
                    .await;
            }
        }
        let consistent = total <= local.request.quantity
            && match observed.state {
                VenueState::New => total == 0,
                VenueState::PartiallyFilled => total > 0 && total < local.request.quantity,
                VenueState::Filled => total == local.request.quantity,
                VenueState::Canceled => true,
                _ => false,
            };
        if !consistent {
            return self
                .flag(id, ReconciliationIssue::InconsistentVenueReport)
                .await;
        }
        for recorded in self.history(id).await? {
            if let Event::Fill {
                fill_id,
                quantity,
                price,
            } = recorded.event
            {
                if !fills
                    .get(fill_id.as_str())
                    .is_some_and(|fill| fill.quantity == quantity && fill.price == price)
                {
                    return self
                        .flag(id, ReconciliationIssue::InconsistentVenueReport)
                        .await;
                }
            }
        }
        drop(fills);
        let Some(exchange_id) = observed.exchange_order_id else {
            return self
                .flag(id, ReconciliationIssue::InconsistentVenueReport)
                .await;
        };
        if local.status == Status::PendingNew {
            self.report(
                id,
                "reconcile:accepted",
                Event::Accepted {
                    exchange_order_id: Some(exchange_id),
                },
            )
            .await?;
        } else if local.exchange_order_id.as_deref() != Some(exchange_id.as_str()) {
            return self
                .flag(id, ReconciliationIssue::InconsistentVenueReport)
                .await;
        }
        for fill in observed.fills {
            self.report(
                id,
                &format!("reconcile:fill:{}", fill.id),
                Event::Fill {
                    fill_id: fill.id,
                    quantity: fill.quantity,
                    price: fill.price,
                },
            )
            .await?;
        }
        let current = self.get(id).await?;
        match observed.state {
            VenueState::Filled if current.remaining_quantity != 0 => {
                self.flag(id, ReconciliationIssue::InconsistentVenueReport)
                    .await
            }
            VenueState::Canceled => {
                if current.status != Status::Filled && current.status != Status::Canceled {
                    self.report(id, "reconcile:canceled", Event::CancelConfirmed)
                        .await?;
                }
                self.resolve_flag(id).await
            }
            VenueState::New | VenueState::PartiallyFilled
                if current.status == Status::PendingCancel =>
            {
                self.flag(id, ReconciliationIssue::CancellationUnconfirmed)
                    .await
            }
            VenueState::New if current.status == Status::New => self.resolve_flag(id).await,
            VenueState::PartiallyFilled if current.status == Status::PartiallyFilled => {
                self.resolve_flag(id).await
            }
            VenueState::Filled if current.status == Status::Filled => self.resolve_flag(id).await,
            _ => {
                self.flag(id, ReconciliationIssue::InconsistentVenueReport)
                    .await
            }
        }
    }

    async fn flag(
        &self,
        id: Uuid,
        issue: ReconciliationIssue,
    ) -> Result<ReconciliationResult, OmsError> {
        let state: Order = self.get(id).await?;
        self.apply(
            id,
            &format!("reconcile:flag:{}:{issue:?}", state.version),
            Event::ReconciliationFlagged { issue },
        )
        .await?;
        Ok(ReconciliationResult::Unresolved(issue))
    }

    async fn resolve_flag(&self, id: Uuid) -> Result<ReconciliationResult, OmsError> {
        let state = self.get(id).await?;
        if state.reconciliation_issue.is_some() {
            self.apply(
                id,
                &format!("reconcile:resolved:{}", state.version),
                Event::ReconciliationResolved,
            )
            .await?;
        }
        Ok(ReconciliationResult::Resolved)
    }
}
