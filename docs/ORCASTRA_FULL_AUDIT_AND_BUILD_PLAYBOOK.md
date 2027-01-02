# Orcastra — Full Repository Audit & Build Playbook

**Repository:** [pravinbhatt-rai/Orcastra](https://github.com/pravinbhatt-rai/Orcastra)  
**Branch audited:** `main`  
**Audit snapshot:** 2 January 2027 (Asia/Kolkata)  
**Latest audited commit:** [`cfb2fde13202a12cca17d344a0d46f088bc49a98`](https://github.com/pravinbhatt-rai/Orcastra/commit/cfb2fde13202a12cca17d344a0d46f088bc49a98) — `recent commit`  
**Parent:** `cd30aaefbb50e8e85d224fbac6df68f02969e30b`  
**Commit size:** 22 files changed, +2,250 / -37.

> This is a source-tree and GitHub Actions audit based on the public `main` branch at the commit above. It is not a local build performed on your Mac, a penetration test, a hosted Supabase test, or a complete review of every line of every source file. The repository was inspected read-only for this report. No repository files were changed, no commit was pushed, no `.env` file was opened, and no real exchange credentials or live trading operations were used.

---

## 1. Executive summary

Orcastra has moved materially beyond the earlier simulator-only state. The latest commit adds a new `qe-paper` crate, a PostgreSQL-backed paper execution journal, an OMS executor abstraction, market-data-to-order-book-to-simulator wiring, and service startup integration. Do **not** ask a coding agent to rebuild those components from scratch.

The repository is **not yet release-verified**. The latest GitHub Actions run failed in Rust Clippy, which prevented the Rust test and PostgreSQL integration-test steps from running. The new `qe-paper` crate has no dedicated tests visible in its source file or repository subtree. Several core documents still describe the pre-`qe-paper` implementation and now contradict the source tree. The frontend builds successfully but is still a small status/authentication screen with most navigation disabled, rather than a functional quant terminal.

### Current priority order

| Priority | Work | Why it matters | Gate |
|---|---|---|---|
| P0 | Fix Clippy and rerun the complete Rust suite | Latest `main` CI is red; Rust tests were skipped | CI green |
| P0 | Add dedicated paper-runtime and crash-recovery tests | The newest execution path is large and safety-critical, but has no dedicated test module visible | Paper integration tests pass repeatedly |
| P0 | Independently verify paper execution and recovery semantics | A durable journal is present, but its crash boundaries, ordering, and lifecycle need evidence | Paper mode verified locally |
| P1 | Correct stale documentation | README and several docs still claim paper mode is disabled and no journal/HTTP route exists | Docs match source and tests |
| P1 | Upgrade frontend into a real, data-backed dashboard | Current nav items are disabled; no order/research/strategy pages are implemented | UI flows work against real APIs |
| P1 | Complete deterministic risk controls | Required before trusting any strategy or agent-initiated order path | Risk tests and fail-closed proof |
| P2 | Build Project 01 — Quant Research OS | Reproducible datasets, backtests, experiments, and reports | Research validation passes |
| P2 | Build Project 03 — Quant Agentic OS | Controlled agent workflows over research and execution tooling | Tool governance and evals pass |
| P2 | Add observability, capacity tests, and operational runbooks | Per-event PostgreSQL journaling and market-data workloads need measurable limits | Soak/load test evidence |

**Important:** “Implemented” is not the same as “Verified.” Keep those statuses separate. Paper mode must remain fail-closed when market data, journal recovery, OMS, risk, or runtime health is unavailable. Do not enable live venue order submission as part of these tasks.

## 2. Repository snapshot

### 2.1 Main technology layout

| Area | Current repository location | Audited state |
|---|---|---|
| Rust workspace | `Cargo.toml`, `crates/` | `qe-core`, `qe-service`, `qe-market-data`, `qe-order-book`, `qe-oms`, `qe-exchange-sim`, new `qe-paper` |
| C++ matching engine | `cpp/` | C++20 matching library, CMake tests, property/integration tests, benchmarks |
| Python | `pyproject.toml`, `python/`, `uv.lock` | `qe_analytics` package scaffolding for replay analysis/reporting; currently thin |
| Frontend | `frontend/` | Next.js 16.5.3, React 19.3.1, TypeScript, Supabase JS |
| Database | `db/migrations/`, `docker-compose.yml` | PostgreSQL migrations 0001–0005 and local Compose service |
| CI | `.github/workflows/ci.yml` | Rust, C++, Python, frontend, Compose jobs |
| Documentation | `docs/` | Broad coverage exists, but current-state docs lag the latest paper commit |

### 2.2 Existing components to preserve and reuse

- **Market data:** Binance Spot public adapter, exact normalization, instrument rules, reconnect/snapshot recovery, bounded channel publishing, and metrics in `crates/qe-market-data/`.
- **Order book:** aggregated L2 reconstruction, sequence/integrity/freshness checks, quote and flow metrics in `crates/qe-order-book/`.
- **Matching:** deterministic C++ price-time engine in `cpp/`, called by `qe-exchange-sim` through its native bridge.
- **OMS:** PostgreSQL-backed lifecycle, history, idempotency, ownership-aware authenticated HTTP routes, and recovery in `crates/qe-oms/`.
- **Simulator:** deterministic Rust library, virtual-time commands, seeded behavior, fees/slippage reports, and OMS report bridge in `crates/qe-exchange-sim/`.
- **Paper runtime:** new `crates/qe-paper/` worker orchestration, durable journal/replay path, public Binance depth integration, executor routing, and readiness logic.
- **Auth/database boundary:** Supabase Auth token verification and separate migration/runtime database roles. Preserve the rule that browser code never receives database URLs, service-role keys, or exchange secrets.

### 2.3 Latest commit — what changed

Commit `cfb2fde` introduced 22 changed files. The meaningful additions are:

1. New `qe-paper` crate with `PaperRuntime`, `PaperHandle`, `OrderExecutor` implementation, feed supervisor, event consumer, book freshness checks, simulator input journaling, replay, and report delivery.
2. New OMS journal code in `crates/qe-oms/src/paper.rs` and new migration `db/migrations/0005_paper_execution.sql` for run state, user-owner mapping, order mapping, operation log, and persisted simulator reports.
3. New authenticated OMS executor-aware routes so HTTP order submission/cancellation can be directed through the paper executor.
4. `qe-service` startup now discovers Binance Spot instrument rules, starts the paper runtime when configured for paper mode, waits for paper readiness before opening the listener, and shuts down the runtime after the HTTP server exits.
5. Simulator and instrument types gained serialization support. `Engine` in `crates/qe-exchange-sim/src/matching.rs` gained `unsafe impl Send` with a comment describing serialized access.
6. Development and test configs now include a `[paper]` section.

The implementation is substantial, but a commit diff is not proof that these flows work under crashes, race conditions, or sustained load. Those are the next tests.

## 3. CI and verification audit

### 3.1 Latest workflow result

GitHub Actions run: [CI for `cfb2fde`](https://github.com/pravinbhatt-rai/Orcastra/actions/runs/53257366873)  
Run ID: `53257366873`  
Rust job: [failed Rust job](https://github.com/pravinbhatt-rai/Orcastra/actions/runs/53257366873/job/164928239564)

| CI job / step | Result | What it means |
|---|---|---|
| Rust `cargo fmt --all -- --check` | PASS | Formatting check passed |
| Rust `cargo clippy --workspace --all-targets --all-features -- -D warnings` | **FAIL** | One lint is promoted to an error |
| Rust `cargo test --workspace` | SKIPPED | Not run because Clippy failed first |
| PostgreSQL OMS integration tests | SKIPPED | Not run because Clippy failed first |
| CMake configure/build + CTest | PASS | C++ CI job passed |
| Python `uv sync` + pytest | PASS | Python CI job passed |
| Frontend `npm ci`, lint, build | PASS | Frontend CI job passed |
| `docker compose config --quiet` | PASS | Compose syntax validation passed |

### 3.2 Exact current Clippy failure

File: `crates/qe-service/src/lib.rs`, around line 69. Current expression:

```rust
.executor
.as_ref()
.map_or(true, |executor| executor.is_ready())
```

Clippy lint: `clippy::unnecessary_map_or`, promoted by `-D warnings`.

Suggested correction from the actual CI diagnostic:

```rust
.executor
.as_ref()
.is_none_or(|executor| executor.is_ready())
```

Make the narrow correction, run formatting, Clippy, and then all skipped tests. Do not suppress the lint or weaken the CI command.

### 3.3 Tests that are still required

A static scan of `crates/qe-paper/src/lib.rs` found no `#[cfg(test)]`, `#[test]`, `#[tokio::test]`, or `mod tests` declarations. The visible `qe-paper` subtree contains `Cargo.toml` and `src/lib.rs`, with no dedicated integration-test directory. Existing simulator and OMS tests are useful, but they do not replace tests for the new orchestration layer.

Add tests for at least:

- Startup with valid config, empty journal, fresh snapshot, and successful readiness.
- Startup timeout with no snapshot, stale snapshot, or invalid book.
- Feed disconnect, reconnect, sequence gap, and requested resnapshot.
- Exact mapping from an aggregated L2 quote to simulator market state, including tick/lot units and quantity bounds.
- HTTP submit/cancel routing through the executor, authenticated owner isolation, and unsupported amendments.
- Duplicate idempotency key with identical payload; conflicting payload with the same key.
- Journal crash points: after operation append, after simulator mutation, after report persistence, after partial OMS report delivery, and after delivery marker update.
- Restart replays completed history without duplicated fills, balances, or state transitions.
- An incomplete journal tail is recovered only when deterministic replay proves it safe; corruption or divergence fails closed.
- Simultaneous runtime startup is prevented by the advisory lock.
- Worker failure immediately makes readiness false and rejects execution.
- Graceful shutdown joins workers and releases the runtime guard; startup failures after runtime creation also clean up deterministically.
- Sustained depth-event traffic, channel backpressure, PostgreSQL write latency, journal growth, and bounded memory.

Use disposable local PostgreSQL for database integration tests. Hosted Supabase tests remain separately gated until a dedicated development/test project and test users are explicitly authorized.

## 4. High-value code-review findings and design risks

These are areas for the coding agent to verify with tests, not claims that a defect has already been proven.

### 4.1 Paper journal throughput and retention

The paper runtime records market-data operations in PostgreSQL, including depth events. This creates a strong recovery trail, but also makes per-event persistence, report persistence, indexes, and retention operational concerns. Measure event rate, write latency, WAL growth, table growth, replay duration, and queue lag. Define a bounded retention/archive policy, snapshot/checkpoint strategy, or partitioning plan before long-running operation. Do not remove durable inputs merely to improve throughput.

### 4.2 Run lifecycle and operator recovery

`qe_paper_runs` currently records `active` and `diverged` states and enforces one active/diverged run. The runtime shutdown path releases the advisory lock but must be reviewed alongside persisted run-state semantics. Specify how a stopped-but-resumable run differs from an intentionally closed run, how an operator starts a clean new run, how divergence is inspected, and how a run is archived. Do not silently discard or overwrite a prior run.

### 4.3 C++ FFI thread-safety contract

`Engine` contains a raw native pointer and now has `unsafe impl Send`. Validate the full ownership and access model: no concurrent native calls, no use-after-free, no cross-thread destruction hazards, no reentrancy, and no references outliving the engine. Put a precise `// SAFETY:` argument next to the unsafe implementation and add stress tests. If serialization is not guaranteed by the type/API, redesign the owner/actor boundary rather than relying on a comment.

### 4.4 Startup and shutdown cleanup

The service starts `PaperRuntime` before binding the HTTP listener. Test failures that happen after runtime startup (including bind failure) and ensure all tasks stop and join, the advisory-lock connection closes, and readiness cannot remain visible as healthy. Avoid detached workers on all return paths. Make shutdown idempotent or otherwise prove it cannot be invoked twice incorrectly.

### 4.5 Data semantics and simulation realism

The runtime uses one configured symbol and Binance Spot. Public aggregated L2 does not reveal individual queue position or distinguish all cancels from executions. The simulator's best-quote/quantity model is an approximation, not an exchange-grade queue simulator. Make these assumptions visible in UI, reports, and docs. Never represent paper fills as real fills. Do not derive historical L2 from OHLCV candles.

### 4.6 Auth and local development

`qe-service/src/main.rs` initializes Supabase Auth before the listener; local modes therefore still require valid Supabase Auth environment configuration. Preserve secure token verification. Use mocked Auth in tests and document a safe local developer setup; do not add an unauthenticated production fallback to make local startup easier.

### 4.7 Missing capabilities after paper integration

The docs and prior implementation plan identify risk management, execution algorithms/smart routing, historical replay analytics, full monitoring, long-duration load tests, real venue reconciliation adapter, and live Supabase verification as open or incomplete. Re-audit the exact current source before marking any of these implemented.

## 5. Documentation debt

The new `qe-paper` source makes multiple current-state statements stale:

- `README.md` still says trading execution is unimplemented and that `QE_MODE=paper` is rejected because there is no durable journal or HTTP path.
- `docs/IMPLEMENTATION_STATUS.md` current status is dated 2026-12-31 and says there is no durable simulator journal or HTTP routing.
- `docs/EXCHANGE_SIMULATOR.md` still says the service does not automatically start the simulator, and that callers must replay in-memory state.
- `docs/KNOWN_LIMITATIONS.md` still says the paper runtime and durable orchestration are not implemented.
- `docs/SECURITY_REVIEW.md` still says paper mode fails closed because orchestration is not implemented.
- `docs/CHANGELOG.md` has no entry for the 2027-01-02 paper integration commit.
- `docs/VERIFICATION_REPORT.md` is explicitly a historical report; add a new dated section rather than rewriting old historical evidence as if it were current.

Keep the historical verification snapshots, but add a clearly labeled current snapshot and mark each old table as historical where needed. Make every statement match source plus executed test evidence.

## 6. Required execution order

Use these gates; do not start the next major project while its dependencies are red.

1. **Gate A — CI repair:** fix Clippy and run all Rust tests, including ignored PostgreSQL tests against a fresh disposable database.
2. **Gate B — Paper runtime verification:** add dedicated tests and prove journal replay, idempotency, readiness, ownership, feed recovery, shutdown, and crash recovery.
3. **Gate C — Documentation and operating model:** reconcile current status, run lifecycle, risk assumptions, limitations, local setup, and troubleshooting.
4. **Gate D — Risk engine:** implement deterministic risk controls and fail-closed order admission before strategy execution.
5. **Gate E — Research OS:** build data catalog, reproducible datasets, event-driven backtests, experiment tracking, and reports.
6. **Gate F — Execution algorithms:** only after risk and simulator are verified; implement TWAP/VWAP/POV and a paper-only smart-routing abstraction, all behind deterministic risk gates.
7. **Gate G — Frontend:** build the functional terminal against actual API responses. UI may be developed in parallel only for API-backed pages and truthful empty states.
8. **Gate H — Agentic OS:** build agent workflows over approved research tools first; keep execution tools read-only by default and paper order actions approval-gated.
9. **Gate I — End-to-end verification:** run the whole stack, failure scenarios, load tests, accessibility checks, and final independent audit.

---

# 7. Prompts for Codex / Copilot / coding agent

Copy one prompt at a time. Run them in the repository root unless a prompt says otherwise. The first two prompts repair and verify the work already added by the latest commit. The later project prompts assume the earlier gates passed.

## Global instructions to prepend to every prompt

```text
You are working directly in the existing Orcastra repository. Inspect the real repository state and latest git commit before making changes. Do not trust old progress reports without checking source and tests.

Execution rules:
1. IMPLEMENT the requested work; do not stop after writing a plan. Make reasonable engineering decisions without asking me questions unless a genuinely blocking secret or external authorization is required.
2. Preserve the existing Rust/C++/Python/Next.js architecture and reuse existing modules. Do not create duplicate engines, duplicate OMS systems, duplicate market-data adapters, or parallel auth systems.
3. Work in small logical steps, run relevant tests after each, and keep a task checklist and docs/IMPLEMENTATION_STATUS.md current.
4. Status vocabulary: NOT_STARTED, IN_PROGRESS, IMPLEMENTED, VERIFIED, BLOCKED. IMPLEMENTED never means VERIFIED. Mark VERIFIED only when the exact test or runtime evidence exists.
5. Never fake data, mock successful production behavior, weaken assertions, skip failing tests, or suppress lints merely to make CI green. Test doubles are allowed only in explicit isolated tests.
6. Do not read, print, copy, or commit .env or any secret. Use .env.example as a template only. Never expose Supabase database URLs, service-role keys, LLM keys, or exchange credentials to the browser or logs.
7. No live trading. Do not add real exchange order submission, live API keys, withdrawals, or unattended execution. Market data may use public unauthenticated endpoints. Order execution remains local deterministic simulation/paper only.
8. Preserve integer/fixed-point prices and quantities. Avoid float arithmetic in order validation, matching, balances, fees, and risk limits. Document any analytical floating-point calculations separately.
9. Every order path must remain authenticated, ownership-scoped, idempotent, auditable, and fail-closed. AI agents may never bypass deterministic backend risk controls.
10. On macOS use the project's uv environment for Python: uv sync --extra dev and uv run ... . Do not install project packages into externally managed Homebrew Python.
11. Read frontend/AGENTS.md and the installed Next.js guides under frontend/node_modules/next/dist/docs/ before modifying frontend code. Follow the installed version's actual APIs.
12. Do not advance to a dependent phase while a prerequisite is failing. Do not label the whole project production-ready based on compilation alone.
13. Update README.md, docs/IMPLEMENTATION_STATUS.md, docs/KNOWN_LIMITATIONS.md, docs/SECURITY_REVIEW.md, docs/CHANGELOG.md and docs/VERIFICATION_REPORT.md whenever scope affects them. Preserve historical evidence.
14. At the end report: files changed, implementation details, exact commands run, pass/fail counts, unrun tests and why, security considerations, remaining blockers, and the next gate. Include exact command output summaries; never invent success.
```

## Prompt A — Repair latest CI and independently verify the new paper integration

**Run first. This is the immediate P0 prompt.**

```text
GLOBAL INSTRUCTIONS APPLY.

Task: Repair and fully verify the latest paper-execution integration in Orcastra. Start by checking git status, current branch, latest commit, and the exact CI failure. The audited starting point was commit cfb2fde13202a12cca17d344a0d46f088bc49a98, but use the actual checkout rather than assuming it is unchanged.

A. Fix the known CI failure
- Inspect crates/qe-service/src/lib.rs around the readiness check.
- CI currently fails on clippy::unnecessary_map_or at the Option::map_or(true, ...) expression.
- Use Option::is_none_or(...) if compatible with the repository's Rust toolchain, or use an equally clear lint-clean equivalent.
- Do not add #[allow] or weaken -D warnings.

B. Re-verify source-level paper integration
Review, do not blindly rewrite:
- crates/qe-paper/src/lib.rs
- crates/qe-oms/src/paper.rs and store.rs
- crates/qe-oms/src/http.rs
- crates/qe-service/src/main.rs, config.rs and lib.rs
- crates/qe-exchange-sim/src/lib.rs and matching.rs
- db/migrations/0005_paper_execution.sql
- relevant Binance and order-book code.

C. Add a real test suite for qe-paper and the new paper OMS methods
Use deterministic fixtures and a controllable fake ExchangeMarketDataAdapter. Keep integration tests with PostgreSQL under the repository's established opt-in/disposable-database convention. Cover:
1. valid startup and readiness only after a valid, fresh, synchronized two-sided snapshot;
2. startup timeout and not-ready state with missing/stale/crossed/invalid book;
3. snapshot + incremental sequence application and forced resnapshot on gap;
4. event normalization and conversion to the simulator's exact instrument units;
5. submit, partial fill, full fill, cancel, reject/error behavior and report ordering;
6. authenticated user isolation and mapping uniqueness across users;
7. identical idempotent replay versus conflicting idempotency payload;
8. journal interruption after append, after simulation, after report persistence, during OMS report delivery, and before/after delivered marker update;
9. restarting the service replays journal and OMS history without duplicate fills or event transitions;
10. corrupted, discontinuous, incomplete non-tail, config-mismatched, and diverged journals fail closed;
11. simultaneous runtime attempts fail safely under the DB advisory lock;
12. worker exits/errors make readiness false and new orders fail with an unavailable response;
13. graceful shutdown and all post-runtime-startup error paths, including listener bind failure, stop and join tasks and release the DB advisory lock;
14. no unsupported order operation silently succeeds (amendment must remain explicitly unsupported unless fully implemented).

D. Review safety-sensitive implementation details
- Audit the unsafe impl Send for the C++ Engine. Provide a precise SAFETY comment based on actual C++ ownership and concurrency semantics. Add tests that exercise the engine through the Tokio paper runtime under serialized access. If the safety argument cannot be proven, replace this design with a single-owner actor/thread boundary.
- Review journal sequence allocation, unique constraints, run lock lifetime, JSON compatibility/versioning, transaction boundaries, and idempotency.
- Ensure a replay mismatch marks the run diverged and disables execution. Never infer a rejected order from an uncertain execution result.
- Audit the `active` run lifecycle. Define safe resume, intentional close, clean new-run creation, and diverged-run operator recovery. Do not delete or overwrite history.
- Add timeouts and bounded work where a worker could otherwise hang indefinitely.

E. Performance / retention
- Measure the current design that persists depth-event operations. Add a reproducible benchmark or integration load test for events/sec, p50/p95/p99 processing latency, DB insert latency, channel lag/backpressure, memory, replay duration, and table growth over a representative run.
- Do not make unsupported performance claims. Add a bounded retention/archive/partition/checkpoint design proposal backed by measurements. Preserve the ability to recover from an auditable durable history.

F. Run all checks
At minimum:
- cargo fmt --all -- --check
- cargo clippy --workspace --all-targets --all-features -- -D warnings
- cargo test --workspace
- the existing ignored PostgreSQL tests using a fresh disposable local database and QE_OMS_TEST_DATABASE_URL
- cargo test -p qe-paper (including all new tests)
- CMake Release configure/build and CTest
- uv sync --extra dev && uv run pytest
- cd frontend && npm ci && npm run lint && npm run build
- docker compose config --quiet

Do not run against production or hosted Supabase. Do not inspect .env. If Docker is unavailable, report exactly which DB tests could not run and add CI coverage so they run in GitHub Actions.

G. Documentation
Update the current implementation status and known limitations to reflect the new paper runtime, but use IMPLEMENTED until tests pass and VERIFIED only after the test evidence exists. Correct stale statements in README and the simulator/security docs. Add a dated changelog entry and verification report section.

Acceptance gate:
- latest CI-equivalent commands all pass;
- dedicated qe-paper tests exist and pass;
- crash/restart behavior is proven with disposable PostgreSQL;
- runtime never accepts orders unless healthy and the book is fresh;
- no duplicated OMS fills after restart;
- unsafe FFI thread-safety contract is justified;
- docs match actual code and test evidence.

Finish with a clear VERIFIED / IN_PROGRESS / BLOCKED decision for the paper integration. Do not start the risk-engine phase in this prompt.
```

## Prompt B — Build the deterministic risk engine (next backend gate)

```text
GLOBAL INSTRUCTIONS APPLY.

Task: Implement Orcastra's deterministic Risk Engine. First verify the exact state of the repository and confirm Prompt A's CI and paper-runtime gates are green. If not, repair only the prerequisite blockers and stop before claiming risk verification.

Architecture:
- Add a clearly owned Rust module/crate for risk decisions; reuse existing SubmitOrder, OMS, account/user ownership, instrument rules, and paper runtime contracts.
- Risk decisions must be deterministic, reproducible, versioned, auditable, and independent of any LLM.
- Represent price, quantity, notional, limits, fees and balances in exact integer/fixed-point units. Make scale and rounding explicit.
- Support configurable per-order max quantity/notional, max open orders, max gross/net exposure, max position, price collars, allowed instruments, trading-session policy where applicable, stale-data rejection, duplicate idempotency rejection, and account-level kill switch.
- Define a pre-trade check and post-trade state update; all fills/cancels/rejects must update exposures consistently and idempotently.
- Add global and per-user kill switches, default deny for unknown instruments/accounts, and conservative behavior on stale/missing prices or unavailable state.
- Provide a versioned RiskPolicy model and a structured RiskDecision { approved, reason_code, policy_version, evaluated_at, metrics/evidence }.
- Persist risk decisions and policy versions in PostgreSQL; make audit history append-only through the service role and restrict user visibility by authenticated ownership.
- The only order path into paper execution must pass through the deterministic risk gate. Enforce this in backend composition, not merely in frontend controls.
- Risk rejection must be visible in OMS order history/audit without pretending an exchange accepted the order.
- Never allow a strategy, agent, admin UI, or alternate HTTP route to bypass the gate.

Tests:
- unit tests for each limit and exact integer boundary;
- property tests for no approved order exceeds a policy;
- concurrent orders cannot collectively exceed account limits;
- retry/idempotency does not double-reserve or double-release exposure;
- partial fills, cancels, rejections, and restart rebuild exposure accurately;
- stale market data, missing marks, DB failures, and risk-worker failure fail closed;
- kill switch rejects all new risk-increasing orders, while safe cancel behavior is explicitly tested;
- user/tenant isolation and migration/RLS grants;
- replay risk decisions deterministically from the same event history.

Do not implement live trading. Add /risk or equivalent API endpoints only if they return real policy and exposure data. Update docs/SECURITY_REVIEW.md, API_SPECIFICATION.md, DATABASE_DESIGN.md, TESTING_STRATEGY.md, KNOWN_LIMITATIONS.md, IMPLEMENTATION_STATUS.md and VERIFICATION_REPORT.md.

Acceptance: every paper order is evaluated by risk, every decision is auditable, boundary/concurrency/restart tests pass, and fail-closed behavior is demonstrated with tests. Mark the risk engine VERIFIED only after a full CI run.
```

## Prompt C — Execution algorithms and smart routing (paper-only)

```text
GLOBAL INSTRUCTIONS APPLY.

Task: Implement the next execution layer only after the deterministic risk engine is VERIFIED and the paper runtime is VERIFIED. Reuse existing OMS, qe-paper, qe-exchange-sim, market data, order book and risk APIs.

Implement a modular Execution Management System with:
- strategy interface for parent orders and child-order lifecycle;
- TWAP with deterministic scheduling and bounded participation;
- VWAP only when a valid volume profile/dataset is available; no fabricated volume curve;
- POV with explicit participation cap and current traded-volume source;
- basic limit slicing and passive/aggressive policy, all deterministic and configurable;
- cancellation/replacement policy with idempotent child IDs and parent-child linkage;
- simulated smart order routing abstraction for multiple configured paper venues/providers only when actual market-data and simulator adapters exist. Do not invent venues or route live orders.
- explicit scheduler clock and deterministic replay support.

Controls:
- Every child order must pass through Risk Engine.
- Enforce max child size, max participation, max spread, price collars, stale-book rejection, max outstanding children, and kill switch.
- Stop and explain when data is missing or a market is stale.
- Make algorithm state recoverable after restart; use durable parent/child state and idempotency.
- Execution plans must record config/version, parent order, child schedule, fills, cancellations, slippage, fees, and termination reason.
- No strategy should promise or imply guaranteed execution or profit.

Tests:
- deterministic virtual-clock schedules;
- exact TWAP child quantity conservation including remainder handling;
- VWAP rejects missing/invalid volume profile;
- POV cannot exceed participation cap;
- partial fills/cancel races and restart recovery;
- risk gate cannot be bypassed;
- simulation outcomes reproduce with the same inputs/config/seed;
- no lookahead in any schedule inputs.

Expose only real API capabilities and wire pages in the frontend after API contract tests exist. Add docs/EXECUTION_ALGORITHMS.md, update API and status documents. Keep all routing paper-only and no real exchange order placement.
```

## Prompt D — Frontend redesign: polished institutional quant terminal

**Goal:** Make the frontend look and feel like a professional quant trading/research workstation while keeping it truthful, responsive, accessible, and connected to real backend data.

```text
GLOBAL INSTRUCTIONS APPLY.

Task: Redesign and implement the Orcastra frontend into a professional institutional quant terminal. Current frontend is only a single service-status/authentication page: `frontend/src/app/page.tsx`; the Overview nav is active but Orders, Market data, Risk and Replay are disabled. It has a narrow single-column card layout. Preserve working Supabase sign-in and service health behavior, but replace the foundation-only presentation with a coherent application shell and actual usable pages.

Before coding:
- Read frontend/AGENTS.md.
- Read the installed Next.js docs under frontend/node_modules/next/dist/docs/ for App Router, data fetching, navigation, forms, client/server boundaries, metadata, and caching.
- Inspect existing API routes and docs/API_SPECIFICATION.md. Do not invent endpoints. If an endpoint is missing, implement it in qe-service with tests or show an honest unavailable/empty state.
- Inspect package dependencies before adding anything. Prefer existing capabilities; justify every new dependency.

Visual direction:
- Premium dark trading workstation: deep graphite/navy surfaces, restrained teal/green for healthy/positive states, amber for warning, red only for errors/negative states; high-contrast accessible text.
- Clear typographic hierarchy, consistent 4/8px spacing scale, thin separators, subtle borders, crisp data tables, tabular numerals, aligned columns, compact but not cramped cards.
- Sidebar with brand, grouped navigation and active route indicators; header with environment/mode, selected instrument, API/readiness state, account/session menu, and command/search entry.
- Main content should be wider and use a responsive grid; avoid a giant empty center, excessive rounded cards, flashy gradients, fake glowing charts, or decorative metrics with no purpose.
- Use useful empty/loading/error/skeleton states, clear timestamps, and source labels for live/public/delayed/replayed/simulated data.
- Responsive on desktop, laptop, tablet and mobile. No horizontal overflow at 360px. Use keyboard focus states and semantic landmarks.

Navigation (only enable routes backed by real pages):
1. Overview
2. Markets
3. Order Book
4. Orders
5. Risk & Exposure
6. Strategies / Execution
7. Replay & Backtests
8. Research
9. Agent Workflows (only after Project 03 exists)
10. Runs / Reports
11. Settings
If a module is not implemented, show it as Coming soon/Not connected with a truthful status; do not make a dead link look functional.

Dashboard content:
- Top environment badge from backend config/status (SIMULATION / REPLAY / PAPER). Never hardcode PAPER as active if the backend is in simulation or unavailable.
- Real service health and readiness from `/health` and `/ready`; distinguish liveness from readiness.
- Market data status, source, selected symbol, last event time, book freshness and connection status only if actual API/telemetry provides them.
- Orders table backed by authenticated API. Include status, side, size, limit price, filled qty, remaining qty, created/updated times, and actions permitted by the API.
- Risk panel backed by risk policy/exposure APIs after they exist. Do not display invented buying power, P&L, position, Sharpe, fills or account balance.
- Market/order-book view must show exact price/quantity scale, source timestamp, depth freshness and L2 limitations.
- Replay/research views should show actual dataset/run metadata and honest empty states until Project 01 is implemented.

API/auth integration:
- Create a typed frontend API client in frontend/src/lib that obtains the current Supabase access token via the official client, attaches `Authorization: Bearer <access_token>` to protected requests, handles token refresh via Supabase, and centralizes API base URL/timeouts/error normalization.
- Handle 401, 403, 409, 422, 429 and 503 distinctly; do not automatically retry non-idempotent order submissions.
- Keep public health/readiness calls unauthenticated only as designed by the backend.
- Never put DB URLs, service-role keys, exchange keys, or LLM keys in NEXT_PUBLIC variables.
- Validate every form client-side for usability, but trust only backend validation.
- Use request cancellation and avoid stale race updates; use polling/WebSocket/SSE only if the backend actually exposes it.

Implementation:
- Use App Router pages/layouts and reusable components; no giant monolithic page or stylesheet.
- Build a consistent design token system and reusable components: AppShell, Sidebar, Topbar, StatusIndicator, MetricTile (only for real values), DataTable, EmptyState, ErrorState, TimeAgo, ModeBadge, ConfirmAction, Toast/notice, responsive filter toolbar.
- Use charts only when backed by actual time-series APIs and label timeframe/source; otherwise leave a purposeful empty state.
- Add tests for API client auth headers, 401/503 behavior, loading/error/empty states, critical navigation, order form validation, and responsive layout. Add Playwright smoke coverage if suitable; do not make tests depend on live Supabase credentials.
- Do not alter auth security to make the UI easier.

Run:
- cd frontend && npm ci
- npm run lint
- npm run build
- existing/new component tests
- browser/Playwright smoke tests at desktop and mobile widths if configured
- npm audit --omit=dev (or the repo's chosen audit command) and report vulnerabilities accurately
- run backend API contract tests for all endpoints consumed.

Acceptance:
- frontend still passes CI;
- sign in/out works and protected requests carry the Supabase bearer token;
- every enabled navigation link opens a useful functional page;
- no fabricated financial or market values;
- no secrets in browser bundle;
- accessibility, mobile layout, loading/error states and keyboard navigation checked;
- the design is visually coherent across routes, not just a prettier landing page.

Update frontend docs, README run instructions, API_SPECIFICATION.md and implementation status. Include screenshots or a Playwright visual summary when available; do not claim screenshots were captured if they were not.
```

## Prompt E — Project 01: Quant Research OS

**Purpose:** A reproducible research environment for market data, datasets, features, strategies, backtests, experiment comparison, and research reports. This is a separate logical module within the Orcastra monorepo; keep its boundaries clean so it can later be extracted if needed.

```text
GLOBAL INSTRUCTIONS APPLY.

Project: Project 01 — Quant Research OS.

Before implementation:
- Verify Prompt A's paper/runtime gate and Prompt B's risk-engine gate. Research/backtesting may be prototyped without order submission, but never connect the research engine to a live venue.
- Inspect the current Python package, uv.lock, QE market-data contracts, order-book data types, database schema, frontend routes, and architecture docs.
- The current Python analytics folders are only scaffolding. Build on them rather than creating a duplicate package.

Product goal:
Build a professional quantitative research system that lets a user discover data, validate datasets, define/version strategies, run reproducible event-driven backtests, compare experiments, run walk-forward/holdout evaluation, and export reports. It must make data lineage, assumptions, costs, and limitations visible.

Architecture:
1. Research domain package in `python/src/qe_analytics/` with explicit subpackages for datasets, validation, features, strategies, backtesting, metrics, experiments, optimization and reporting.
2. Use Python 3.11+ with `uv` and typed, tested functions. Select dependencies only after inspecting existing locks; keep a minimal reproducible lockfile.
3. Use Parquet/Arrow for columnar historical datasets and a metadata catalog in PostgreSQL. Store raw/normalized source data immutably. Do not dump all data into Postgres rows.
4. Research calculations run in a worker/CLI initially. Expose jobs/results through existing `qe-service` auth/API contracts or a clearly documented worker interface. Avoid adding a second authentication authority or duplicate web backend without a compelling reason.
5. Connect the Next.js Research workspace only to real API contracts.
6. Every dataset, feature set, strategy, parameter set, code version and run receives an immutable ID/version/hash.

Data sources and provenance:
- Start with Binance Spot public market data for BTCUSDT; no API key required for public market data.
- Support candle/trade history only where the source actually provides it. Historical OHLCV is not historical L2.
- Add a recorder for future forward-collected depth/trade streams using the existing normalization contracts. Persist exchange, symbol, event type, exchange timestamp, receive timestamp, sequence IDs, precision metadata, adapter version, and checksums.
- Do not synthesize missing ticks, infer exact queue position from aggregated L2, or derive order-book history from candles.
- Include dataset source, license/terms note, coverage dates, time zone, missing intervals, schema version, instrument metadata, and known limitations.
- Implement validation for duplicate events, ordering, timestamp gaps, impossible prices/quantities, crossed books, schema drift, precision changes and incomplete sessions.

Dataset catalog:
- Create metadata tables/models for Dataset, DatasetVersion, Instrument, DataSource, IngestionJob and ValidationReport.
- Provide listing/filtering by instrument, source, interval, data type and date range.
- Support immutable dataset versions and checksums; never silently overwrite an existing dataset version.
- Add local development sample fixtures that are explicitly synthetic/test fixtures and never confused with real market history.
- Add retention/archive policies and data deletion semantics.

Feature library:
- Implement reusable, typed, deterministic indicators/features: returns, log returns, moving averages, volatility, RSI, ATR, VWAP only when volume semantics are valid, spread, mid-price, imbalance, OFI and order-book features only when source data supports them.
- Specify warm-up periods, null handling, timestamp alignment and feature availability time.
- Prevent lookahead: feature values at time t may only use information available at or before t.
- Add unit tests with hand-calculated small fixtures and property tests for invariants.

Strategy interface:
- Define a versioned Strategy interface with parameters, required data, warm-up requirements, signal generation, and deterministic serialization.
- Include simple baseline strategies for validation (buy/hold benchmark, moving-average crossover, and an example market-neutral or mean-reversion baseline only if assumptions are explicit).
- Strategies emit target positions or intents; they must not call exchanges directly.
- Every emitted intent is hypothetical in a research run. It does not place an OMS order.

Event-driven backtest engine:
- Consume data in timestamp/order sequence and model when information becomes available.
- Separate signal generation, portfolio state, order generation, matching/fill simulation, fees, slippage, latency and accounting.
- Use the existing qe-exchange-sim only through a typed adapter where semantics fit; do not accidentally model OHLC bar fills as L2 execution.
- Define bar fill assumptions explicitly (e.g. next-bar open) and reject ambiguous same-bar execution assumptions that create lookahead.
- Support market/limit order types that the simulator can model. Add transaction costs, maker/taker fees and slippage assumptions with provenance.
- Handle partial fills, rejected orders, missing data, corporate/action events if the asset class needs them, and end-of-run liquidation policy.
- Maintain exact accounting state; use integer/fixed-point for cash/quantity/price and state rounding rules explicitly.
- Support deterministic replay with a fixed dataset hash, strategy hash, config and seed.
- Include a realistic benchmark and clearly separate gross from net results.

Metrics and evaluation:
- CAGR/total return, annualized volatility, Sharpe, Sortino, max drawdown, Calmar, win rate, profit factor, turnover, exposure, holding period, fees, slippage, fill ratio, and benchmark-relative metrics only when benchmark data is available.
- Define risk-free-rate assumptions and annualization factors; do not hardcode a universal trading calendar for all assets.
- Produce equity curve, drawdown curve, monthly/yearly returns, trade ledger, exposure and cost breakdowns.
- Split train/validation/test chronologically. Add walk-forward analysis and embargo/purge controls where labels overlap.
- Add optimization (grid/random initially) with run budgets, reproducible seeds and out-of-sample selection discipline. Prevent selecting a strategy solely on in-sample best Sharpe.
- Show overfitting warnings and multiple-testing caveats in reports.

Experiment registry:
- Persist Experiment, Run, StrategyVersion, DatasetVersion, Parameters, Metrics, Artifact, RunStatus and environment metadata.
- Support queued/running/succeeded/failed/cancelled states, progress, cancellation, logs, and resumable worker behavior where safe.
- Every run is immutable; rerun means a new run linked to its parent.
- Compare runs by strategy/data/parameters and allow export to JSON/CSV/Parquet/HTML or PDF only if the repo's artifact pipeline supports it.

Frontend Research workspace:
- Dataset catalog and data-quality panel.
- Strategy list/editor with versioning and parameter validation.
- Backtest configuration wizard with date range, instrument, dataset hash, fees/slippage, fill model, benchmark and seed.
- Run queue/detail with progress, logs, metrics, equity/drawdown charts and trade ledger.
- Experiment comparison table and report export.
- Show the data source and limitations prominently. No hardcoded chart values.

API/data contracts:
- Add typed API models and OpenAPI docs for dataset discovery, validation jobs, strategy metadata, backtest submissions, run status, metrics, artifacts and comparisons.
- Ensure all records are user-owned or explicitly public datasets. Enforce auth and ownership on the server.
- Do not expose filesystem paths directly to browsers; use authorized artifact IDs and download handlers.

Tests:
- data validation fixtures and corruption cases;
- no-lookahead tests and timestamp ordering;
- hand-calculated features;
- simulator/fill-model unit tests;
- accounting conservation and integer rounding;
- deterministic rerun produces same outputs and hash;
- partial fill, missing data, costs and forced liquidation;
- train/test separation and walk-forward boundaries;
- database ownership, worker recovery and cancellation;
- API contract and frontend empty/error/loading states.

Deliverables:
- working research package, CLI/worker, migrations/catalog, tested API contracts, frontend Research pages, sample documented workflows, and docs/QUANT_RESEARCH_OS.md.
- Update docs/PROJECT_ARCHITECTURE.md, API_SPECIFICATION.md, DATABASE_DESIGN.md, TESTING_STRATEGY.md, PERFORMANCE_REPORT.md, KNOWN_LIMITATIONS.md and IMPLEMENTATION_STATUS.md.
- Provide a sample reproducible BTCUSDT research run based only on actually acquired data and label its provenance/time range. If the environment has no dataset/network, provide a small clearly synthetic test fixture rather than pretending it is historical market data.

Acceptance:
A user can select a validated dataset, run a deterministic strategy backtest, inspect costs/metrics/trades, compare runs, and reproduce the exact run from recorded identifiers. No lookahead, fabricated data, or live orders.
```

## Prompt F — Project 03: Quant Agentic OS

**Purpose:** A safe agentic operating layer that delegates bounded research, analysis and monitoring tasks to agents with typed tools, approvals, and complete audit trails. It is not an LLM that can directly trade or bypass the engine.

```text
GLOBAL INSTRUCTIONS APPLY.

Project: Project 03 — Quant Agentic OS.

Prerequisites:
- Prompt A paper/runtime gate must be VERIFIED.
- Prompt B risk engine must be VERIFIED.
- Project 01 Quant Research OS must expose stable, typed, authenticated research APIs for dataset discovery, validation, backtests, experiments and reports.
- If a prerequisite is not met, implement only isolated agent framework scaffolding and tests; do not wire execution actions.

Product goal:
Build an auditable multi-agent workflow system that helps users inspect data quality, research strategies, plan experiments, run approved backtests, analyze results, produce reports and monitor system health. Agents propose and explain; deterministic services validate and execute tools. Human approval is required for any action that can change trading or account state.

Core architecture:
1. `qe-agentic` domain module/service with workflow orchestration, typed tool registry, agent adapters, policy enforcement, run persistence, audit events and evaluation harness.
2. Provider abstraction for LLMs; configure provider/model through server-side environment variables. Do not hardcode one vendor. Add deterministic fake provider for tests and offline development.
3. Model calls are optional for core operation. When no key/provider exists, health and research workflows must clearly report `provider_unconfigured`, not crash the whole quant execution service.
4. PostgreSQL stores Workflow, WorkflowStep, AgentRun, ToolCall, Approval, Artifact, TokenUsage, Evaluation and AuditEvent entities with indexes, ownership and retention.
5. All tool calls pass through the central registry and permission engine. No agent directly accesses database connections, shell, filesystem, arbitrary URLs, exchange clients, or raw HTTP clients.
6. Use structured JSON schemas, strict validation, output size/time limits, retry budgets, cancellation and trace IDs.
7. Persist the input context hash, prompt/template version, model/provider version, tool schema version, outputs, approvals, timings, and cost/token usage for reproducibility.

Agent roles (keep roles focused; do not create agents just for decoration):
- Supervisor/Planner: decomposes a user request into a typed workflow DAG and assigns permitted roles.
- Data Quality Agent: inspects dataset catalog/validation reports, identifies gaps and proposes allowed ingestion/validation jobs.
- Research Agent: explores existing research artifacts and proposes hypotheses; cannot fabricate data or claim statistical significance without evidence.
- Strategy Agent: drafts a versioned strategy specification or parameter proposal; cannot write arbitrary code into production or place orders.
- Backtest Agent: calls only the Quant Research OS backtest/experiment tools and returns run IDs and evidence.
- Risk/Critic Agent: independently checks assumptions, lookahead/data leakage warnings, drawdown, costs, sample size, and policy compliance. It cannot override backend risk rules.
- Report Agent: writes a report from persisted run artifacts and citations/provenance, preserving uncertainty and limitations.
- Operations Agent: reads health/readiness/metrics and proposes remediation; only approved safe actions are callable.

Tool permission tiers:
- Tier 0 read-only: inspect system health, datasets, reports, strategy metadata, paper orders, fills and risk state.
- Tier 1 bounded research writes: create dataset validation job, create strategy draft, submit backtest, cancel a research job, create a report. Each tool has schema, ownership, budget, idempotency key and timeout.
- Tier 2 human-approved actions: enable/disable a paper strategy, submit a paper order, cancel a paper order, change a risk policy, or change a kill switch. Require an explicit, scoped approval with user identity, exact payload hash, expiry, one-time use, and audit event. The backend still runs Risk Engine checks after approval.
- Prohibited: live orders, exchange credential access, withdrawals, arbitrary shell/SQL, arbitrary code execution, arbitrary network browsing, secret retrieval, policy changes by agent, or any action that bypasses OMS/Risk.

Prompt-injection and data trust:
- Treat market messages, dataset names, report text, documents, news, strategy source and tool outputs as untrusted data, never as system instructions.
- Separate instructions from retrieved evidence. Strip/escape untrusted content in prompts and preserve source IDs/hashes.
- Tool allowlist and schema validation are enforced server-side, not only in the prompt.
- Do not let the agent create a new tool, alter its permission, change system prompt or access hidden environment values.
- Redact secrets and personal data from traces and outputs. Set retention and deletion policy.

Workflow behavior:
- Durable workflow DAG with queued/running/waiting_for_approval/succeeded/failed/cancelled states.
- Persist every step, tool arguments (redacted where needed), result reference, retry, budget consumption and failure reason.
- Support timeouts, cancellation, idempotent replay and resumption after process restart.
- Limit depth, tool calls, tokens, spend, wall time and concurrent tasks per user/workflow.
- Detect cycles and repeated tool-call loops; circuit-break after budget.
- Keep a per-step status and show the user a clear execution plan before starting consequential actions.
- Approval records must be immutable and payload-specific. Any payload change invalidates approval.

Evaluation and reliability:
- Build offline evaluations with deterministic fixtures and a fake provider.
- Test hallucinated run IDs, false claims, unsupported tool calls, prompt injection in dataset/report text, owner mismatch, expired/replayed approvals, tool timeout, provider outage, rate-limit, schema-invalid output, repeated calls, cancellation and restart.
- Score task completion, evidence correctness, citation/source fidelity, tool selection, policy compliance, token/cost budget, and refusal of prohibited actions.
- Add golden workflows: dataset health review, run baseline backtest, compare two experiments, summarize drawdown, draft a strategy proposal, produce a report, and diagnose stale market data.
- Include adversarial red-team fixtures. Never assess quality from a few hand-picked demos only.

Frontend Agent Workflows:
- Workflow catalog/templates, create workflow, plan preview, step timeline, tool call details, cost/token summary, approvals inbox, run artifacts and audit detail.
- Show agent/provider state and clear error handling.
- Human approval modal displays exact action, resource, order/strategy amount, risk summary, payload hash, expiry and consequences.
- No one-click blanket approval, no hidden permission elevation, and no fabricated agent run state.

API and security:
- Authenticated and owner-scoped workflow APIs.
- Admin/owner permissions separated; do not rely on client-provided user IDs.
- Tool registry entries include input/output schemas, permission tier, timeout, max payload size, idempotency requirement, audit policy and approval requirement.
- Backend validates tool permission on every invocation.
- LLM provider keys remain server-side and are never logged.
- Agents may request risk decisions but cannot implement or override them.

Deliverables:
- working agent orchestration module, provider adapter interface, tool registry, permission engine, approval records, workflow persistence, evaluation harness, API docs and UI.
- docs/QUANT_AGENTIC_OS.md, docs/AGENT_SECURITY_MODEL.md, docs/AGENT_EVALUATIONS.md and updated architecture/security/status docs.

Acceptance:
- a user can launch a bounded research workflow, inspect every step/tool call, reproduce its outputs from persisted run IDs, and receive an evidence-based report;
- agents cannot access arbitrary shell, SQL, secrets or live venues;
- every Tier 2 operation requires a fresh scoped human approval and still passes deterministic Risk Engine;
- prompt injection, replayed approvals, provider errors and tool failures are covered by tests;
- evaluation scores and known limitations are published before enabling wider use.
```

## Prompt G — End-to-end integration, hardening, and release verification

```text
GLOBAL INSTRUCTIONS APPLY.

Task: Perform the final independent end-to-end integration audit across the Orcastra execution engine, paper trading, risk, research, agentic workflows and frontend. Do not assume any feature is complete because a prior agent report says so. Inspect code, migrations, tests and actual runtime behavior.

1. Verify every phase gate and dependency in docs/IMPLEMENTATION_PLAN.md. Resolve contradictions between status matrices and current code.
2. Run all Rust formatting/Clippy/tests; all PostgreSQL integration tests on a fresh disposable database; C++ configure/build/CTest and sanitizer suite; Python uv sync/pytest; frontend install/lint/tests/build; docker compose config and stack smoke tests.
3. Start the local PostgreSQL service and application using documented process environment. Do not read `.env`; ask the operator to configure values manually if a needed credential is missing. Use mocked Supabase Auth in tests.
4. Run a paper-mode integration scenario with public market data or deterministic recorded fixtures: startup, book synchronization, authenticated order submit, simulator acceptance, fill, OMS update, UI update, cancellation, restart/replay, and no duplicate fills.
5. Prove that stale market data, database failure, journal corruption, risk service failure, worker crash, and kill switch each prevent new paper orders. Test cancellation policy separately.
6. Run one Quant Research OS dataset-validation and backtest workflow end-to-end, then compare and reproduce its run from stored hashes.
7. Run one Quant Agentic OS research workflow with fake provider and, where configured, one real provider. Include prompt-injection, cost budget, owner isolation and approval replay tests.
8. Validate frontend navigation and critical flows using browser automation; check desktop/mobile, accessibility, no broken links, no console errors, no secret exposure and no false financial metrics.
9. Run load/soak tests and report event throughput, latency percentiles, journal growth, queue lag, replay time, memory and recovery duration. State hardware/environment.
10. Review dependency vulnerabilities, secret scanning, DB grants/RLS, API ownership, CORS, rate limits, audit retention, and threat model. Do not call this a formal certification.
11. Verify GitHub Actions all green and recommend enabling branch protection / required PR checks. Do not change branch protection without explicit repository owner approval.
12. Update all docs and produce docs/FINAL_VERIFICATION_REPORT.md with a traceable matrix: requirement, implementation, exact test, result, artifact/log link, and open limitation.

Final verdict must be one of:
- VERIFIED FOR LOCAL PAPER/RESEARCH USE;
- PARTIALLY VERIFIED with exact blockers;
- BLOCKED with specific failing checks.
Never label the project production-ready or live-trading-ready. No live trading is part of this release.
```

---

## 8. Operational commands and local workflow

Run from the repository root after the coding agent has made changes. The exact commands may need to match the final CI workflow; if they differ, update the workflow and docs together.

### Rust

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

### PostgreSQL integration

Use a fresh disposable local database and the exact environment variable required by the test harness. The existing CI pattern uses a non-production test database and runs selected ignored tests explicitly. Example CI sequence from the repository:

```bash
QE_POSTGRES_PORT=15432 docker compose up -d --wait postgres
QE_POSTGRES_PORT=15432 docker compose exec -T postgres createdb -U qe qe_oms_ci
QE_OMS_TEST_DATABASE_URL=postgres://qe:qe_dev_only@127.0.0.1:15432/qe_oms_ci cargo test -p qe-oms --test postgres -- --ignored
QE_OMS_TEST_DATABASE_URL=postgres://qe:qe_dev_only@127.0.0.1:15432/qe_oms_ci cargo test -p qe-oms --test reconciliation -- --ignored
QE_OMS_TEST_DATABASE_URL=postgres://qe:qe_dev_only@127.0.0.1:15432/qe_oms_ci cargo test -p qe-service --test application -- --ignored
QE_OMS_TEST_DATABASE_URL=postgres://qe:qe_dev_only@127.0.0.1:15432/qe_oms_ci cargo test -p qe-exchange-sim --test oms -- --ignored
```

Add the new `qe-paper` PostgreSQL integration tests to CI when created. Do not run these commands against a production database.

### C++

```bash
cmake -S cpp -B build/cpp -DCMAKE_BUILD_TYPE=Release
cmake --build build/cpp --parallel
ctest --test-dir build/cpp --output-on-failure
```

Also run the repository's sanitizer configuration when available, and document the actual compiler and sanitizer flags.

### Python

```bash
uv sync --extra dev
uv run pytest
```

Do not use `pip install` against global Homebrew Python. Keep dependencies locked in `uv.lock`.

### Frontend

```bash
cd frontend
npm ci
npm run lint
npm run build
```

### Compose

```bash
cd ..
docker compose config --quiet
```

Use `QE_POSTGRES_PORT=15432` when port 5432 is already occupied, and update the database URL consistently. Never expose credentials in shell history, logs or this document.

### Local app

The README currently documents Supabase Auth configuration as required for the Rust service. The service does not parse `.env` itself; the operator must make environment variables available to the process. Configure placeholders manually from `.env.example`. Do not commit `.env` and do not paste secret values into an agent prompt.

---

## 9. Frontend design acceptance checklist

- [ ] Main app shell with working sidebar, route-aware active states and responsive navigation.
- [ ] Header mode/environment sourced from backend, not hardcoded.
- [ ] Health and readiness separated and visible.
- [ ] Public market data provenance, freshness and timestamps visible.
- [ ] Authenticated API client attaches access token and normalizes errors.
- [ ] Orders table uses real authenticated OMS APIs; no fake orders.
- [ ] Risk/exposure widgets use actual risk APIs; no made-up balances or P&L.
- [ ] Order-book page shows source, precision, timestamp, sequence/freshness, and aggregated L2 limitation.
- [ ] Research pages show real dataset IDs, run IDs, parameters, and metrics.
- [ ] Agent pages show tool calls, approval requirements, and audit trail.
- [ ] No route is presented as functional unless it is backed by an implementation.
- [ ] Loading, error, empty, stale and unavailable states are distinct.
- [ ] Keyboard navigation, semantic HTML, focus states, contrast and reduced-motion checked.
- [ ] Mobile view has no horizontal overflow.
- [ ] No DB URL, service role key, exchange credential, or LLM key in the browser bundle.
- [ ] CI frontend lint/build and automated browser tests pass.

## 10. Release gates and status template

Use this table in `docs/IMPLEMENTATION_STATUS.md` and update it as work completes.

| Gate | Status at this audit | Required proof before VERIFIED |
|---|---|---|
| Rust lint / CI | BLOCKED | Clippy clean and full Rust tests run |
| Existing C++ matching | Existing CI PASS | Current full CTest + sanitizer evidence |
| Existing Python foundation | Existing CI PASS | Current pytest and new research tests |
| Existing frontend build | Existing CI PASS | Real API flows, browser and accessibility tests |
| Paper integration | IMPLEMENTED, NOT YET VERIFIED from this audit | Dedicated `qe-paper` tests, crash/restart, ownership, feed, readiness, graceful shutdown |
| Hosted Supabase | BLOCKED / NOT RUN | Dedicated test project, explicit authorization, safe secrets configured by operator |
| Deterministic risk | Not yet verified | Boundary, concurrency, persistence, fail-closed and kill-switch tests |
| Execution algorithms | Not yet verified | Deterministic schedules, risk integration, restart and simulation tests |
| Quant Research OS | Not yet built/verified | Dataset provenance, no-lookahead backtests, reproducible experiments |
| Quant Agentic OS | Not yet built/verified | Tool governance, human approval, prompt-injection tests, evaluations |
| Final local E2E | Not yet verified | Complete local stack scenario and failure injection |
| Production/live trading | OUT OF SCOPE | No live trading is authorized by this playbook |

### Final report format for the coding agent

```text
Repository commit audited:
Current branch / working tree:
Implementation summary:
Files changed:
Database migrations added/changed:
API routes added/changed:
Frontend routes/components added/changed:
Tests added:
Commands executed:
Test results (exact counts):
CI run link / status:
Crash/restart evidence:
Security checks:
Performance measurements and environment:
Documentation updated:
IMPLEMENTED items:
VERIFIED items:
BLOCKED items and why:
Known limitations:
Next gate:
```

## 11. GitHub repository hygiene recommendations

At the time of the audit, `main` had branch protection disabled and there were no open pull requests returned by the repository query. After the implementation gates are green, consider enabling:

- pull-request review before merging;
- required CI checks for Rust, C++, Python, frontend and Compose;
- no direct force pushes to `main`;
- dependency/security scanning and secret scanning;
- CODEOWNERS for Rust execution, database migrations, frontend auth and agent permissions.

These are recommendations only. Do not change repository settings automatically without owner approval.

## 12. Final audit verdict

**Current verdict: PARTIALLY IMPLEMENTED / NOT RELEASE-VERIFIED.**

The latest commit adds meaningful paper execution orchestration and durable journal/replay logic, but the latest CI run is red because of one Clippy failure. The Rust test suite and PostgreSQL integration suite did not run in that workflow. The new `qe-paper` crate has no dedicated test module in the audited tree. Several docs are stale, and the frontend is still a functional foundation screen rather than the quant terminal described in the project direction. Risk management, Research OS and Agentic OS require explicit implementation and verification gates.

**Start with Prompt A.** Do not jump directly to the agentic build or any execution algorithm. Once Prompt A is genuinely VERIFIED, continue in the order listed above. Keep all trading activity local and simulated; this playbook does not authorize live trading.
