pub mod auth;
pub mod config;
pub mod error;
pub mod health;

use axum::{
    http::{header, HeaderValue, Method, StatusCode},
    middleware,
    routing::get,
    Json, Router,
};
use qe_oms::Oms;
use serde::Serialize;
use tower_http::cors::CorsLayer;

pub fn router() -> Router {
    Router::new().route("/health", get(health::health))
}

/// Construct the application only after Oms::open has completed.
pub fn application(oms: Oms, auth: auth::SupabaseAuth, cors_origin: HeaderValue) -> Router {
    let readiness = Router::new()
        .route("/ready", get(ready))
        .with_state(oms.clone());
    let orders = qe_oms::authenticated_order_routes(oms).layer(middleware::from_fn_with_state(
        auth,
        auth::require_authenticated_user,
    ));
    router().merge(readiness).merge(orders).layer(
        CorsLayer::new()
            .allow_origin(cors_origin)
            .allow_methods([Method::GET, Method::POST, Method::DELETE])
            .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]),
    )
}

#[derive(Serialize)]
struct Readiness {
    status: &'static str,
}

async fn ready(
    axum::extract::State(oms): axum::extract::State<Oms>,
) -> (StatusCode, Json<Readiness>) {
    if oms.check_database().await.is_ok() {
        (StatusCode::OK, Json(Readiness { status: "ready" }))
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(Readiness {
                status: "unavailable",
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::{TcpListener, TcpStream};

    #[tokio::test]
    async fn service_starts_on_an_ephemeral_listener() {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind test listener");
        let address = listener.local_addr().expect("read test listener address");
        let server = tokio::spawn(async move { axum::serve(listener, router()).await });

        let connection = TcpStream::connect(address).await;
        assert!(
            connection.is_ok(),
            "service should accept a local connection"
        );
        drop(connection);
        server.abort();
    }
}
