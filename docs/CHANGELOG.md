# Changelog

## 2026-12-31 — Supabase and reconciliation hardening

- Separated migration and runtime PostgreSQL connections; added the restricted
  `qe_service` grants/RLS migration and TLS validation for hosted URLs.
- Made reconciliation use a cancellation-safe session advisory lock, without
  retaining a database transaction across venue I/O.
- Added a bounded `qe-oms` reconciliation worker with concurrency limits,
  lookup timeouts, capped exponential backoff and graceful shutdown.
- Added an explicitly gated hosted Supabase test; it was not run because no
  dedicated development/test project was confirmed.
- Kept paper mode disabled until durable simulator, market-data and OMS
  orchestration is available.

## Phase 2 — Market data gateway

- Added Binance Spot public ingestion, exact normalization, bounded reconnects, snapshot recovery and channel publishing.
- Added process local metrics, CLI and controlled server tests.
- Installed Docker CLI, Compose and Colima for local PostgreSQL verification.

## 2026-12-31 — Phase 1

- Added Rust workspace crates for shared event/error types and a validated-config Axum health service.
- Added C++20 CMake library, deterministic type test, and foundation benchmark target; no matching logic.
- Added locked `uv` analytics/replay/report packages and tests.
- Added Next.js service-status foundation with locked, audited dependencies.
- Added environment config, secret ignore rules, PostgreSQL Compose service/migration ledger, CI, and development commands.

## 2026-12-31 — Phase 0

- Audited the workspace and documented that no application implementation, manifests, tests, CI, Docker, database, or API exists.
- Established target architecture, module ownership, event contracts, command availability, and explicit gaps.
- No runtime functionality was added or removed.

## 2026-12-31

- Recorded the empty repository baseline and target constraints from the master development instruction.
- No application functionality was implemented.

## Phase 3

- Added aggregated order book reconstruction, integrity checks, microstructure metrics, quote OFI, JSON-lines observations and benchmarks.

## Phase 4

- Added deterministic C++ price-time matching, cancellation, GTC/IOC/FOK and self-trade handling.
- Added reference-model property tests, integration replay and a throughput/latency benchmark.

## Phase 5

- Added the OMS lifecycle, PostgreSQL event history, idempotency, recovery and unbound HTTP handlers.
- Added PostgreSQL integration tests and a local migration and recovery command.

## Phase 5 service integration

- Mounted existing OMS handlers after PostgreSQL initialization and recovery.
- Added readiness, DELETE cancellation and event-history aliases.
- Added actual-process PostgreSQL integration and startup-failure tests.

## Phase 5 recovery verification

- Added startup reconciliation-candidate counting and database pool shutdown.
- Added actual-process tests for migration and recovery failures and repeated restarts.

## Phase 5 reconciliation

- Added a typed venue boundary and durable unresolved reconciliation outcomes.
- Added simulated-venue tests for late fills, duplicate reports, concurrency, restart and database failure.

## Phase 6

- Added a deterministic virtual-time exchange simulator using the C++ matching engine.
- Added configurable liquidity, volatility, impact, fees, slippage and fault scenarios.
- Added an OMS report bridge and opt-in PostgreSQL integration test.
