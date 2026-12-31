//! Unbound HTTP handlers for embedding in an application.
use crate::{
    model::{identifier, OmsError, Order, RecordedEvent, SubmitOrder},
    Oms,
};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

/// Returns handlers only. No listener or standalone HTTP service is started.
pub fn order_routes(oms: Oms) -> Router {
    Router::new()
        .route("/orders", post(submit).get(list))
        .route("/orders/{id}", get(order))
        .route("/orders/{id}/cancel", post(cancel))
        .route("/orders/{id}/amend", post(amend))
        .route("/orders/{id}/history", get(history))
        .with_state(oms)
}

struct ApiError(OmsError);

impl From<OmsError> for ApiError {
    fn from(error: OmsError) -> Self {
        Self(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, message) = match &self.0 {
            OmsError::Validation(_) => (StatusCode::BAD_REQUEST, "invalid request"),
            OmsError::NotFound => (StatusCode::NOT_FOUND, "order not found"),
            OmsError::Conflict | OmsError::Transition(_) => {
                (StatusCode::CONFLICT, "order conflict")
            }
            _ => (StatusCode::INTERNAL_SERVER_ERROR, "order processing failed"),
        };
        (status, Json(json!({ "error": message }))).into_response()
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
    State(oms): State<Oms>,
    Json(request): Json<SubmitOrder>,
) -> Result<Json<Order>, ApiError> {
    Ok(Json(oms.submit(request).await?))
}

async fn order(State(oms): State<Oms>, Path(id): Path<Uuid>) -> Result<Json<Order>, ApiError> {
    Ok(Json(oms.get(id).await?))
}

async fn list(
    State(oms): State<Oms>,
    Query(page): Query<Page>,
) -> Result<Json<Vec<Order>>, ApiError> {
    Ok(Json(oms.list(page.after, page.limit.unwrap_or(100)).await?))
}

async fn cancel(
    State(oms): State<Oms>,
    Path(id): Path<Uuid>,
    Json(request): Json<Cancel>,
) -> Result<Json<Order>, ApiError> {
    identifier(&request.key)?;
    Ok(Json(oms.cancel(id, &request.key).await?))
}

async fn amend(
    State(oms): State<Oms>,
    Path(id): Path<Uuid>,
    Json(request): Json<Amend>,
) -> Result<Json<Order>, ApiError> {
    identifier(&request.key)?;
    Ok(Json(
        oms.amend(id, &request.key, request.quantity, request.price)
            .await?,
    ))
}

async fn history(
    State(oms): State<Oms>,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<RecordedEvent>>, ApiError> {
    Ok(Json(oms.history(id).await?))
}
