//! Unbound HTTP handlers for embedding in an application.
use crate::{
    model::{identifier, OmsError, Order, RecordedEvent, SubmitOrder},
    Oms,
};
use async_trait::async_trait;
use axum::{
    extract::{Extension, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;
use uuid::Uuid;

/// Returns handlers only. No listener or standalone HTTP service is started.
pub fn order_routes(oms: Oms) -> Router {
    routes(oms, false, None)
}

/// Returns handlers that require a verified user ID in request extensions.
pub fn authenticated_order_routes(oms: Oms) -> Router {
    routes(oms, true, None)
}

pub fn authenticated_order_routes_with_executor(
    oms: Oms,
    executor: Arc<dyn OrderExecutor>,
) -> Router {
    routes(oms, true, Some(executor))
}

#[async_trait]
pub trait OrderExecutor: Send + Sync {
    fn is_ready(&self) -> bool;

    async fn submit(&self, user_id: Uuid, request: SubmitOrder) -> Result<Order, OmsError>;

    async fn cancel(&self, user_id: Uuid, id: Uuid, key: &str) -> Result<Order, OmsError>;

    async fn amend(
        &self,
        user_id: Uuid,
        id: Uuid,
        key: &str,
        quantity: i64,
        price: Option<i64>,
    ) -> Result<Order, OmsError>;
}

#[derive(Clone)]
struct OrderRouteState {
    oms: Oms,
    authentication_required: bool,
    executor: Option<Arc<dyn OrderExecutor>>,
}

fn routes(
    oms: Oms,
    authentication_required: bool,
    executor: Option<Arc<dyn OrderExecutor>>,
) -> Router {
    Router::new()
        .route("/orders", post(submit).get(list))
        .route("/orders/{id}", get(order).delete(delete_order))
        .route("/orders/{id}/cancel", post(cancel))
        .route("/orders/{id}/amend", post(amend))
        .route("/orders/{id}/history", get(history))
        .route("/orders/{id}/events", get(history))
        .with_state(OrderRouteState {
            oms,
            authentication_required,
            executor,
        })
}

enum ApiError {
    Order(OmsError),
    Unauthenticated,
}

impl From<OmsError> for ApiError {
    fn from(error: OmsError) -> Self {
        Self::Order(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Self::Unauthenticated => (StatusCode::UNAUTHORIZED, "authentication required"),
            Self::Order(error) => match &error {
                OmsError::Validation(_) => (StatusCode::BAD_REQUEST, "invalid request"),
                OmsError::NotFound => (StatusCode::NOT_FOUND, "order not found"),
                OmsError::Conflict | OmsError::Transition(_) => {
                    (StatusCode::CONFLICT, "order conflict")
                }
                OmsError::PaperUnsupported => {
                    (StatusCode::CONFLICT, "operation unsupported in paper mode")
                }
                OmsError::ExecutionUnavailable => (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "paper execution unavailable",
                ),
                _ => (StatusCode::INTERNAL_SERVER_ERROR, "order processing failed"),
            },
        };
        (status, Json(json!({ "error": message }))).into_response()
    }
}

fn user_id(
    authentication_required: bool,
    user: Option<Extension<Uuid>>,
) -> Result<Option<Uuid>, ApiError> {
    match user {
        Some(Extension(user_id)) => Ok(Some(user_id)),
        None if authentication_required => Err(ApiError::Unauthenticated),
        None => Ok(None),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    after: Option<Uuid>,
    limit: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel {
    key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Amend {
    key: String,
    quantity: i64,
    price: Option<i64>,
}

async fn submit(
    State(state): State<OrderRouteState>,
    user: Option<Extension<Uuid>>,
    Json(request): Json<SubmitOrder>,
) -> Result<Json<Order>, ApiError> {
    let user_id = user_id(state.authentication_required, user)?;
    if let (Some(executor), Some(user_id)) = (&state.executor, user_id) {
        return Ok(Json(executor.submit(user_id, request).await?));
    }
    let order = match user_id {
        Some(user_id) => state.oms.submit_for_user(request, user_id).await?,
        None => state.oms.submit(request).await?,
    };
    Ok(Json(order))
}

async fn order(
    State(state): State<OrderRouteState>,
    user: Option<Extension<Uuid>>,
    Path(id): Path<Uuid>,
) -> Result<Json<Order>, ApiError> {
    let user_id = user_id(state.authentication_required, user)?;
    let order = match user_id {
        Some(user_id) => state.oms.get_for_user(user_id, id).await?,
        None => state.oms.get(id).await?,
    };
    Ok(Json(order))
}

async fn list(
    State(state): State<OrderRouteState>,
    user: Option<Extension<Uuid>>,
    Query(page): Query<Page>,
) -> Result<Json<Vec<Order>>, ApiError> {
    let user_id = user_id(state.authentication_required, user)?;
    let limit = page.limit.unwrap_or(100);
    let orders = match user_id {
        Some(user_id) => state.oms.list_for_user(user_id, page.after, limit).await?,
        None => state.oms.list(page.after, limit).await?,
    };
    Ok(Json(orders))
}

async fn cancel(
    State(state): State<OrderRouteState>,
    user: Option<Extension<Uuid>>,
    Path(id): Path<Uuid>,
    Json(request): Json<Cancel>,
) -> Result<Json<Order>, ApiError> {
    identifier(&request.key)?;
    let user_id = user_id(state.authentication_required, user)?;
    if let (Some(executor), Some(user_id)) = (&state.executor, user_id) {
        return Ok(Json(executor.cancel(user_id, id, &request.key).await?));
    }
    let order = match user_id {
        Some(user_id) => state.oms.cancel_for_user(user_id, id, &request.key).await?,
        None => state.oms.cancel(id, &request.key).await?,
    };
    Ok(Json(order))
}

// DELETE is idempotent by default. An explicit key permits a new cancel
// attempt after a previous cancellation was rejected.
async fn delete_order(
    State(state): State<OrderRouteState>,
    user: Option<Extension<Uuid>>,
    Path(id): Path<Uuid>,
    request: Option<Json<Cancel>>,
) -> Result<Json<Order>, ApiError> {
    let key = request
        .map(|Json(cancel)| cancel.key)
        .unwrap_or_else(|| "delete".into());
    identifier(&key)?;
    let user_id = user_id(state.authentication_required, user)?;
    if let (Some(executor), Some(user_id)) = (&state.executor, user_id) {
        return Ok(Json(executor.cancel(user_id, id, &key).await?));
    }
    let order = match user_id {
        Some(user_id) => state.oms.cancel_for_user(user_id, id, &key).await?,
        None => state.oms.cancel(id, &key).await?,
    };
    Ok(Json(order))
}

async fn amend(
    State(state): State<OrderRouteState>,
    user: Option<Extension<Uuid>>,
    Path(id): Path<Uuid>,
    Json(request): Json<Amend>,
) -> Result<Json<Order>, ApiError> {
    identifier(&request.key)?;
    let user_id = user_id(state.authentication_required, user)?;
    if let (Some(executor), Some(user_id)) = (&state.executor, user_id) {
        return Ok(Json(
            executor
                .amend(user_id, id, &request.key, request.quantity, request.price)
                .await?,
        ));
    }
    let order = match user_id {
        Some(user_id) => {
            state
                .oms
                .amend_for_user(user_id, id, &request.key, request.quantity, request.price)
                .await?
        }
        None => {
            state
                .oms
                .amend(id, &request.key, request.quantity, request.price)
                .await?
        }
    };
    Ok(Json(order))
}

async fn history(
    State(state): State<OrderRouteState>,
    user: Option<Extension<Uuid>>,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<RecordedEvent>>, ApiError> {
    let user_id = user_id(state.authentication_required, user)?;
    let events = match user_id {
        Some(user_id) => state.oms.history_for_user(user_id, id).await?,
        None => state.oms.history(id).await?,
    };
    Ok(Json(events))
}
