use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    routing::get,
    Json, Router,
};
use qe_market_data::{
    binance::BinanceSpot, types::MarketEventKind, ChannelPublisher, ExchangeMarketDataAdapter,
    InstrumentSpec, Subscriptions,
};
use serde_json::json;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::sync::{mpsc, watch};

#[derive(Default)]
struct ServerState {
    sessions: AtomicUsize,
    snapshots: AtomicUsize,
    pongs: AtomicUsize,
}

async fn depth(State(state): State<Arc<ServerState>>) -> Json<serde_json::Value> {
    let count = state.snapshots.fetch_add(1, Ordering::SeqCst);
    Json(json!({"lastUpdateId": if count == 0 {156} else {165},
        "bids":[["0.0024","10"]], "asks":[["0.0026","12"]]}))
}

async fn stream(
    ws: WebSocketUpgrade,
    State(state): State<Arc<ServerState>>,
) -> axum::response::Response {
    ws.on_upgrade(move |socket| send_events(socket, state))
}

async fn send_events(mut socket: WebSocket, state: Arc<ServerState>) {
    let session = state.sessions.fetch_add(1, Ordering::SeqCst);
    if session == 0 {
        if socket
            .send(Message::Ping(vec![1, 2, 3].into()))
            .await
            .is_err()
        {
            return;
        }
        match tokio::time::timeout(Duration::from_secs(3), socket.recv()).await {
            Ok(Some(Ok(Message::Pong(payload)))) if payload.as_ref() == [1, 2, 3] => {
                state.pongs.fetch_add(1, Ordering::SeqCst);
            }
            _ => return,
        }
    }
    let frames = if session == 0 {
        vec![
            "invalid json".to_owned(),
            include_str!("fixtures/depth.json").to_owned(),
            include_str!("fixtures/depth.json").to_owned(),
            include_str!("fixtures/depth.json")
                .replace("\"U\":157,\"u\":160", "\"U\":163,\"u\":164"),
        ]
    } else {
        vec![include_str!("fixtures/depth.json")
            .replace("\"U\":157,\"u\":160", "\"U\":166,\"u\":167")]
    };
    for frame in frames {
        if socket.send(Message::Text(frame.into())).await.is_err() {
            return;
        }
    }
    // Keep the connection open until the client closes it.
    while socket.recv().await.is_some() {}
}

#[tokio::test]
async fn recovers_from_gap_and_publishes_snapshot_before_new_deltas() {
    let state = Arc::new(ServerState::default());
    let app = Router::new()
        .route("/stream", get(stream))
        .route("/api/v3/depth", get(depth))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let spec = InstrumentSpec::from_exchange_rules("BNBBTC", "0.00000100", "0.00100000").unwrap();
    let adapter = BinanceSpot::with_endpoints(
        vec![spec],
        &format!("http://{addr}"),
        &format!("ws://{addr}"),
    )
    .unwrap();
    let inspect = adapter.clone();
    let (tx, mut rx) = mpsc::channel(16);
    let (stop, stop_rx) = watch::channel(false);
    let task = tokio::spawn(async move {
        adapter
            .run(
                &["BNBBTC".into()],
                Subscriptions {
                    trades: false,
                    tickers: false,
                    best_bid_ask: false,
                    depth: true,
                },
                &ChannelPublisher::new(tx),
                stop_rx,
            )
            .await
    });
    let events = tokio::time::timeout(Duration::from_secs(15), async {
        let mut events = Vec::new();
        while events.len() < 4 {
            events.push(rx.recv().await.expect("publisher active"));
        }
        events
    })
    .await
    .expect("recovery completed");
    assert!(matches!(
        events[0].event_type,
        MarketEventKind::OrderBookSnapshot(_)
    ));
    assert!(matches!(
        events[1].event_type,
        MarketEventKind::OrderBookIncrementalUpdate(_)
    ));
    assert!(matches!(
        events[2].event_type,
        MarketEventKind::OrderBookSnapshot(_)
    ));
    assert!(matches!(
        events[3].event_type,
        MarketEventKind::OrderBookIncrementalUpdate(_)
    ));
    let metrics = inspect.metrics();
    assert_eq!(state.pongs.load(Ordering::SeqCst), 1);
    assert_eq!(metrics.invalid_messages, 1);
    assert_eq!(metrics.duplicates, 1);
    assert_eq!(metrics.data_gaps, 1);
    assert!(metrics.reconnect_count >= 1);
    assert!(metrics.processing_latency_total_ns > 0);
    stop.send(true).unwrap();
    task.await.unwrap().unwrap();
    server.abort();
}

#[tokio::test]
async fn reports_rest_rate_limit_and_retry_after() {
    async fn limited() -> (axum::http::StatusCode, [(&'static str, &'static str); 1]) {
        (
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            [("retry-after", "12")],
        )
    }
    let app = Router::new().route("/api/v3/depth", get(limited));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let spec = InstrumentSpec::from_exchange_rules("BNBBTC", "0.00000100", "0.00100000").unwrap();
    let adapter = BinanceSpot::with_endpoints(
        vec![spec],
        &format!("http://{addr}"),
        &format!("ws://{addr}"),
    )
    .unwrap();
    let error = adapter.depth_snapshot("BNBBTC").await.unwrap_err();
    assert!(matches!(
        error,
        qe_market_data::MarketDataError::RateLimited {
            status: 429,
            retry_after_secs: Some(12)
        }
    ));
    server.abort();
}
