# Changelog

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
