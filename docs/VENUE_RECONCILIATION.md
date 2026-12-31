# Venue reconciliation

The OMS exposes a typed `VenueAdapter` boundary. An adapter can look up an order by its stable client ID and return its venue state and complete execution reports. Submission and cancellation methods are separate operations. The reconciliation path calls lookup only.

No real venue adapter is implemented. The fake adapter in the PostgreSQL integration test exists only in tests.

## Reconciliation behavior

- A missing, pending or unknown venue result records an unresolved issue. An unavailable or timed-out venue records a separate issue.
- A confirmed venue order can establish acceptance. Explicit rejection resolves a pending submission.
- Fill IDs, quantities and prices are checked against immutable history before new fills are applied. Conflicting or missing historical fills leave the order unresolved.
- A pending cancellation remains unresolved while the venue still reports a live order. A confirmed cancellation updates the lifecycle.
- A late confirmed fill after cancellation is appended to history. The order remains canceled unless the entire quantity has filled.
- Repeating the same observation does not duplicate fills or history. A resolved issue is cleared through a recorded event.
- PostgreSQL session advisory locks coordinate workers across processes without holding a transaction open during venue I/O. A concurrent worker receives Busy. Cancellation closes the locked connection to release the lock. Venue lookup has a caller-supplied timeout.

A reconciliation run can apply several individually committed events. If a database failure interrupts it, retrying lookup reuses durable identifiers and replays only missing effects. `qe-oms` exposes a bounded worker with per-venue adapter registration, lookup timeouts, concurrency limits, exponential retry backoff and watch-channel shutdown. The service does not configure or start it because no venue adapter is deployed; retry state is process-local.

## Tests

Use a disposable PostgreSQL database in `QE_OMS_TEST_DATABASE_URL`.

~~~sh
cargo test -p qe-oms --test reconciliation -- --ignored
~~~

Tests cover lost acknowledgements, rejection, partial and late fills, duplicate and inconsistent reports, unknown states, restart, concurrent workers and database failure. No test sends a real venue order.
