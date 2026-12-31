# API Specification

## Status

The foundation service exposes `GET /health`. The contracts below are a versioned design baseline. Phase 2 implements market event types in `qe-market-data`. Timestamps are UTC. Financial price/quantity values use integer units with instrument scale metadata.

## Common event envelope

```text
event_id: UUID                  # unique event instance
schema_version: u16             # payload schema version
occurred_at: RFC3339 UTC        # source/venue time when available
observed_at: RFC3339 UTC        # time received by this system
source: string                  # venue, simulator, replay, or component
correlation_id: UUID            # request/workflow lineage
causation_id: UUID | null       # event/request that caused this event
idempotency_key: string | null  # stable command/effect deduplication key
mode: simulation | replay | paper | live
payload: event-specific fields
```

`event_id` identifies an event, not a business order. Retried commands carry a stable idempotency key. Consumers track applied IDs/keys wherever duplicate effects matter. Serialization and compatibility enforcement remain undecided.

The Phase 1 Rust implementation provides `EventEnvelope` with UUID event/correlation/causation identifiers and a Serde representation for mode. Timestamp values are still strings and are not yet parsed/validated by the Rust type. The ten event payloads below remain design-only.

## Event contracts

| Event | Required payload | Producer → consumer / semantics |
|---|---|---|
| `MarketTrade` v1 | `venue`, `instrument_id`, `trade_id`, `price_ticks`, `quantity_lots`, `aggressor_side?` | Adapter/market-data → book, replay, analytics. Deduplicate by venue + trade ID. |
| `OrderBookUpdate` v1 | `venue`, `instrument_id`, `sequence`, `is_snapshot`, `levels[]` (`side`, `price_ticks`, `quantity_lots`), `previous_sequence?` | Order-book → execution, dashboard, analytics. Sequence gap requires resync. |
| `OrderRequest` v1 | `client_order_id`, `account_id`, `instrument_id`, `side`, `order_type`, `quantity_lots`, `limit_price_ticks?`, `time_in_force`, `idempotency_key` | Client/API or execution → order-manager. A command, not an accepted order. |
| `OrderAccepted` v1 | `client_order_id`, `order_id`, `venue?`, `accepted_quantity_lots`, `status`, `venue_order_id?` | Order-manager/adapter → execution/API. Acceptance boundary must be explicit. |
| `OrderRejected` v1 | `client_order_id`, `order_id?`, `reject_code`, `message`, `rejected_by`, `retryable` | Risk/order-manager/adapter → execution/API. Stable machine-readable reject code. |
| `OrderUpdate` v1 | `order_id`, `client_order_id`, `status`, `cumulative_filled_lots`, `leaves_lots`, `venue_order_id?`, `venue_sequence?` | Order-manager/adapter → execution, portfolio consumer, API. Respect venue ordering. |
| `TradeFill` v1 | `fill_id`, `order_id`, `client_order_id`, `venue`, `instrument_id`, `side`, `price_ticks`, `quantity_lots`, `fee_units?`, `liquidity_role?` | Adapter/simulator → order-manager and portfolio. Deduplicate by venue + fill ID; immutable. |
| `PositionUpdate` v1 | `account_id`, `instrument_id`, `net_quantity_lots`, `average_price_ticks?`, `realized_pnl_units?`, `as_of_event_id` | Portfolio-engine → API/analytics. Derived snapshot points to source event. |
| `RiskDecision` v1 | `decision_id`, `request_id`, `account_id`, `instrument_id`, `decision` (allow/reject), `reason_code`, `checked_limits[]`, `reserved_quantity_lots?`, `policy_version` | Risk-engine → order-manager/execution. Synchronous result; deterministic and auditable. |
| `ExecutionReport` v1 | `execution_id`, `parent_order_id`, `algorithm`, `status`, `target_quantity_lots`, `filled_quantity_lots`, `average_price_ticks?`, `started_at`, `completed_at?`, `child_order_ids[]` | Execution-engine → API/analytics. Child order/fill events remain authoritative for their state. |

All events use the envelope. Business IDs such as `order_id` and `fill_id` do not replace `event_id`.

## API boundary

Expose a versioned Rust API for operator/client commands and read models. The service exposes health, readiness and OMS routes described below. Authenticate callers, validate mode and limits, and route order requests through deterministic risk controls. Dashboard code must not connect directly to exchanges or hold exchange credentials.

## Market data wire format

The gateway emits serialized `MarketEvent` values with schema version, event ID, exchange, instrument, event type and data, exchange time when available, receive time in Unix nanoseconds, price and quantity scales, and sequence status. See [Market data](MARKET_DATA.md) for field conversion and recovery rules. Other event payloads remain design contracts.

## Order book interface

The Rust `BookManager::apply` accepts version 1 depth events from `qe-market-data`. `OrderBook::view(now_ns)` returns a freshness-checked view or an error. The `order-book` CLI emits JSON lines containing exchange, instrument, received_at_unix_ns, sequence, quote, metrics and error. Quote and metrics are null for invalid observations. This is a local stream interface; no HTTP order book endpoint exists. See [Order book](ORDER_BOOK.md).

## Local matching interface

The C++ MatchingEngine accepts OrderRequest and returns SubmitResult. cancel returns a CancelResult, and resting returns orders in price-time order. The interface is local C++ only. See [Matching engine](MATCHING_ENGINE.md) for validation, fill, time-in-force and self-trade rules.

## Phase 5 OMS

Typed order operations and HTTP handlers are described in [Order management](ORDER_MANAGEMENT.md). OMS routes are mounted after PostgreSQL initialization and recovery and require a Supabase Auth access token. The API enforces per-user order ownership.

## Service routes

- GET /health reports process liveness.
- GET /ready reports readiness after startup and checks database availability.
- POST /orders submits an order.
- GET /orders and GET /orders/{id} list and retrieve orders.
- DELETE /orders/{id} requests cancellation. An optional JSON key identifies a new cancellation attempt.
- GET /orders/{id}/events retrieves history.

The existing POST /orders/{id}/cancel, POST /orders/{id}/amend and GET /orders/{id}/history routes remain available. Cancellation requires an accepted order. A simulated acknowledgement is supplied separately in the service integration test.

## Readiness and shutdown

The service starts listening only after OMS initialization and recovery. GET /ready checks current database availability. GET /health reports process liveness. Graceful shutdown drains HTTP requests and closes the database pool.

## OMS reconciliation interface

The typed OMS `reconcile` operation queries a `VenueAdapter` and returns Resolved, Unresolved or Busy. It is a library interface. No public reconciliation HTTP endpoint is exposed. See [Venue reconciliation](VENUE_RECONCILIATION.md).
