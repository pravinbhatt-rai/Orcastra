use qe_oms::Oms;
use qe_service::{application, auth::SupabaseAuth, config::Config, error::ServiceError};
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
    let (supabase_url, publishable_key) = config.supabase_auth()?;
    let auth = SupabaseAuth::new(supabase_url, publishable_key)?;
    let cors_origin = config.cors_origin()?;

    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::new(config.log_level.to_ascii_lowercase()))
        .init();

    // Migrations and recovery must finish before opening the HTTP listener.
    let oms = Oms::open_with_connections(config.migration_database_url()?, config.database_url()?)
        .await?;
    // Snapshot unresolved orders for operational reconciliation. No venue
    // submission is retried during startup.
    let mut after = None;
    let mut candidates = 0usize;
    loop {
        let page = oms.reconciliation_candidates(after, 1000).await?;
        candidates += page.len();
        if page.len() < 1000 {
            break;
        }
        after = page.last().map(|order| order.id);
    }
    tracing::info!(
        startup_reconciliation_candidates = candidates,
        "OMS recovery complete"
    );
    let app = application(oms.clone(), auth, cors_origin);
    let listener = tokio::net::TcpListener::bind(config.bind_addr).await?;
    tracing::info!(address = %config.bind_addr, mode = ?config.mode, "service listening");
    let result = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await;
    oms.close().await;
    result?;
    Ok(())
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        let mut terminate =
            match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
                Ok(signal) => signal,
                Err(error) => {
                    tracing::error!(%error, "failed to register termination signal");
                    let _ = tokio::signal::ctrl_c().await;
                    return;
                }
            };
        tokio::select! {
            result = tokio::signal::ctrl_c() => {
                if let Err(error) = result { tracing::error!(%error, "failed to listen for interrupt"); }
            }
            _ = terminate.recv() => {}
        }
    }
    #[cfg(not(unix))]
    if let Err(error) = tokio::signal::ctrl_c().await {
        tracing::error!(%error, "failed to listen for interrupt");
    }
}
