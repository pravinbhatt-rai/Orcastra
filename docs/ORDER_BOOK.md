# Order book reconstruction

`qe-order-book` consumes version 1 `MarketEvent` depth snapshots and incremental updates from `qe-market-data`. A `BookManager` owns one book per (exchange, instrument). The library is synchronous and single-writer per book. The CLI reads gateway JSON lines and emits derived observations.

```mermaid
flowchart LR
  G[Market gateway] --> E[MarketEvent]
  E --> M[BookManager]
  M --> B[Per-venue instrument book]
  B --> V[Fresh valid view]
  V --> Q[Quotes and metrics]
  B --> I[Invalid state]
  I -->|new snapshot| B
```

## State and recovery

A snapshot replaces both sides atomically. Prices must be positive, snapshot quantities positive and prices unique per side. Updates set absolute quantities, with zero deleting a level. Prices and quantities retain the gateway's integer units and scales. Negative quantities cannot be represented by the unsigned wire type. A final locked or crossed book is rejected. Batches that cross only temporarily during application are accepted if the final book is valid. Empty sides are permitted and two-sided quotes are unavailable.

An update range must cover the next sequence ID. Fully old ranges are ignored without refreshing the book. Gaps, invalid ranges, unknown schema versions, upstream gap flags, identity/scale changes, clock regressions and invalid levels invalidate the book. Invalid books cannot be viewed or updated until a new snapshot arrives. A snapshot older than the current sequence is rejected while the book is valid. An invalid book may accept a new recovery snapshot with a lower sequence, allowing a venue reset. Recovery is supplied by the gateway or caller; the book does not fetch network snapshots.

Freshness uses local receive timestamps and a caller-selected maximum age. Call `view(now_ns)` with the same clock domain to check freshness before use. A stale book requires a new snapshot. The CLI checks wall-clock freshness periodically, including during idle streams, and emits an invalid observation on expiry. Set `BOOK_CLOCK=event` for historical JSON lines to use event receive time instead. Real-time library consumers must check freshness on a timer. Ignored duplicates do not extend freshness.

## Operations and complexity

Each side is a Rust `BTreeMap<i64, u64>`. Insertion, replacement and deletion are O(log N) per level. Building a snapshot is O(N log N); best bid and ask use tree endpoints, O(log N) conservatively. Reading K levels is O(log N + K). Depth and metrics over K levels are O(log N + K); total depth scans all levels. A batch of M changes uses O(M) undo storage and O(M log N) update work. The instrument lookup is expected O(1).

## Metrics

Prices below are integer price units, quantities integer quantity units. Divide prices by 10^price_scale to obtain quote currency per base unit. Ratios are dimensionless. Derived metrics use f64 and may lose precision at large magnitudes. Book state remains integer. Depth sums use u128.

Let b, a be best bid and ask, and qb, qa their quantities. Let B and A be summed quantities over the nearest K levels on each side.

| Metric | Formula |
|---|---|
| Spread | a − b |
| Relative spread | (a − b) / ((a + b) / 2) |
| Midprice | (a + b) / 2 |
| Weighted midprice | (b·qb + a·qa) / (qb + qa), same-side weights |
| Microprice | (a·qb + b·qa) / (qb + qa), opposite-side weights |
| L1 imbalance | (qb − qa) / (qb + qa) |
| Depth imbalance | (B − A) / (B + A) |
| Side liquidity concentration | quantity in nearest min(C,K) levels / quantity in nearest K levels |
| Volume-weighted book pressure | (Vb − Va) / (Vb + Va), where V is the sum of price × quantity over nearest K levels |

Undefined ratios and two-sided metrics without a quote are absent. Pressure uses notional-weighted depth, so it is sensitive to prices as well as volume. The CLI requests K=10 and C=1.

## Order flow imbalance

For successive two-sided quotes, with subscripts 0 and 1 denoting previous and current, quote-event OFI is

`1[b1 >= b0]·qb1 − 1[b1 <= b0]·qb0 − 1[a1 <= a0]·qa1 + 1[a1 >= a0]·qa0`.

At unchanged prices this measures bid quantity change minus ask quantity change. A price improvement or deterioration accounts for the relevant best-level quantity. This is a quote-change classification, following Cont, Kukanov and Stoikov, *The Price Impact of Order Book Events*, Journal of Financial Econometrics 12(1), 2014, [doi:10.1093/jjfinec/nbt003](https://doi.org/10.1093/jjfinec/nbt003). One aggregated depth message is treated as one observation. The cumulative value resets on snapshot and becomes unavailable if a quote is missing or accumulation overflows. It cannot distinguish executions from cancellations or identify participants. Batched public L2 cannot reconstruct individual orders or complete L3 flow.

## Run

```sh
cargo build -p qe-market-data --bin market-gateway
cargo build -p qe-order-book --bin order-book
target/debug/market-gateway BTCUSDT | target/debug/order-book
cargo test -p qe-order-book
cargo bench -p qe-order-book --bench book
```

`BOOK_STALE_NS` sets the positive stale threshold in nanoseconds, default 30000000000. Non-depth events are skipped. A depth error emits an observation with null quote and metrics and an error string. Malformed JSON terminates the consumer because continuity is unknown. Restart with a fresh snapshot. If the consumer detects a gap or expires before the gateway does, it needs a new gateway snapshot or a restart to recover.
