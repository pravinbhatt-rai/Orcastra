//! Provider-independent market-data contracts and Binance Spot public adapter.

pub mod binance;
pub mod decimal;
pub mod metrics;
pub mod reliability;
pub mod types;

use async_trait::async_trait;
use thiserror::Error;

pub use metrics::{MarketDataMetrics, MetricsSnapshot};
pub use types::{InstrumentSpec, MarketEvent, MarketEventKind};

#[derive(Debug, Error)]
pub enum MarketDataError {
    #[error("invalid market-data message: {0}")]
    InvalidMessage(String),
    #[error("invalid instrument specification: {0}")]
    InvalidInstrument(String),
    #[error("market-data transport error: {0}")]
    Transport(String),
    #[error("REST rate limited (HTTP {status}); retry after {retry_after_secs:?} seconds")]
    RateLimited {
        status: u16,
        retry_after_secs: Option<u64>,
    },
    #[error("market-data publisher failed: {0}")]
    Publish(String),
    #[error("system clock is before Unix epoch")]
    Clock,
}

pub type Result<T> = std::result::Result<T, MarketDataError>;

/// Implementations can target an in-process channel now and a durable event
/// bus later without changing the exchange adapters.
#[async_trait]
pub trait EventPublisher: Send + Sync {
    async fn publish(&self, event: MarketEvent) -> Result<()>;
}

#[async_trait]
pub trait ExchangeMarketDataAdapter: Send + Sync {
    async fn run(
        &self,
        symbols: &[String],
        subscriptions: Subscriptions,
        publisher: &dyn EventPublisher,
        cancel: tokio::sync::watch::Receiver<bool>,
    ) -> Result<()>;

    async fn depth_snapshot(&self, symbol: &str) -> Result<MarketEvent>;

    fn metrics(&self) -> MetricsSnapshot;
}

/// Desired stream types, restored on every connection.
#[derive(Clone, Copy, Debug)]
pub struct Subscriptions {
    pub trades: bool,
    pub tickers: bool,
    pub best_bid_ask: bool,
    pub depth: bool,
}

impl Default for Subscriptions {
    fn default() -> Self {
        Self {
            trades: true,
            tickers: false,
            best_bid_ask: true,
            depth: true,
        }
    }
}

/// Bounded in-process publisher. Backpressure is propagated to the adapter.
pub struct ChannelPublisher(tokio::sync::mpsc::Sender<MarketEvent>);

impl ChannelPublisher {
    pub fn new(sender: tokio::sync::mpsc::Sender<MarketEvent>) -> Self {
        Self(sender)
    }
}

#[async_trait]
impl EventPublisher for ChannelPublisher {
    async fn publish(&self, event: MarketEvent) -> Result<()> {
        self.0
            .send(event)
            .await
            .map_err(|e| MarketDataError::Publish(e.to_string()))
    }
}
