# Implementation Status

## Current status — 2026-12-31

The historical phase matrices below are snapshots from earlier implementation
gates; this section supersedes their stale current-state claims.

- **Supabase Auth and ownership:** implemented in `qe-service` and `qe-oms`.
  Requests verify bearer tokens with Supabase Auth; order access is scoped to
  the verified user UUID.
- **Database access:** OMS migrations 0001–0004 run through a migration-only
  connection that closes before recovery and runtime access. Migration 0004
  grants the separate `qe_service` runtime role bounded OMS permissions and an
  RLS policy; hosted URLs require TLS.
- **Reconciliation:** venue lookups now run without an open PostgreSQL
  transaction. A session advisory lock is held on a dedicated connection and
  is released safely on cancellation. A bounded, retrying worker is available
  in the `qe-oms` library, but `qe-service` does not start it because no venue
  adapter is configured.
- **Simulator:** the deterministic library and OMS report bridge work in local
  PostgreSQL tests. There is still no durable simulator run journal, automatic
  HTTP order routing, or market-data-to-simulator service path. `QE_MODE=paper`
  is rejected rather than silently running without execution orchestration.
- **Verification:** mocked Auth and disposable local PostgreSQL checks pass.
  Hosted Supabase testing is blocked pending explicit identification and
  authorization of a dedicated development/test project and its test users.
  No live venue operations were performed. Phase 7 work has not started.

## Phase 0 verification

**VERIFIED.** The Phase 0 audit and architecture acceptance criteria were rechecked before Phase 1 work. The workspace had only `.DS_Store` and documentation, no Git metadata or pre-existing application implementation, and no QuantPilot OS component in this repository. There was no prior runtime to regression-test; no available tests/builds existed at that point.

## Phase 1 matrix

| Requirement | Status | Implementation location | Test evidence | Remaining work |
|---|---|---|---|---|
| Phase 0 audit and classification | VERIFIED | `PROJECT_ARCHITECTURE.md`, `VERIFICATION_REPORT.md` | Filesystem audit rerun; no prior code/tests existed | Re-audit as repository changes |
| QuantPilot OS reuse assessment | VERIFIED | `PROJECT_ARCHITECTURE.md` | None found in workspace | Inspect external source if supplied |
| Architecture and boundaries | VERIFIED | `PROJECT_ARCHITECTURE.md` | Docs reviewed and used for foundation layout | Refine when runtime needs require |
| Versioned event envelope | VERIFIED | `crates/qe-core/src/event.rs` | JSON round-trip unit test passed | Payload contracts remain design-only |
| Event payload contracts | IMPLEMENTED | `API_SPECIFICATION.md` | Documentation only | Implement and test when event-producing components arrive |
| Rust workspace, config, errors, logging, health | VERIFIED | `Cargo.toml`, `crates/qe-*` | fmt, clippy, 8 Rust tests, and local `/health` smoke check passed | Add business modules in later phases |
| C++20 library, test, benchmark targets | VERIFIED | `cpp/` | Phase 1 CMake configure/build and type test passed | Matching behavior added in Phase 4 |
| Python analytics/replay/report packages | VERIFIED | `python/`, `pyproject.toml`, `uv.lock` | `uv sync`; pytest 5/5 passed | Add domain analytics in later phases |
| Frontend navigation and service status | VERIFIED | `frontend/` | ESLint and Next production build passed; npm audit 0 vulnerabilities | Full dashboard is future scope |
| Environment config and secret exclusion | VERIFIED | `config/`, `.env.example`, `.gitignore` | Config tests passed; ignore rules inspected | No credential integration exists |
| PostgreSQL service and migration ledger | VERIFIED | `docker-compose.yml`, `db/migrations/` | Compose config, healthy container, SQL migration and table query passed | Add application persistence in a later phase |
| CI workflow | IMPLEMENTED | `.github/workflows/ci.yml` | Equivalent local language checks passed; workflow not run on GitHub | Confirm hosted workflow on first push |
| Database connectivity | NOT_STARTED | None | Not implemented | Add only with a persistence phase |
| Market data ingestion and normalization | VERIFIED | `crates/qe-market-data/` | Parser and controlled stream tests plus live Binance smoke passed | Add providers and operational deployment as needed |
| Order book reconstruction | VERIFIED | `crates/qe-order-book/` | Phase 3 tests and benchmark | Integrate downstream consumers |
| Price-time priority matching | VERIFIED | cpp/include/qe/matching/engine.hpp, cpp/src/engine.cpp | Unit, integration and reference property tests | Integrate with exchange simulator |
| Order lifecycle and execution management | NOT_STARTED | None | No implementation or tests | Implement in scoped phase |
| Exchange simulation | NOT_STARTED | None | No implementation or tests | Implement in scoped phase |
| Risk management | NOT_STARTED | None | No implementation or tests | Implement in scoped phase |
| Execution algorithms and smart routing | NOT_STARTED | None | No implementation or tests | Implement in scoped phase |
| Historical replay engine | NOT_STARTED | None | No implementation or tests | Implement in scoped phase |
| Offline analytics foundation | VERIFIED | `python/src/qe_analytics/` | pytest 5/5 passed | Add domain reports in scoped phase |
| Gateway recovery and observability | VERIFIED | `crates/qe-market-data/` | Controlled reconnect and metrics tests | Add service wide recovery and external metrics later |
| Paper trading | NOT_STARTED | None | No implementation or tests | Implement with explicit mode controls |

## Phase 2 matrix

| Requirement | Status | Implementation location | Test evidence | Remaining work |
|---|---|---|---|---|
| Provider interface and Binance Spot adapter | VERIFIED | `crates/qe-market-data/src/binance.rs`, `lib.rs` | Controlled REST/WebSocket and live Binance smoke | Additional providers deferred |
| Exact normalization and timestamps | VERIFIED | `decimal.rs`, `types.rs`, `binance.rs` | Decimal and recorded message tests | Refresh instrument metadata on change in future |
| Reconnect, heartbeat, duplicate and gap detection | VERIFIED | `reliability.rs`, `binance.rs` | Controlled server ping/pong, duplicate, gap and reconnect test | Long duration soak testing |
| Snapshot recovery | VERIFIED | `binance.rs` | Controlled snapshot before resumed delta | No book reconstruction in this phase |
| Publishing and metrics | VERIFIED | `lib.rs`, `metrics.rs`, `src/bin/market-gateway.rs` | Channel and metric assertions in integration test, live JSON output | External metrics exporter and durable delivery deferred |

## Architecture gap assessment

| Capability | Current state |
|---|---|
| Real-time market data ingestion | Binance Spot public adapter verified |
| Market data normalization | Verified for supported Binance streams |
| Order book reconstruction | Verified aggregated L2 reconstruction, freshness and snapshot recovery |
| Price-time priority matching | Verified local C++ engine |
| Order lifecycle management | Unimplemented |
| Execution management | Unimplemented |
| Exchange simulation | Unimplemented |
| Risk management | Unimplemented |
| Execution algorithms | Unimplemented |
| Historical event replay | Unimplemented |
| Performance measurement | Order book benchmark and C++ foundation smoke benchmark |
| Fault recovery | Gateway reconnect and snapshot recovery verified; other services pending |
| Observability | Market data counters and latency snapshots available; no monitoring stack |
| Paper trading | Unimplemented |

Phase 1 foundation rows marked VERIFIED cover only their stated foundations; they do not imply trading capability. Live order submission and execution orchestration remain unimplemented.

## Phase 3 matrix

| Requirement | Status | Evidence | Remaining work |
|---|---|---|---|
| Snapshot and incremental L2 books | VERIFIED | `qe-order-book` reconstruction and property tests | Additional venue semantics |
| Sequence, integrity and freshness | VERIFIED | Gap, duplicate, crossed, clock, schema and stale tests | Operational resnapshot orchestration |
| Independent instruments | VERIFIED | Multi-instrument test and benchmark | Capacity testing |
| Microstructure and quote OFI | VERIFIED | Hand-calculated metric and flow tests | Trade-level attribution unavailable |
| Gateway observation CLI | VERIFIED | JSON stream, malformed input, idle expiry tests | Durable delivery deferred |
| Performance | VERIFIED | `PERFORMANCE_REPORT.md` and release benchmark | Production load and tail latency testing |

## Phase 4 matrix

| Requirement | Status | Implementation location | Test evidence | Remaining work |
|---|---|---|---|---|
| Price-time matching and fills | VERIFIED | cpp/src/engine.cpp | FIFO example and reference model | Simulator integration |
| Market, limit, GTC, IOC, FOK | VERIFIED | cpp/include/qe/matching/engine.hpp | Policy and invalid input tests | Venue-specific policies |
| Cancellation and self-trade prevention | VERIFIED | cpp/src/engine.cpp | Cancellation and self-trade tests | Amendments deferred |
| Deterministic replay and invariants | VERIFIED | cpp/tests/ | Integration replay and 12,000 randomized commands | Larger soak workloads |
| Throughput and latency | VERIFIED | cpp/benchmarks/matching_benchmark.cpp | Release benchmark | Representative production workloads |

## Phase 5 matrix

| Requirement | Status | Implementation | Evidence | Remaining work |
|---|---|---|---|---|
| Lifecycle and validation | VERIFIED | crates/qe-oms/src/model.rs | State machine tests | Venue-specific reconciliation |
| Durable identity and idempotency | VERIFIED | crates/qe-oms/src/store.rs | PostgreSQL concurrent fill tests | None for local scope |
| Immutable history and recovery | VERIFIED | db/migrations/0002_order_management.sql | Snapshot rebuild and immutable history tests | Operational retention |
| HTTP request handlers | IMPLEMENTED | crates/qe-oms/src/http.rs, crates/qe-service | Workspace tests; opt-in PostgreSQL restart test | Live Supabase deployment validation |
| Authenticated HTTP access | IMPLEMENTED | crates/qe-service/src/auth.rs, crates/qe-oms/src/store.rs | Supabase Auth mock tests and per-user ownership integration test | Live Supabase token/database validation |

Earlier independent verification found that the foundation service returned 404 for OMS routes and readiness. The current implementation mounts OMS routes behind Supabase Auth token verification. Live Supabase connectivity has not been independently verified. See [independent verification](PHASE_5_INDEPENDENT_VERIFICATION.md) for the earlier state.

## Phase 5 service integration

OMS is mounted in qe-service after database connection, migrations and replay. Actual process tests cover HTTP, restart, snapshot repair and unavailable database startup. Authenticated access is implemented; live Supabase validation and venue reconciliation remain incomplete.

## Phase 5 startup and recovery

Startup, migration failure handling, replay failure handling and repeated restart tests passed against disposable PostgreSQL. Startup records the number of unresolved orders. This is an operational count; live Supabase validation and venue reconciliation remain incomplete.

## Phase 5 venue reconciliation

The typed venue boundary and query-only reconciliation workflow are implemented and tested with a simulated adapter and disposable PostgreSQL. Unknown outcomes persist as unresolved issues. Real venue connectivity, authenticated account access and Supabase verification remain incomplete. See [Venue reconciliation](VENUE_RECONCILIATION.md).

## Phase 5 final gate

**IN_PROGRESS.** Local simulated reconciliation and PostgreSQL regression tests passed. Live Supabase verification and real venue integration remain outstanding. See [verification report](VERIFICATION_REPORT.md).

## Phase 6 matrix

| Requirement | Status | Evidence | Remaining work |
|---|---|---|---|
| Matching and execution simulation | IMPLEMENTED | `qe-exchange-sim` uses the C++ engine | Explicit caller integration into service |
| Market depth, spread, volatility and impact | IMPLEMENTED | Scenario tests | Calibration against real venues |
| Fees and slippage | IMPLEMENTED | Fill reports and scenario assertions | Durable cost ledger |
| Faults and deterministic replay | IMPLEMENTED | Seeded scenario and failure tests | Durable simulator checkpoints |
| OMS integration | VERIFIED locally | PostgreSQL integration test | Service orchestration |
| Phase 5 prerequisite gate | NOT MET | Historical snapshot; current waiver is not established | Live Supabase deployment and reconciliation verification remain open |

See [Exchange simulator](EXCHANGE_SIMULATOR.md) for assumptions and scope.
