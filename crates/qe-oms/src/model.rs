use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Buy,
    Sell,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum OrderType {
    Market,
    Limit,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    PendingNew,
    New,
    PartiallyFilled,
    Filled,
    PendingCancel,
    Canceled,
    Rejected,
    Expired,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SubmitOrder {
    pub client_order_id: String,
    pub venue: String,
    pub instrument: String,
    pub side: Side,
    pub order_type: OrderType,
    pub price: Option<i64>,
    pub quantity: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct Order {
    pub id: Uuid,
    pub request: SubmitOrder,
    pub exchange_order_id: Option<String>,
    pub filled_quantity: i64,
    /// Unfilled quantity, including after cancellation or expiry.
    pub remaining_quantity: i64,
    pub status: Status,
    #[serde(default)]
    pub reconciliation_issue: Option<ReconciliationIssue>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub version: i64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ReconciliationIssue {
    VenueUnavailable,
    UnknownVenueState,
    InconsistentVenueReport,
    CancellationUnconfirmed,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Submitted {
        request: SubmitOrder,
    },
    Accepted {
        exchange_order_id: Option<String>,
    },
    CancelRequested,
    CancelConfirmed,
    CancelRejected,
    Rejected {
        reason: String,
    },
    Expired,
    Fill {
        fill_id: String,
        quantity: i64,
        price: i64,
    },
    Amended {
        quantity: i64,
        price: Option<i64>,
    },
    ReconciliationFlagged {
        issue: ReconciliationIssue,
    },
    ReconciliationResolved,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
pub struct RecordedEvent {
    pub id: Uuid,
    pub order_id: Uuid,
    pub version: i64,
    pub occurred_at_ms: i64,
    pub event: Event,
}

#[derive(Debug, Error)]
pub enum OmsError {
    #[error("invalid request: {0}")]
    Validation(String),
    #[error("order not found")]
    NotFound,
    #[error("idempotency key or fill conflicts with an earlier request")]
    Conflict,
    #[error("invalid transition from {0:?}")]
    Transition(Status),
    #[error("persisted history is inconsistent")]
    CorruptHistory,
    #[error("paper execution is not currently available")]
    ExecutionUnavailable,
    #[error("operation is unsupported for paper orders")]
    PaperUnsupported,
    #[error("paper runtime is already active")]
    PaperRuntimeBusy,
    #[error("paper run configuration does not match the durable run")]
    PaperConfigurationMismatch,
    #[error("paper execution journal has diverged")]
    PaperDiverged,
    #[error("database operation failed")]
    Database(#[from] sqlx::Error),
    #[error("serialization failed")]
    Serialization(#[from] serde_json::Error),
}

pub(crate) fn identifier(value: &str) -> Result<(), OmsError> {
    if value.trim().is_empty() || value.len() > 128 {
        return Err(OmsError::Validation(
            "identifier must contain 1–128 bytes".into(),
        ));
    }
    Ok(())
}

impl SubmitOrder {
    pub fn validate(&self) -> Result<(), OmsError> {
        identifier(&self.client_order_id)?;
        identifier(&self.venue)?;
        identifier(&self.instrument)?;
        if self.quantity <= 0 {
            return Err(OmsError::Validation("quantity must be positive".into()));
        }
        match (self.order_type, self.price) {
            (OrderType::Limit, Some(p)) if p > 0 => Ok(()),
            (OrderType::Market, None) => Ok(()),
            _ => Err(OmsError::Validation(
                "limit requires positive price; market has no price".into(),
            )),
        }
    }
}

impl Order {
    pub(crate) fn initial(id: Uuid, request: SubmitOrder, at: i64) -> Result<Self, OmsError> {
        request.validate()?;
        Ok(Self {
            id,
            remaining_quantity: request.quantity,
            request,
            exchange_order_id: None,
            filled_quantity: 0,
            status: Status::PendingNew,
            reconciliation_issue: None,
            created_at_ms: at,
            updated_at_ms: at,
            version: 1,
        })
    }

    /// Returns false for a harmless late acknowledgement. All other events
    /// either change state or fail. The caller deduplicates fills durably.
    pub(crate) fn apply(&mut self, event: &Event, at: i64) -> Result<bool, OmsError> {
        let invalid = || OmsError::Transition(self.status);
        let next_version = self
            .version
            .checked_add(1)
            .ok_or(OmsError::CorruptHistory)?;
        match event {
            Event::Submitted { .. } => return Err(invalid()),
            Event::Accepted { exchange_order_id } => {
                if let Some(id) = exchange_order_id {
                    identifier(id)?;
                }
                if self.status == Status::PendingNew {
                    self.exchange_order_id = exchange_order_id.clone();
                    self.status = Status::New;
                } else if self.exchange_order_id == *exchange_order_id
                    && matches!(
                        self.status,
                        Status::New
                            | Status::PartiallyFilled
                            | Status::PendingCancel
                            | Status::Filled
                            | Status::Canceled
                            | Status::Expired
                    )
                {
                    return Ok(false);
                } else {
                    return Err(invalid());
                }
            }
            Event::CancelRequested => match self.status {
                Status::New | Status::PartiallyFilled => self.status = Status::PendingCancel,
                Status::PendingCancel => return Ok(false),
                _ => return Err(invalid()),
            },
            Event::CancelConfirmed => match self.status {
                Status::New | Status::PartiallyFilled | Status::PendingCancel => {
                    self.status = Status::Canceled
                }
                Status::Filled | Status::Canceled => return Ok(false),
                _ => return Err(invalid()),
            },
            Event::CancelRejected => match self.status {
                Status::PendingCancel => {
                    self.status = if self.filled_quantity > 0 {
                        Status::PartiallyFilled
                    } else {
                        Status::New
                    }
                }
                Status::Filled | Status::Canceled => return Ok(false),
                _ => return Err(invalid()),
            },
            Event::Rejected { reason } => {
                identifier(reason)?;
                if self.status != Status::PendingNew {
                    return Err(invalid());
                }
                self.status = Status::Rejected;
            }
            Event::Expired => {
                if !matches!(
                    self.status,
                    Status::New | Status::PartiallyFilled | Status::PendingCancel
                ) {
                    return Err(invalid());
                }
                self.status = Status::Expired;
            }
            Event::Fill {
                fill_id,
                quantity,
                price,
            } => {
                identifier(fill_id)?;
                if !matches!(
                    self.status,
                    Status::New
                        | Status::PartiallyFilled
                        | Status::PendingCancel
                        | Status::Canceled
                ) {
                    return Err(invalid());
                }
                if *quantity <= 0 || *quantity > self.remaining_quantity || *price <= 0 {
                    return Err(OmsError::Validation(
                        "invalid fill quantity or price".into(),
                    ));
                }
                if let Some(limit) = self.request.price {
                    if (self.request.side == Side::Buy && *price > limit)
                        || (self.request.side == Side::Sell && *price < limit)
                    {
                        return Err(OmsError::Validation("fill violates limit price".into()));
                    }
                }
                self.filled_quantity += *quantity;
                self.remaining_quantity -= *quantity;
                if self.remaining_quantity == 0 {
                    self.status = Status::Filled;
                } else if !matches!(self.status, Status::PendingCancel | Status::Canceled) {
                    self.status = Status::PartiallyFilled;
                }
            }
            Event::ReconciliationFlagged { issue } => {
                if self.reconciliation_issue == Some(*issue) {
                    return Ok(false);
                }
                self.reconciliation_issue = Some(*issue);
            }
            Event::ReconciliationResolved => {
                if self.reconciliation_issue.is_none() {
                    return Ok(false);
                }
                self.reconciliation_issue = None;
            }
            Event::Amended { quantity, price } => {
                if self.exchange_order_id.is_some()
                    || self.request.venue != "simulation"
                    || self.request.order_type != OrderType::Limit
                    || !matches!(self.status, Status::New | Status::PartiallyFilled)
                {
                    return Err(invalid());
                }
                if *quantity <= self.filled_quantity || !price.is_some_and(|p| p > 0) {
                    return Err(OmsError::Validation(
                        "amended quantity must exceed filled quantity and price must be positive"
                            .into(),
                    ));
                }
                self.request.quantity = *quantity;
                self.request.price = *price;
                self.remaining_quantity = quantity - self.filled_quantity;
            }
        }
        self.updated_at_ms = self.updated_at_ms.max(at);
        self.version = next_version;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> SubmitOrder {
        SubmitOrder {
            client_order_id: "client".into(),
            venue: "simulation".into(),
            instrument: "ABC".into(),
            side: Side::Buy,
            order_type: OrderType::Limit,
            price: Some(100),
            quantity: 10,
        }
    }

    #[test]
    fn lifecycle_and_cancel_race() {
        let mut order = Order::initial(Uuid::nil(), request(), 1).unwrap();
        assert!(order.apply(&Event::CancelRequested, 2).is_err());
        assert!(order
            .apply(
                &Event::Accepted {
                    exchange_order_id: None
                },
                2
            )
            .unwrap());
        assert!(!order
            .apply(
                &Event::Accepted {
                    exchange_order_id: None
                },
                3
            )
            .unwrap());
        order
            .apply(
                &Event::Fill {
                    fill_id: "f1".into(),
                    quantity: 3,
                    price: 99,
                },
                3,
            )
            .unwrap();
        assert_eq!(order.status, Status::PartiallyFilled);
        order.apply(&Event::CancelRequested, 4).unwrap();
        order
            .apply(
                &Event::Fill {
                    fill_id: "f2".into(),
                    quantity: 7,
                    price: 100,
                },
                5,
            )
            .unwrap();
        assert_eq!(order.status, Status::Filled);
        assert!(!order.apply(&Event::CancelConfirmed, 6).unwrap());
        assert!(order.apply(&Event::CancelRequested, 7).is_err());
        assert_eq!(order.filled_quantity, 10);
        assert_eq!(order.remaining_quantity, 0);
    }

    #[test]
    fn rejects_invalid_fills_and_amendments() {
        let mut order = Order::initial(Uuid::nil(), request(), 1).unwrap();
        order
            .apply(
                &Event::Accepted {
                    exchange_order_id: None,
                },
                2,
            )
            .unwrap();
        for (quantity, price) in [(0, 100), (11, 100), (1, 101)] {
            assert!(order
                .apply(
                    &Event::Fill {
                        fill_id: "f".into(),
                        quantity,
                        price
                    },
                    3
                )
                .is_err());
        }
        order
            .apply(
                &Event::Fill {
                    fill_id: "f".into(),
                    quantity: 3,
                    price: 100,
                },
                3,
            )
            .unwrap();
        assert!(order
            .apply(
                &Event::Amended {
                    quantity: 3,
                    price: Some(99)
                },
                4
            )
            .is_err());
        order
            .apply(
                &Event::Amended {
                    quantity: 8,
                    price: Some(99),
                },
                4,
            )
            .unwrap();
        assert_eq!(order.remaining_quantity, 5);
        order.apply(&Event::CancelRequested, 5).unwrap();
        order.apply(&Event::CancelRejected, 6).unwrap();
        assert_eq!(order.status, Status::PartiallyFilled);
        order.apply(&Event::Expired, 7).unwrap();
        assert_eq!(order.status, Status::Expired);
        assert!(order.apply(&Event::CancelRequested, 8).is_err());
    }

    #[test]
    fn rejects_and_validates_requests() {
        let mut r = request();
        r.quantity = 0;
        assert!(r.validate().is_err());
        r.quantity = 1;
        r.price = None;
        assert!(r.validate().is_err());
        r.order_type = OrderType::Market;
        assert!(r.validate().is_ok());
        let mut order = Order::initial(Uuid::nil(), r, 1).unwrap();
        order
            .apply(
                &Event::Rejected {
                    reason: "venue reject".into(),
                },
                2,
            )
            .unwrap();
        assert_eq!(order.status, Status::Rejected);
        assert!(order
            .apply(
                &Event::Accepted {
                    exchange_order_id: None
                },
                3
            )
            .is_err());
    }
}
