# Project Architecture

## Repository audit

At Phase 0 inspection, the repository contained only `.DS_Store` and documentation. No source code, manifests, tests, CI, Docker files, API endpoints, database configuration, or runtime services were present. There is no Git metadata. No QuantPilot OS component is present in this repository, so none can be classified as reusable from this audit. This does not establish whether related code exists elsewhere.

## Target architecture

Start as a modular system with explicit boundaries. Keep deployment simple until load, availability, or ownership requirements justify a distributed topology.

```mermaid
flowchart LR
  Venue[Exchange / feed] --> Adapters[exchange-adapters - Rust]
  Adapters --> MD[market-data - Rust]
  MD --> EB[event-bus - Rust contracts]
  EB --> OB[order-book - Rust]
  EB --> Replay[replay-engine - Rust]
  Replay --> EB
  UI[dashboard - TypeScript] --> API[API boundary - Rust]
  API --> OM[order-manager - Rust]
  OM --> Risk[risk-engine - Rust]
  Risk --> Exec[execution-engine - Rust]
  Exec --> Router[smart-router - Rust]
  Router --> Adapters
  Exec --> Sim[exchange-simulator - Rust shell]
  Sim --> Match[matching-engine - C++20/23]
  Match --> Sim
  EB --> Portfolio[portfolio-engine - Rust]
  EB --> Analytics[analytics - Python]
  OM --> Store[(PostgreSQL)]
  Portfolio --> Store
```

This is a target, not a claim that modules exist. The target C++ matching core sits behind a narrow typed boundary. FFI versus local IPC remains undecided.

## Module responsibilities, language, and ownership

| Component | Language | Owns | Boundary |
|---|---|---|---|
| market-data | Rust | Normalized feed events and feed health | Consumes adapter messages; publishes market events |
| order-book | Rust | Reconstructed book per venue/instrument | Consumes snapshots/deltas; publishes book updates; sequence gaps require resync |
| matching-engine | C++20/23 | Price levels, FIFO queues, simulated matching state | Narrow typed interface used only by simulator |
| order-manager | Rust | Client identity, lifecycle, idempotency, durable order state | Validates requests and publishes order outcomes/updates |
| execution-engine | Rust | Parent intent, child-order progress, algorithm state | Coordinates risk, routing, and order manager |
| exchange-simulator | Rust + C++ core | Simulated venue rules and matching interaction | Emits explicitly simulated events; no live venue side effects |
| smart-router | Rust | Routing decisions and child-order destination | Consumes eligible intents/market state; returns routing decisions |
| risk-engine | Rust | Limits, reservations, deterministic allow/reject | Synchronous pre-submit decision; records reason and policy version |
| portfolio-engine | Rust | Position and cash/quantity ledger | Applies fills idempotently; publishes position updates |
| exchange-adapters | Rust | Venue protocol translation and connection state | Translates external messages; credentials never enter events |
| event-bus | Rust | In-process delivery and subscription lifecycle | Typed event boundary; durability is a later decision |
| replay-engine | Rust | Replay cursor and deterministic event-time sequencing | Reads historical events and republishes with replay source metadata |
| analytics | Python | Derived reports, slippage, replay analysis | Reads event exports/queries; cannot change risk or order state |
| dashboard | TypeScript/Next.js | Operator presentation and input | Calls versioned Rust API; no exchange credentials or risk bypass |

## Data ownership and communication

- Each component is the sole writer of its owned state. Other components consume events or call a defined request boundary.
- Use integer ticks and lots with instrument scale metadata for financial state, not binary floating point.
- Use synchronous request/response for pre-trade risk and order acceptance when a definitive result is required. Use typed events for state changes and analytics fan-out.
- Begin with one process and an in-process event dispatcher. Do not add Kafka, gRPC, Redis, or a service mesh without an explicit need.
- PostgreSQL is the target for durable transactional order and portfolio state. Event retention and analytical storage are undecided.
- Simulation, replay, paper, and live modes must be explicit in configuration and event source. Live mode remains disabled until separately configured and authorized.

## Audit classification

No application-level component was found. No functionality can be classified as working, partially implemented, or broken. `.DS_Store` is OS metadata, not a product component. Existing docs are a planning baseline, not executable functionality.

## Phase 1 foundation now present

At Phase 1, the Rust workspace contained a shared contract/error crate and an Axum service crate with validated configuration, structured startup logging, and health endpoint. C++ contains exact price/quantity foundation types plus a library, test, and smoke benchmark target; matching behavior is not implemented. Python contains replay event-envelope summarization and report rendering. The Next.js app exposes navigation and a real configured service health check. PostgreSQL has a local Compose service and migration ledger only. No later-phase business modules were created empty.

## Phase 2 market data

`crates/qe-market-data` owns provider contracts, normalized events, exact decimal conversion, sequence tracking and metrics. The Binance adapter translates public WebSocket and REST responses. The `EventPublisher` boundary currently supports a bounded in-process channel. The gateway publishes snapshots and deltas without maintaining an order book itself. See [Market data](MARKET_DATA.md) for recovery behavior and sources.

## Phase 3 order books

`crates/qe-order-book` owns in-memory aggregated L2 state per exchange and instrument. It consumes the Phase 2 event contract and exposes freshness-checked views. The JSON-lines CLI connects to the gateway without introducing a network service. Invalid books require a new snapshot from the gateway or caller. Metrics are derived and do not own authoritative price levels. See [Order book reconstruction](ORDER_BOOK.md) for formulas and state transitions.

## Phase 4 matching core

The qe_matching_engine C++20 library owns a single-instrument simulated book. It accepts typed requests and returns fills and order outcomes synchronously. Ordered price levels contain FIFO queues, with a separate order-ID lookup index. Acceptance sequence defines priority. The Rust simulator boundary remains future work. See [Matching engine](MATCHING_ENGINE.md) for policy and units.

## Phase 5 OMS

The Rust qe-oms crate owns transactional order state and history in PostgreSQL. It exposes typed operations and unbound HTTP handlers. The foundation service does not mount the handlers. OMS recovery rebuilds snapshots from history before serving. External venue reconciliation remains a separate integration.
