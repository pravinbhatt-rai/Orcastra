pub mod config;
pub mod error;
pub mod health;

use axum::{routing::get, Router};

pub fn router() -> Router {
    Router::new().route("/health", get(health::health))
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
