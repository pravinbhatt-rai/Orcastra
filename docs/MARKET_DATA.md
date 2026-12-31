# Market data gateway

## Scope

The `qe-market-data` crate implements a provider independent adapter and publisher interface, with a Binance Spot public adapter. The gateway publishes events to a bounded Tokio channel and the command line program writes JSON lines to stdout. Logs and periodic metric snapshots go to stderr. The gateway itself does not reconstruct books. The separate [order book component](ORDER_BOOK.md) consumes its depth events.

## Run

```sh
cargo run -p qe-market-data --bin market-gateway -- BTCUSDT
cargo test -p qe-market-data
```

Use Ctrl+C to stop. Symbols are currently limited to ASCII alphanumeric names. The process fetches public symbol rules before opening streams. No API key is required.

## Binance contract sources

- [Spot WebSocket streams](https://developers.binance.com/docs/binance-spot-api-docs/web-socket-streams)
- [Spot market REST endpoints](https://developers.binance.com/docs/binance-spot-api-docs/rest-api/market-data-endpoints)
- [Spot general REST information](https://developers.binance.com/docs/binance-spot-api-docs/rest-api/general-api-information)
- [Spot filters](https://developers.binance.com/docs/binance-spot-api-docs/filters)
- [Official stream specification and synchronization procedure](https://github.com/binance/binance-spot-api-docs/blob/master/web-socket-streams.md)

The adapter uses combined streams on `wss://stream.binance.com:9443/stream`, including aggregate trades, 24-hour tickers, book tickers and depth updates at 100 ms when enabled. It uses `GET /api/v3/exchangeInfo` for PRICE_FILTER and LOT_SIZE and `GET /api/v3/depth` for snapshots. Snapshot requests use the API default depth limit. The API may restrict access by region.

## Normalization

Events carry a UUID, a connection correlation ID, schema version, exchange, symbol, exchange event time in milliseconds where supplied, local receipt time in Unix nanoseconds, decimal scales, and sequence status. Aggregate trade payloads also retain trade time and the underlying trade ID range. Book ticker and REST snapshot messages have no exchange timestamp in this schema, so the field is null.

Prices and quantities are exact decimal integers. A value of 12345 at scale 2 represents 123.45. Scales come from the decimal precision of the symbol's tick and step rules. Prices and quantities must be multiples of those rules, except zero quantities are allowed for depth deletions. Additional trailing zeroes are accepted. Values that require rounding, overflow, or have invalid syntax are rejected. Ticker quote volume uses scale 8, independently of the base quantity scale.

## Recovery and publishing

Combined stream names and symbols are checked against payloads. Invalid messages are counted and logged. Trade and book ticker IDs suppress duplicates and older events. Book ticker IDs can skip because not every book change changes the best bid or ask. Trade ID gaps are marked in the event and counted.

The adapter connects the stream before requesting the depth snapshot. Updates received during the request remain buffered by the connection. Updates covered by the snapshot are discarded, overlapping ranges are accepted, and a gap triggers a reconnect and a new snapshot. The consumer receives the snapshot before subsequent deltas. Consumers must discard stale state when a recovery snapshot arrives.

Ping frames receive matching pong frames. A connection with no frames for 90 seconds is restarted. Reconnect delays double from one second to a maximum of 60 seconds and reset after a session lasting at least 60 seconds. HTTP 418 and 429 responses honor Retry-After when provided. Without that header, HTTP 418 waits at least 120 seconds and HTTP 429 waits at least one second. A closed publisher terminates the adapter. Channel backpressure is awaited.

## Metrics

`MarketDataMetrics::snapshot` exposes received, parsed, invalid, reconnect, gap, duplicate and processing error counters plus total and maximum receive to publish latency in nanoseconds. The CLI logs snapshots every 30 seconds. These counters are process local and reset on restart.

## Limitations

The gateway does not persist events, provide an HTTP metrics endpoint, reconstruct books, or guarantee delivery across process restarts. Snapshot depth is bounded by the exchange response. Exchange metadata is loaded at startup and must be refreshed by restarting if rules change. No live trading interfaces exist.
