# Order management

The `qe-oms` Rust crate owns order snapshots and immutable event history in PostgreSQL. Its typed service supports submission, execution reports, cancellation, local amendments, queries and recovery. HTTP handlers are mounted by qe-service after PostgreSQL initialization and recovery. The service verifies bearer access tokens with Supabase Auth and scopes HTTP order access to the authenticated user's orders.

## Lifecycle

| Event | Allowed source | Result |
|---|---|---|
| Submit | New identity | PendingNew |
| Accept | PendingNew | New |
| Reject | PendingNew | Rejected |
| Fill | New, PartiallyFilled, PendingCancel | PartiallyFilled, PendingCancel, or Filled |
| Cancel request | New, PartiallyFilled | PendingCancel |
| Cancel confirmed | PendingCancel | Canceled |
| Cancel rejected | PendingCancel | New or PartiallyFilled |
| Expire | New, PartiallyFilled, PendingCancel | Expired |
| Amend | New, PartiallyFilled, local limit order | Same status, updated quantity and price |

A fill during PendingCancel reduces the remaining quantity while cancellation is pending. A confirmed late fill after cancellation is retained. A complete fill wins the race. A subsequent cancel confirmation or rejection is a no-op for a filled or canceled order. Repeated acknowledgements with the same exchange ID are no-ops. Other impossible transitions fail. A fill must have positive quantity and price, fit the remaining quantity and respect the limit price. Canceled, rejected and expired orders retain their unfilled quantity for audit purposes.

Local amendments are allowed only for limit orders with venue `simulation` and no exchange order ID. The new total must exceed the already filled quantity. This does not amend a resting matching-engine order or a venue order.

## Identity and transactions

Client order IDs are unique per Supabase user for API-created orders. Repeating an identical original request returns the current order; changing the request under the same ID fails. Internal IDs are UUIDs. Exchange IDs are unique within a venue. Report and command keys are scoped to an order and stored with their payload. Reuse with different content fails. Rows created before migration 0003 have no owner and are not visible through authenticated HTTP routes.

Fill IDs are unique within a venue and instrument. A repeated fill under another report ID has no second effect when its content and order match. Conflicting reuse fails. Venue adapters must normalize IDs to this scope.

Each mutation locks the order row, validates the transition, inserts the event and receipt, and updates the snapshot within one PostgreSQL transaction. Fill identity is inserted in the same transaction. The event table rejects updates and deletes. Order versions are contiguous and determine replay order.

## Recovery

`Oms::open` applies migrations and replays history before returning. The service uses `Oms::open_with_connections`: a migration-only connection is closed immediately after schema changes, and a separate runtime connection performs recovery and serves requests. `recover` locks each order and rebuilds its snapshot from the ordered events, failing on invalid history. The snapshot is a derived read model. Use `reconciliation_candidates` to enumerate nonterminal orders after recovery.

A restart cannot establish whether an external venue received a pending submission or cancellation. Preserve the uncertain state and compare it against authoritative venue order and fill records before applying normalized reports. Unknown or late fills after a terminal state require reconciliation. A query-only reconciliation workflow and typed adapter boundary are implemented. No real venue adapter or automatic resend is implemented. See [Venue reconciliation](VENUE_RECONCILIATION.md).

## Interfaces

The typed service exposes `submit`, `report`, `cancel`, `amend`, `get`, `list`, `history`, `recover` and `reconciliation_candidates`. List pagination uses UUID order and a limit of 1–1000.

The mounted router provides:

| Method | Path | Input |
|---|---|---|
| POST | /orders | SubmitOrder JSON |
| GET | /orders | Optional after UUID and limit |
| GET | /orders/{id} | Order UUID |
| POST | /orders/{id}/cancel | JSON key |
| POST | /orders/{id}/amend | JSON key, quantity, price |
| GET | /orders/{id}/history or /orders/{id}/events | Order UUID |
| DELETE | /orders/{id} | Optional JSON key |

`/health` and `/ready` remain public. All OMS routes require `Authorization: Bearer <Supabase access token>`. Ownership is checked in the Rust API, and row-level security is enabled on OMS tables to prevent direct Supabase Data API access from bypassing the API's transactional invariants.

## Operations and tests

Set `SUPABASE_DB_URL` to the restricted runtime role and `SUPABASE_MIGRATOR_DB_URL` to the migration role for hosted Supabase. For local PostgreSQL, `QE_DATABASE_URL` can serve both roles:

~~~sh
cargo run -p qe-oms --bin oms-admin -- migrate
cargo run -p qe-oms --bin oms-admin -- recover
cargo test -p qe-oms
~~~

The PostgreSQL integration test is opt-in and requires a dedicated test database. Set `QE_OMS_TEST_DATABASE_URL` to that database, then run `cargo test -p qe-oms --test postgres -- --ignored`. The test creates records and deliberately damages a derived snapshot to verify recovery. CI provisions a separate database for this test.
