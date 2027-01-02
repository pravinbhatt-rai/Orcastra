use crate::{
    reliability::{ExponentialBackoff, SequenceDecision, SequenceTracker},
    types::*,
    EventPublisher, ExchangeMarketDataAdapter, MarketDataError, MarketDataMetrics, MetricsSnapshot,
    Result, Subscriptions,
};
use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::{
    collections::HashMap,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::watch;
use tokio_tungstenite::{connect_async, tungstenite::Message};

#[derive(Clone)]
pub struct BinanceSpot {
    rest_base: String,
    ws_base: String,
    client: reqwest::Client,
    instruments: HashMap<String, InstrumentSpec>,
    metrics: MarketDataMetrics,
}

#[derive(Deserialize)]
struct ExchangeInfo {
    symbols: Vec<SymbolInfo>,
}
#[derive(Deserialize)]
struct SymbolInfo {
    symbol: String,
    filters: Vec<Filter>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Filter {
    filter_type: String,
    tick_size: Option<String>,
    step_size: Option<String>,
}
#[derive(Deserialize)]
struct Depth {
    #[serde(rename = "lastUpdateId")]
    last_update_id: u64,
    bids: Vec<[String; 2]>,
    asks: Vec<[String; 2]>,
}

#[derive(Deserialize)]
struct Combined {
    stream: String,
    data: serde_json::Value,
}

#[derive(Deserialize)]
#[serde(tag = "e")]
enum WireEvent {
    #[serde(rename = "aggTrade")]
    Trade {
        #[serde(rename = "E")]
        event_time: i64,
        #[serde(rename = "s")]
        symbol: String,
        #[serde(rename = "a")]
        id: u64,
        #[serde(rename = "p")]
        price: String,
        #[serde(rename = "q")]
        quantity: String,
        #[serde(rename = "f")]
        first: u64,
        #[serde(rename = "l")]
        last: u64,
        #[serde(rename = "T")]
        trade_time: i64,
        #[serde(rename = "m")]
        buyer_maker: bool,
    },
    #[serde(rename = "depthUpdate")]
    Depth {
        #[serde(rename = "E")]
        event_time: i64,
        #[serde(rename = "s")]
        symbol: String,
        #[serde(rename = "U")]
        first: u64,
        #[serde(rename = "u")]
        last: u64,
        #[serde(rename = "b")]
        bids: Vec<[String; 2]>,
        #[serde(rename = "a")]
        asks: Vec<[String; 2]>,
    },
    #[serde(rename = "24hrTicker")]
    Ticker {
        #[serde(rename = "E")]
        event_time: i64,
        #[serde(rename = "s")]
        symbol: String,
        #[serde(rename = "o")]
        open: String,
        #[serde(rename = "h")]
        high: String,
        #[serde(rename = "l")]
        low: String,
        #[serde(rename = "c")]
        last: String,
        #[serde(rename = "v")]
        base_volume: String,
        #[serde(rename = "q")]
        quote_volume: String,
    },
}

#[derive(Deserialize)]
struct BookTicker {
    #[serde(rename = "u")]
    update: u64,
    #[serde(rename = "s")]
    symbol: String,
    #[serde(rename = "b")]
    bid: String,
    #[serde(rename = "B")]
    bid_qty: String,
    #[serde(rename = "a")]
    ask: String,
    #[serde(rename = "A")]
    ask_qty: String,
}

fn transport(error: impl std::fmt::Display) -> MarketDataError {
    MarketDataError::Transport(error.to_string())
}

fn now_ns() -> Result<u64> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| MarketDataError::Clock)?;
    u64::try_from(elapsed.as_nanos()).map_err(|_| MarketDataError::Clock)
}

fn levels(spec: &InstrumentSpec, raw: Vec<[String; 2]>) -> Result<Vec<BookLevel>> {
    raw.into_iter()
        .map(|[price, quantity]| {
            Ok(BookLevel {
                price_units: spec.price_units(&price)?,
                quantity_units: spec.quantity_units(&quantity, true)?,
            })
        })
        .collect()
}

impl BinanceSpot {
    pub fn new(instruments: Vec<InstrumentSpec>) -> Result<Self> {
        Self::with_endpoints(
            instruments,
            "https://api.binance.com",
            "wss://stream.binance.com:9443",
        )
    }

    /// Alternate endpoints support controlled integration tests.
    pub fn with_endpoints(instruments: Vec<InstrumentSpec>, rest: &str, ws: &str) -> Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(transport)?;
        Ok(Self {
            rest_base: rest.trim_end_matches('/').into(),
            ws_base: ws.trim_end_matches('/').into(),
            client,
            instruments: instruments
                .into_iter()
                .map(|s| (s.symbol.clone(), s))
                .collect(),
            metrics: MarketDataMetrics::default(),
        })
    }

    async fn get_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        symbol: &str,
    ) -> Result<T> {
        let response = self
            .client
            .get(format!("{}{path}", self.rest_base))
            .query(&[("symbol", symbol)])
            .send()
            .await
            .map_err(transport)?;
        let status = response.status();
        if status.as_u16() == 429 || status.as_u16() == 418 {
            let retry_after_secs = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok());
            return Err(MarketDataError::RateLimited {
                status: status.as_u16(),
                retry_after_secs,
            });
        }
        response
            .error_for_status()
            .map_err(transport)?
            .json()
            .await
            .map_err(transport)
    }

    /// Load tick and lot rules from public exchangeInfo.
    pub async fn discover(symbols: &[String]) -> Result<Self> {
        let client = Self::new(vec![])?;
        let mut specs = Vec::new();
        for symbol in symbols {
            let info: ExchangeInfo = client.get_json("/api/v3/exchangeInfo", symbol).await?;
            let item = info
                .symbols
                .into_iter()
                .find(|s| s.symbol == *symbol)
                .ok_or_else(|| MarketDataError::InvalidInstrument(format!("missing {symbol}")))?;
            let tick = item
                .filters
                .iter()
                .find(|f| f.filter_type == "PRICE_FILTER")
                .and_then(|f| f.tick_size.as_deref())
                .ok_or_else(|| MarketDataError::InvalidInstrument("missing PRICE_FILTER".into()))?;
            let step = item
                .filters
                .iter()
                .find(|f| f.filter_type == "LOT_SIZE")
                .and_then(|f| f.step_size.as_deref())
                .ok_or_else(|| MarketDataError::InvalidInstrument("missing LOT_SIZE".into()))?;
            specs.push(InstrumentSpec::from_exchange_rules(
                &item.symbol,
                tick,
                step,
            )?);
        }
        Self::new(specs)
    }

    fn spec(&self, symbol: &str) -> Result<&InstrumentSpec> {
        self.instruments
            .get(symbol)
            .ok_or_else(|| MarketDataError::InvalidInstrument(format!("unknown symbol {symbol}")))
    }

    pub fn instrument(&self, symbol: &str) -> Result<&InstrumentSpec> {
        self.spec(symbol)
    }

    pub fn normalize(&self, text: &str, received_at: u64) -> Result<MarketEvent> {
        let combined: Combined = serde_json::from_str(text)
            .map_err(|e| MarketDataError::InvalidMessage(e.to_string()))?;
        let stream = combined.stream;
        let (symbol, kind, time) = if stream.ends_with("@bookTicker") {
            let wire: BookTicker = serde_json::from_value(combined.data)
                .map_err(|e| MarketDataError::InvalidMessage(e.to_string()))?;
            let spec = self.spec(&wire.symbol)?;
            let kind = MarketEventKind::BestBidAsk(BestBidAsk {
                update_id: wire.update,
                bid_price_units: spec.price_units(&wire.bid)?,
                bid_quantity_units: spec.quantity_units(&wire.bid_qty, true)?,
                ask_price_units: spec.price_units(&wire.ask)?,
                ask_quantity_units: spec.quantity_units(&wire.ask_qty, true)?,
            });
            (wire.symbol, kind, None)
        } else {
            let wire: WireEvent = serde_json::from_value(combined.data)
                .map_err(|e| MarketDataError::InvalidMessage(e.to_string()))?;
            match wire {
                WireEvent::Trade {
                    event_time,
                    symbol,
                    id,
                    price,
                    quantity,
                    first,
                    last,
                    trade_time,
                    buyer_maker,
                } => {
                    if !stream.ends_with("@aggTrade") || first > last {
                        return Err(MarketDataError::InvalidMessage(
                            "invalid trade stream or IDs".into(),
                        ));
                    }
                    let spec = self.spec(&symbol)?;
                    let kind = MarketEventKind::Trade(Trade {
                        aggregate_trade_id: id,
                        first_trade_id: first,
                        last_trade_id: last,
                        price_units: spec.price_units(&price)?,
                        quantity_units: spec.quantity_units(&quantity, false)?,
                        buyer_is_maker: buyer_maker,
                        aggressor_side: if buyer_maker { Side::Sell } else { Side::Buy },
                        trade_time_ms: trade_time,
                    });
                    (symbol, kind, Some(event_time))
                }
                WireEvent::Depth {
                    event_time,
                    symbol,
                    first,
                    last,
                    bids,
                    asks,
                } => {
                    if !stream.contains("@depth") || first > last {
                        return Err(MarketDataError::InvalidMessage(
                            "invalid depth stream or IDs".into(),
                        ));
                    }
                    let spec = self.spec(&symbol)?;
                    let kind =
                        MarketEventKind::OrderBookIncrementalUpdate(OrderBookIncrementalUpdate {
                            first_update_id: first,
                            final_update_id: last,
                            bids: levels(spec, bids)?,
                            asks: levels(spec, asks)?,
                        });
                    (symbol, kind, Some(event_time))
                }
                WireEvent::Ticker {
                    event_time,
                    symbol,
                    open,
                    high,
                    low,
                    last,
                    base_volume,
                    quote_volume,
                } => {
                    if !stream.ends_with("@ticker") {
                        return Err(MarketDataError::InvalidMessage(
                            "invalid ticker stream".into(),
                        ));
                    }
                    let spec = self.spec(&symbol)?;
                    let kind = MarketEventKind::Ticker(Ticker {
                        open_price_units: spec.price_units(&open)?,
                        high_price_units: spec.price_units(&high)?,
                        low_price_units: spec.price_units(&low)?,
                        last_price_units: spec.price_units(&last)?,
                        base_volume_units: crate::decimal::decimal_to_units(
                            &base_volume,
                            spec.quantity_scale,
                        )?,
                        quote_volume_units: crate::decimal::decimal_to_units(&quote_volume, 8)?,
                    });
                    (symbol, kind, Some(event_time))
                }
            }
        };
        if !stream
            .split('@')
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case(&symbol))
        {
            return Err(MarketDataError::InvalidMessage(
                "stream symbol mismatch".into(),
            ));
        }
        let spec = self.spec(&symbol)?;
        Ok(MarketEvent::new(
            "binance_spot",
            spec,
            kind,
            time,
            received_at,
            SequenceStatus::NotSequenced,
        ))
    }

    fn stream_url(&self, symbols: &[String], subscriptions: Subscriptions) -> Result<String> {
        let mut streams = Vec::new();
        for symbol in symbols {
            self.spec(symbol)?;
            let symbol = symbol.to_ascii_lowercase();
            for (enabled, suffix) in [
                (subscriptions.trades, "aggTrade"),
                (subscriptions.tickers, "ticker"),
                (subscriptions.best_bid_ask, "bookTicker"),
                (subscriptions.depth, "depth@100ms"),
            ] {
                if enabled {
                    streams.push(format!("{symbol}@{suffix}"));
                }
            }
        }
        if streams.is_empty() || streams.len() > 1024 {
            return Err(MarketDataError::InvalidInstrument(
                "expected 1 to 1024 streams".into(),
            ));
        }
        Ok(format!(
            "{}/stream?streams={}",
            self.ws_base,
            streams.join("/")
        ))
    }

    async fn session(
        &self,
        url: &str,
        symbols: &[String],
        subscriptions: Subscriptions,
        publisher: &dyn EventPublisher,
        cancel: &mut watch::Receiver<bool>,
        trackers: &mut HashMap<String, SequenceTracker>,
    ) -> Result<()> {
        let (socket, _) = connect_async(url).await.map_err(transport)?;
        let (mut sink, mut stream) = socket.split();
        let correlation_id = uuid::Uuid::new_v4();
        // Connect first so updates arriving during the REST request remain
        // buffered in the socket. Discard updates already covered by the snapshot.
        if subscriptions.depth {
            for symbol in symbols {
                let mut snapshot = self.depth_snapshot(symbol).await?;
                let id = match &snapshot.event_type {
                    MarketEventKind::OrderBookSnapshot(s) => s.last_update_id,
                    _ => return Err(transport("unexpected snapshot type")),
                };
                snapshot.sequence_status = SequenceStatus::SnapshotRecovery;
                snapshot.correlation_id = correlation_id;
                publisher.publish(snapshot).await?;
                trackers.insert(format!("{symbol}:depth"), SequenceTracker::seeded(id));
            }
        }
        // Binance sends ping frames. A quiet connection is restarted if no frame arrives.
        loop {
            let message = tokio::select! {
                changed = cancel.changed() => {
                    if changed.is_err() || *cancel.borrow() { return Ok(()); }
                    continue;
                }
                frame = tokio::time::timeout(Duration::from_secs(90), stream.next()) =>
                    frame.map_err(transport)?.ok_or_else(|| transport("websocket closed"))?.map_err(transport)?,
            };
            match message {
                Message::Ping(payload) => {
                    sink.send(Message::Pong(payload)).await.map_err(transport)?
                }
                Message::Pong(_) => {}
                Message::Close(_) => return Err(transport("websocket closed")),
                Message::Text(text) => {
                    let received = now_ns()?;
                    let start = Instant::now();
                    self.metrics.message_received();
                    if serde_json::from_str::<serde_json::Value>(&text)
                        .ok()
                        .and_then(|v| {
                            v.get("data")
                                .and_then(|d| d.get("e"))
                                .and_then(|e| e.as_str())
                                .map(str::to_owned)
                        })
                        .as_deref()
                        == Some("serverShutdown")
                    {
                        return Err(transport("exchange announced server shutdown"));
                    }
                    let mut event = match self.normalize(&text, received) {
                        Ok(event) => {
                            self.metrics.message_parsed();
                            event
                        }
                        Err(error) => {
                            self.metrics.invalid_message();
                            tracing::warn!(%error, "invalid market data");
                            continue;
                        }
                    };
                    event.correlation_id = correlation_id;
                    let sequence = match &event.event_type {
                        MarketEventKind::Trade(t) => {
                            Some(("trade", t.aggregate_trade_id, t.aggregate_trade_id))
                        }
                        MarketEventKind::BestBidAsk(t) => Some(("bbo", t.update_id, t.update_id)),
                        MarketEventKind::OrderBookIncrementalUpdate(d) => {
                            Some(("depth", d.first_update_id, d.final_update_id))
                        }
                        _ => None,
                    };
                    if let Some((kind, first, last)) = sequence {
                        let key = format!("{}:{kind}", event.instrument_id);
                        let tracker = trackers.entry(key).or_default();
                        event.sequence_status = match tracker.observe_range(first, last) {
                            SequenceDecision::Initial => SequenceStatus::Initial,
                            SequenceDecision::InOrder => SequenceStatus::InOrder,
                            SequenceDecision::Duplicate => {
                                self.metrics.duplicate();
                                continue;
                            }
                            SequenceDecision::Gap { .. } if kind == "depth" => {
                                self.metrics.data_gap();
                                // Restart the connection and obtain a new snapshot
                                // while the new stream is already connected.
                                return Err(transport("depth sequence gap"));
                            }
                            SequenceDecision::Gap { .. } if kind == "bbo" => {
                                SequenceStatus::InOrder
                            }
                            SequenceDecision::Gap { .. } => {
                                self.metrics.data_gap();
                                SequenceStatus::Gap
                            }
                        };
                    }
                    publisher.publish(event).await?;
                    self.metrics.processing_latency(
                        u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX),
                    );
                }
                Message::Binary(_) => {
                    self.metrics.invalid_message();
                    tracing::warn!("unexpected binary market data frame");
                }
                _ => {}
            }
        }
    }
}

#[async_trait]
impl ExchangeMarketDataAdapter for BinanceSpot {
    async fn run(
        &self,
        symbols: &[String],
        subscriptions: Subscriptions,
        publisher: &dyn EventPublisher,
        mut cancel: watch::Receiver<bool>,
    ) -> Result<()> {
        let url = self.stream_url(symbols, subscriptions)?;
        let mut backoff = ExponentialBackoff::new(Duration::from_secs(1), Duration::from_secs(60));
        let mut trackers = HashMap::new();
        loop {
            if *cancel.borrow() {
                return Ok(());
            }
            let session_start = Instant::now();
            match self
                .session(
                    &url,
                    symbols,
                    subscriptions,
                    publisher,
                    &mut cancel,
                    &mut trackers,
                )
                .await
            {
                Ok(()) => return Ok(()),
                Err(error @ MarketDataError::Publish(_)) => {
                    self.metrics.processing_error();
                    return Err(error);
                }
                Err(error) => {
                    self.metrics.processing_error();
                    tracing::warn!(%error, "market stream disconnected");
                    if session_start.elapsed() >= Duration::from_secs(60) {
                        backoff.reset();
                    }
                    let retry = match error {
                        MarketDataError::RateLimited {
                            status,
                            retry_after_secs,
                        } => {
                            let fallback = if status == 418 { 120 } else { 1 };
                            Some(Duration::from_secs(retry_after_secs.unwrap_or(fallback)))
                        }
                        _ => None,
                    };
                    let delay = backoff.next_delay().max(retry.unwrap_or_default());
                    tokio::select! {
                        _ = tokio::time::sleep(delay) => {},
                        _ = cancel.changed() => { if *cancel.borrow() || cancel.has_changed().is_err() { return Ok(()); } }
                    }
                    self.metrics.reconnected();
                }
            }
        }
    }

    async fn depth_snapshot(&self, symbol: &str) -> Result<MarketEvent> {
        let spec = self.spec(symbol)?;
        let depth: Depth = self.get_json("/api/v3/depth", symbol).await?;
        Ok(MarketEvent::new(
            "binance_spot",
            spec,
            MarketEventKind::OrderBookSnapshot(OrderBookSnapshot {
                last_update_id: depth.last_update_id,
                bids: levels(spec, depth.bids)?,
                asks: levels(spec, depth.asks)?,
            }),
            None,
            now_ns()?,
            SequenceStatus::SnapshotRecovery,
        ))
    }

    fn metrics(&self) -> MetricsSnapshot {
        self.metrics.snapshot()
    }
}
