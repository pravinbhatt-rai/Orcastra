use qe_market_data::{
    binance::BinanceSpot, ChannelPublisher, ExchangeMarketDataAdapter, Subscriptions,
};
use std::time::Duration;
use tokio::sync::{mpsc, watch};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(tracing_subscriber::EnvFilter::new("info"))
        .init();
    let symbols: Vec<String> = std::env::args()
        .skip(1)
        .map(|s| s.to_ascii_uppercase())
        .collect();
    if symbols.is_empty() {
        return Err("usage: market-gateway SYMBOL [SYMBOL ...]".into());
    }
    let adapter = BinanceSpot::discover(&symbols).await?;
    let monitor = adapter.clone();
    let (events_tx, mut events_rx) = mpsc::channel(1024);
    let (stop_tx, stop_rx) = watch::channel(false);
    let monitor_task = tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(30));
        loop {
            interval.tick().await;
            tracing::info!(metrics = ?monitor.metrics(), "market data metrics");
        }
    });
    let output = tokio::spawn(async move {
        while let Some(event) = events_rx.recv().await {
            println!("{}", serde_json::to_string(&event)?);
        }
        Ok::<(), serde_json::Error>(())
    });
    let publisher = ChannelPublisher::new(events_tx);
    let result = {
        let run = adapter.run(&symbols, Subscriptions::default(), &publisher, stop_rx);
        tokio::pin!(run);
        tokio::select! {
            result = &mut run => result,
            signal = tokio::signal::ctrl_c() => {
                signal?;
                stop_tx.send(true)?;
                run.await
            }
        }
    };
    drop(publisher);
    monitor_task.abort();
    output.await??;
    result?;
    Ok(())
}
