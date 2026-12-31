use crate::{ExchangeError, Report};
use qe_oms::{Event, Oms, OmsError, Status};
use std::collections::{BTreeMap, VecDeque};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeliveryOutcome {
    Applied,
    Buffered,
    ExchangeError(ExchangeError),
}

/// Maps simulator IDs to OMS IDs and buffers reports arriving before acceptance.
/// Replay the simulator deliveries after a process restart to rebuild this buffer.
#[derive(Default)]
pub struct OmsDelivery {
    orders: BTreeMap<u64, Uuid>,
    pending: BTreeMap<u64, VecDeque<Report>>,
}

impl OmsDelivery {
    pub fn register(&mut self, simulated_id: u64, oms_id: Uuid) -> Result<(), OmsError> {
        if simulated_id == 0
            || self
                .orders
                .get(&simulated_id)
                .is_some_and(|id| *id != oms_id)
            || self
                .orders
                .iter()
                .any(|(id, value)| *id != simulated_id && *value == oms_id)
        {
            return Err(OmsError::Conflict);
        }
        self.orders.insert(simulated_id, oms_id);
        Ok(())
    }

    /// Errors are returned to the caller for operational handling. Simulated
    /// exchange errors do not imply an order was rejected or canceled.
    pub async fn deliver(
        &mut self,
        oms: &Oms,
        report: Report,
    ) -> Result<DeliveryOutcome, OmsError> {
        let id = report.order_id();
        let order_id = *self.orders.get(&id).ok_or(OmsError::NotFound)?;
        if let Report::Error { error, .. } = report {
            return Ok(DeliveryOutcome::ExchangeError(error));
        }
        let order = oms.get(order_id).await?;
        if order.status == Status::PendingNew
            && matches!(report, Report::Fill { .. } | Report::Canceled { .. })
        {
            self.pending.entry(id).or_default().push_back(report);
            return Ok(DeliveryOutcome::Buffered);
        }
        Self::apply(oms, order_id, report).await?;
        let queue = self.pending.entry(id).or_default();
        while let Some(next) = queue.pop_front() {
            if let Err(error) = Self::apply(oms, order_id, next.clone()).await {
                queue.push_front(next);
                return Err(error);
            }
        }
        Ok(DeliveryOutcome::Applied)
    }

    async fn apply(oms: &Oms, order_id: Uuid, report: Report) -> Result<(), OmsError> {
        let id = report.order_id();
        let (key, event) = match report {
            Report::Accepted { .. } => (
                format!("sim-ack-{id}"),
                Event::Accepted {
                    exchange_order_id: Some(format!("sim-{id}")),
                },
            ),
            Report::Rejected { reason, .. } => (
                format!("sim-reject-{id}"),
                Event::Rejected {
                    reason: format!("{reason:?}"),
                },
            ),
            Report::Canceled { .. } => (format!("sim-cancel-{id}"), Event::CancelConfirmed),
            Report::Fill {
                fill_id,
                price,
                quantity,
                ..
            } => {
                let quantity = i64::try_from(quantity)
                    .map_err(|_| OmsError::Validation("fill quantity overflow".into()))?;
                (
                    fill_id.clone(),
                    Event::Fill {
                        fill_id,
                        quantity,
                        price,
                    },
                )
            }
            Report::Error { .. } => return Ok(()),
        };
        oms.report(order_id, &key, event).await?;
        Ok(())
    }
}
