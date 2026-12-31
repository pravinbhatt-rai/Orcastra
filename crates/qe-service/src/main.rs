use qe_service::{config::Config, error::ServiceError, router};
use std::{env, path::PathBuf};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), ServiceError> {
    let environment = env::var("QE_ENV").unwrap_or_else(|_| "development".into());
    if !matches!(environment.as_str(), "development" | "test") {
        return Err(ServiceError::Configuration(format!(
            "QE_ENV must be development or test, got {environment:?}"
        )));
    }
    let config_path = PathBuf::from("config").join(format!("{environment}.toml"));
    let config = Config::load(&config_path)?;

    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::new(config.log_level.to_ascii_lowercase()))
        .init();

    let listener = tokio::net::TcpListener::bind(config.bind_addr).await?;
    tracing::info!(address = %config.bind_addr, mode = ?config.mode, "service listening");
    axum::serve(listener, router())
        .with_graceful_shutdown(async {
            if let Err(error) = tokio::signal::ctrl_c().await {
                tracing::error!(%error, "failed to listen for shutdown signal");
            }
        })
        .await?;
    Ok(())
}
