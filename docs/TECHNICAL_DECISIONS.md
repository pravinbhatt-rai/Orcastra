# Technical Decisions

## Phase 0 decisions

1. Rust for execution services, C++20/23 for matching core, Python for analytics, and TypeScript/Next.js for dashboard.
2. Start with modular boundaries and an in-process event dispatcher. Add distributed infrastructure only for a measured or operational requirement.
3. Use integer ticks/lots with instrument scale metadata in financial contracts; do not use binary floating point for core financial state.
4. Make simulation, replay, paper, and live modes explicit. Live trading remains disabled until separately configured and authorized.
5. Use PostgreSQL for transactional persistence when introduced. Schema and retention details remain open.
6. Keep the C++ core behind a narrow boundary. FFI versus local IPC remains undecided pending implementation and measurement.
7. Version event schemas from their first persisted or cross-process use and define compatibility rules before external consumers depend on them.

## Open decisions

- Rust workspace and C++ build layout.
- Event serialization and schema compatibility strategy.
- Durable event log/retention, if required.
- API transport and authentication.
- Instrument identifier and venue capability model.
- Paper-trading definition and controls.

## Phase 1 decisions

- Use a Cargo workspace with `qe-core` and `qe-service`; keep market, order, risk, and venue modules absent until their behavior is implemented.
- Use Axum/Tokio for the foundation API and Serde/JSON for the initial event envelope.
- Use a standalone CMake C++20 foundation target and dependency-free test/benchmark executables; no matching algorithm is included.
- Use `uv` with a committed lockfile and local `.venv`; analytics dependencies remain empty, with pytest in the development extra.
- Use Next.js App Router, TypeScript, and npm lockfile. Service state comes from the configured API health endpoint; the page does not fabricate operational data.
- Run only PostgreSQL locally in Compose. Rust configuration validates its URL but does not yet establish a database connection.
- Keep live mode out of service configuration. Accepted foundation modes are simulation, replay, and paper.

## Phase 3 decisions

- Use ordered B-tree maps for sparse price levels and absolute-quantity updates.
- Invalidate on sequence gaps and require a fresh snapshot before exposing state.
- Keep exact integer levels and use floating point for derived metrics. Quote-event OFI follows the documented aggregated observation assumptions.
- Keep reconstruction in a separate Rust library with a JSON-lines adapter for local use.

## Phase 4 decisions

- Use a single-writer C++20 engine per instrument with integer ticks and lots.
- Use ordered maps, FIFO lists and an order-ID index. Preserve accepted IDs for engine lifetime.
- Execute at maker price. Cancel the aggressor remainder on self-trade. Preflight FOK against the same priority and self-trade rules.
- Keep timestamps informational and assign deterministic acceptance sequences.

## Phase 5 decisions

- Serialize order mutations with PostgreSQL row locks and commit history, receipts, fill identity and snapshots together.
- Scope fill identity by venue and instrument. Preserve original submit requests for idempotency.
- Rebuild derived snapshots from immutable history on startup. Keep uncertain external states for reconciliation.

## Startup recovery

The service replays OMS history and counts nonterminal orders before binding. It closes the database pool after HTTP shutdown. The count is a startup snapshot and does not resolve venue state.

## Venue reconciliation

Use stable client IDs for query-only reconciliation. Persist unresolved outcomes and record late fills as additional history. Coordinate concurrent workers with PostgreSQL transaction locks.
