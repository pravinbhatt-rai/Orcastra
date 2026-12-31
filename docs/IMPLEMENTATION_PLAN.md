# Implementation Plan

## Phase 0 — Repository audit and architecture establishment

**Status: VERIFIED.** The audit, component classification, target architecture, module boundaries, event contracts, and command availability are recorded in the Phase 0 documentation. The acceptance criteria were verified before Phase 1 changes; no prior application implementation existed to test.

## Phase 1 — Project foundation and core infrastructure

**Status: VERIFIED.** Establish workspace/build conventions, typed foundational values and event envelope, configuration and health service, Python analytics packages, frontend status view, PostgreSQL local service and migration ledger, and CI checks. Do not implement matching, exchange connectivity, execution algorithms, or live trading in this phase.

## Phase 2 — Market data gateway and normalization

**Status: VERIFIED.** Implement the provider interface, Binance Spot public streams and snapshots, exact normalization, recovery, event publishing, metrics and controlled tests. Order book reconstruction remains outside this phase.

## Phase 3 — Order book reconstruction

**Status: VERIFIED.** Implement per-venue/instrument L2 reconstruction, integrity checks, freshness, quote and depth metrics, quote-event OFI, and reproducible benchmarks. See [Order book](ORDER_BOOK.md). Matching and trading were outside Phase 3 scope.

## Phase 4 — Price-time matching

**Status: VERIFIED.** The C++20 single-instrument simulated matching core supports market and limit orders, GTC/IOC/FOK, cancellation and self-trade prevention. See [Matching engine](MATCHING_ENGINE.md). Live routing remains disabled.

## Phase 5 — Order management

**Status: IN_PROGRESS.** The lifecycle, PostgreSQL event store, recovery and local HTTP handlers are implemented and tested. Authenticated HTTP access remains incomplete. See [Order management](ORDER_MANAGEMENT.md).

For every phase, verify the preceding phase against its acceptance criteria, fix regressions, implement only current scope, run applicable checks, and update the matrix and verification report. Document future dependencies without presenting them as implemented.
