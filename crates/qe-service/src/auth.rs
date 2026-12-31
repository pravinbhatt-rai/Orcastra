use axum::{
    extract::State,
    http::{header::AUTHORIZATION, Request, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use std::time::Duration;
use thiserror::Error;
use url::Url;
use uuid::Uuid;

#[derive(Clone)]
pub struct SupabaseAuth {
    user_endpoint: String,
    publishable_key: String,
    client: reqwest::Client,
}

#[derive(Debug, Error)]
pub enum AuthInitError {
    #[error("invalid Supabase URL: {0}")]
    Url(#[from] url::ParseError),
    #[error("could not initialize HTTP client: {0}")]
    Http(#[from] reqwest::Error),
}

#[derive(Deserialize)]
struct AuthUser {
    id: Uuid,
}

enum VerificationError {
    InvalidToken,
    Unavailable,
}

impl SupabaseAuth {
    pub fn new(url: &str, publishable_key: &str) -> Result<Self, AuthInitError> {
        let user_endpoint = Url::parse(url)?.join("/auth/v1/user")?.to_string();
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()?;
        Ok(Self {
            user_endpoint,
            publishable_key: publishable_key.to_owned(),
            client,
        })
    }

    async fn verify(&self, token: &str) -> Result<Uuid, VerificationError> {
        let response = self
            .client
            .get(&self.user_endpoint)
            .header("apikey", &self.publishable_key)
            .bearer_auth(token)
            .send()
            .await
            .map_err(|_| VerificationError::Unavailable)?;
        if matches!(
            response.status(),
            StatusCode::BAD_REQUEST | StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
        ) {
            return Err(VerificationError::InvalidToken);
        }
        if !response.status().is_success() {
            return Err(VerificationError::Unavailable);
        }
        response
            .json::<AuthUser>()
            .await
            .map(|user| user.id)
            .map_err(|_| VerificationError::Unavailable)
    }
}

pub async fn require_authenticated_user(
    State(auth): State<SupabaseAuth>,
    mut request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let Some(token) = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(bearer_token)
    else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "authentication required" })),
        )
            .into_response();
    };

    match auth.verify(token).await {
        Ok(user_id) => {
            request.extensions_mut().insert(user_id);
            next.run(request).await
        }
        Err(VerificationError::InvalidToken) => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "invalid or expired access token" })),
        )
            .into_response(),
        Err(VerificationError::Unavailable) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({ "error": "authentication service unavailable" })),
        )
            .into_response(),
    }
}

fn bearer_token(value: &str) -> Option<&str> {
    let mut parts = value.split_whitespace();
    let scheme = parts.next()?;
    let token = parts.next()?;
    (scheme.eq_ignore_ascii_case("bearer") && parts.next().is_none()).then_some(token)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Router};
    use serde_json::json;
    use std::net::SocketAddr;
    use tokio::net::TcpListener;
    use tower::ServiceExt;

    async fn auth_server(
        status: StatusCode,
        body: serde_json::Value,
    ) -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address: SocketAddr = listener.local_addr().unwrap();
        let app = Router::new().route(
            "/auth/v1/user",
            get(move || {
                let body = body.clone();
                async move { (status, Json(body)) }
            }),
        );
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (format!("http://{address}"), task)
    }

    fn protected_app(auth: SupabaseAuth) -> Router {
        Router::new()
            .route(
                "/protected",
                get(
                    |axum::Extension(user_id): axum::Extension<Uuid>| async move {
                        Json(serde_json::json!({ "id": user_id }))
                    },
                ),
            )
            .layer(axum::middleware::from_fn_with_state(
                auth,
                require_authenticated_user,
            ))
    }

    #[tokio::test]
    async fn rejects_requests_without_a_bearer_token() {
        let (url, server) = auth_server(StatusCode::OK, json!({})).await;
        let auth = SupabaseAuth::new(&url, "public-test-key").unwrap();
        let response = protected_app(auth)
            .oneshot(
                Request::builder()
                    .uri("/protected")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        server.abort();
    }

    #[tokio::test]
    async fn rejects_tokens_supabase_does_not_accept() {
        for status in [
            StatusCode::BAD_REQUEST,
            StatusCode::UNAUTHORIZED,
            StatusCode::FORBIDDEN,
        ] {
            let (url, server) = auth_server(status, json!({ "message": "bad token" })).await;
            let auth = SupabaseAuth::new(&url, "public-test-key").unwrap();
            let response = protected_app(auth)
                .oneshot(
                    Request::builder()
                        .uri("/protected")
                        .header(AUTHORIZATION, "Bearer invalid")
                        .body(axum::body::Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            server.abort();
        }
    }

    #[test]
    fn rejects_malformed_bearer_tokens_without_calling_auth() {
        for value in ["", "Basic token", "Bearer", "Bearer one two"] {
            assert!(
                bearer_token(value).is_none(),
                "accepted malformed {value:?}"
            );
        }
        assert_eq!(bearer_token("bEaReR valid-token"), Some("valid-token"));
    }

    #[tokio::test]
    async fn auth_outage_returns_service_unavailable() {
        let (url, server) = auth_server(StatusCode::OK, json!({})).await;
        server.abort();
        let auth = SupabaseAuth::new(&url, "public-test-key").unwrap();
        let response = protected_app(auth)
            .oneshot(
                Request::builder()
                    .uri("/protected")
                    .header(AUTHORIZATION, "Bearer valid")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn auth_rate_limit_and_server_errors_return_service_unavailable() {
        for status in [
            StatusCode::TOO_MANY_REQUESTS,
            StatusCode::INTERNAL_SERVER_ERROR,
        ] {
            let (url, server) =
                auth_server(status, json!({ "message": "temporarily unavailable" })).await;
            let auth = SupabaseAuth::new(&url, "public-test-key").unwrap();
            let response = protected_app(auth)
                .oneshot(
                    Request::builder()
                        .uri("/protected")
                        .header(AUTHORIZATION, "Bearer valid")
                        .body(axum::body::Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
            server.abort();
        }
    }

    #[tokio::test]
    async fn accepts_and_propagates_the_supabase_verified_user_id() {
        let id = Uuid::new_v4();
        let (url, server) = auth_server(StatusCode::OK, json!({ "id": id })).await;
        let auth = SupabaseAuth::new(&url, "public-test-key").unwrap();
        let response = protected_app(auth)
            .oneshot(
                Request::builder()
                    .uri("/protected")
                    .header(AUTHORIZATION, "bEaReR valid")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["id"], id.to_string());
        server.abort();
    }
}
