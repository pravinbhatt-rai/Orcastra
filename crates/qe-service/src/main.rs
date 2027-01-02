use qe_market_data::binance::BinanceSpot;
use qe_oms::Oms;
use qe_paper::{PaperRuntime, PaperRuntimeConfig};
use qe_service::{
    application_with_executor, auth::SupabaseAuth, config::Config, error::ServiceError,
};
use std::{env, path::PathBuf, sync::Arc};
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
    let paper_runtime = if config.mode == qe_service::config::RuntimeMode::Paper {
        let settings = config
            .paper
            .as_ref()
            .ok_or_else(|| ServiceError::Configuration("paper settings are required".into()))?;
        let symbols = vec![settings.symbol.clone()];
        let adapter = BinanceSpot::discover(&symbols).await.map_err(|error| {
            ServiceError::Configuration(format!(
                "could not initialize public Binance paper feed: {error}"
            ))
        })?;
        let instrument = adapter.instrument(&settings.symbol).map_err(|error| {
            ServiceError::Configuration(format!("could not load paper instrument rules: {error}"))
        })?;
        let runtime_config = PaperRuntimeConfig {
            symbol: settings.symbol.clone(),
            instrument: instrument.clone(),
            book_stale_after_ms: settings.book_stale_after_ms,
            readiness_timeout_secs: settings.readiness_timeout_secs,
            event_capacity: settings.event_capacity,
        };
        Some(PaperRuntime::start(oms.clone(), Arc::new(adapter), runtime_config).await?)
    } else {
        None
    };
    let executor = paper_runtime
        .as_ref()
        .map(|runtime| Arc::new(runtime.handle()) as Arc<dyn qe_oms::OrderExecutor>);
    let app = application_with_executor(oms.clone(), auth, cors_origin, executor);
    let listener = tokio::net::TcpListener::bind(config.bind_addr).await?;
    tracing::info!(address = %config.bind_addr, mode = ?config.mode, "service listening");
    let result = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await;
    if let Some(runtime) = paper_runtime {
        if let Err(error) = runtime.shutdown().await {
            tracing::error!(%error, "paper runtime shutdown failed");
            oms.close().await;
            return Err(error.into());
        }
    }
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
