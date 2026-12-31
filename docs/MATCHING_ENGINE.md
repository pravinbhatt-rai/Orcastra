# Price-time matching engine

The C++20 library exposes `qe/matching/engine.hpp`. Each `MatchingEngine` owns one instrument's simulated order book. It is synchronous and single-writer. The caller serializes submissions and cancellations. No exchange connection or live routing exists.

## Units and identity

Prices are positive integer ticks and quantities positive integer lots. Instrument metadata specifies the decimal units in one tick and one lot and their respective decimal scales. A displayed price is ticks × price_tick_units / 10^price_scale. A displayed quantity is lots × quantity_lot_units / 10^quantity_scale. Conversion is the caller's responsibility and must check overflow and exact divisibility. The engine never uses floating point for matching.

Instrument, order and owner IDs must be nonzero. An accepted order ID is reserved for the lifetime of the engine, including after cancellation or completion. Rejected IDs may be retried. Each accepted submission receives a monotonic sequence. Caller timestamps are informational nanoseconds and do not determine priority. A fill is identified within an engine by taker sequence and zero-based fill index.

## Matching policy

These are this simulator's rules. Venue-specific rules may differ.

- Better prices execute first. Orders at the same price execute in acceptance order.
- Trades execute at the resting maker's price. A marketable limit can receive price improvement.
- Limit GTC orders match eligible liquidity and rest any remainder. Limit IOC orders cancel the remainder. Limit FOK orders are rejected without changing the book if full execution is impossible.
- Market orders have no price and support IOC or FOK. Market GTC is rejected. Market IOC cancels any unfilled remainder.
- Self-trade prevention cancels the incoming remainder when the next eligible maker has the same owner. Earlier fills against other owners stand. FOK checks this barrier before matching and rejects atomically if it cannot fill without self-trading.
- Cancellation removes a resting order by ID. Unknown, completed and already cancelled IDs return NotResting. Cancelled orders retain their unfilled quantity.
- A result includes the incoming order's status, remaining quantity, rejection or cancellation reason, and ordered fills. A partially filled GTC can rest with PartiallyFilled status.

## Data structures

Bid and ask levels use ordered maps, descending and ascending respectively. Each level contains a FIFO list. An ID index stores the side, price and list iterator for cancellation. Level lookup and removal cost O(log P) for P levels, and index lookup is expected O(1). Matching visits the consumed makers. FOK additionally scans eligible liquidity before mutation. The accepted-ID set grows with the number of accepted orders. This design requires an explicit retention policy for long-running production use.

## Verification

~~~sh
cmake -S cpp -B build/cpp -DCMAKE_BUILD_TYPE=Release
cmake --build build/cpp --parallel
ctest --test-dir build/cpp --output-on-failure
build/cpp/qe_price_time_benchmark
~~~

Unit tests cover the A/B/C/D example, price improvement, partial fills, cancellation, invalid inputs, self-trade prevention and IOC/FOK. Integration tests replay commands in independent engines. Seeded property tests compare 12,000 commands with a flat-vector reference model and a second engine, checking quantities, order priority, uncrossed books and deterministic outcomes. See [Performance report](PERFORMANCE_REPORT.md) for measured workload results.

Amendments, auctions, hidden orders, fees, exchange-specific order rules, persistence and live routing are unsupported. Allocation failure is not handled transactionally. The engine is intended for local simulation and requires a separate integration boundary before use by the Rust execution services.
