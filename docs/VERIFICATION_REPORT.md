# Verification Report

> Historical verification snapshots follow. Their statuses describe the
> repository at the time of each entry and are not the current acceptance
> status. See [the Supabase and reconciliation completion report](SUPABASE_AND_RECONCILIATION_COMPLETION_REPORT.md)
> for the current evidence and remaining gaps.

## Phase 0 gate

The original workspace contained documentation and OS metadata only. The audit, target architecture, module ownership, event contracts, command inventory and implementation matrix were reviewed before Phase 1. No prior application or tests existed. No QuantPilot OS source was present in the workspace. Git history remains unavailable because the directory has no Git metadata.

## Phase 1 gate

The language foundations were rechecked during Phase 2. Rust formatting, Clippy and tests passed, CMake and CTest passed, Python tests passed, and the frontend lint and production build passed.

Docker Desktop reinstallation failed because Homebrew required an interactive administrator password. Docker CLI, Compose and Colima were then installed through Homebrew. Colima started successfully and provided a Docker daemon.

- `docker compose config --quiet` passed.
- `docker compose up -d --wait postgres` passed and reported the container healthy.
- The first image pull failed because the previous Docker configuration referenced a missing Docker Desktop credential helper. The successful pull used a temporary Docker configuration for the public image.
- The migration `db/migrations/0001_schema_migrations.sql` was applied with psql inside the container. A catalog query confirmed `qe_schema_migrations` exists.
- The application does not yet connect to PostgreSQL. GitHub Actions is configured but has not run on a hosted repository.

## Phase 2 verification

- `cargo fmt --all -- --check` passed.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` passed.
- `cargo test --workspace` passed 19 tests. Eleven cover market data decimal conversion, sequence tracking, backoff, recorded message parsing, malformed messages, ping/pong, duplicate suppression, gap recovery, snapshot ordering and REST rate-limit responses.
- `cmake -S cpp -B build/cpp -DCMAKE_BUILD_TYPE=Release`, `cmake --build build/cpp --parallel` and `ctest --test-dir build/cpp --output-on-failure` passed, with 1/1 CTest.
- `uv sync --extra dev` and `uv run pytest` passed, with 5/5 Python tests.
- `npm run lint` and `npm run build` passed in `frontend`.
- `docker compose config --quiet` passed and `docker compose ps` reported PostgreSQL healthy.

### Live smoke

A 25-second public Binance Spot BTCUSDT smoke run fetched instrument rules and a depth snapshot, then received 706 best bid/ask events, 86 aggregate trades and 44 incremental depth events. Counts depend on market activity. The process was stopped after the sample. The automated suite uses a controlled local server and does not require Binance.

### Corrections during verification

The initial Rust build lacked the UUID v4 feature, and a CLI future held a publisher borrow across shutdown. Both were corrected. The prior C++ release test was also strengthened to return failure explicitly when checks fail.

## Gate result

Phases 0, 1 and 2 are verified for the stated scope. No order book reconstruction or order execution was implemented. Long duration stream testing, durable delivery and hosted CI verification remain open.

## Phase 3 verification

Phases 0–2 were inspected and reverified before implementing reconstruction. The workspace has no Git metadata and no QuantPilot OS source. The Phase 3 final checks passed as follows.

- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --all-features -- -D warnings` passed.
- `cargo test --workspace` passed 30 tests, including 11 order-book tests. Coverage includes snapshots, overlapping updates, gaps, recovery, invalid levels, stale and regressing clocks, independent instruments, schema rejection, hand-calculated metrics and OFI, property-based reference comparisons, and CLI idle expiry.
- `cargo bench -p qe-order-book --bench book` completed. Hardware, method and measurements are recorded in [Performance report](PERFORMANCE_REPORT.md).
- CMake release configure/build and CTest passed 1/1.
- `uv sync --extra dev` and `uv run pytest` passed 5/5.
- Frontend `npm run lint` and `npm run build` passed.
- `docker compose config --quiet` passed. The initial default-port startup failed because a local SSH process was listening on 127.0.0.1:5432. Compose now supports `QE_POSTGRES_PORT`. With `QE_POSTGRES_PORT=15432`, PostgreSQL started healthy, `SELECT 1` passed, and the migration ledger was created and queried.
- A live public Binance BTCUSDT gateway-to-book smoke run produced 10 two-sided observations with zero reported errors. This was a short sample, not a soak test.

During implementation, a CLI field-name compilation error was corrected and the full Rust checks rerun. A large-price spread regression test was added after preserving the integer price difference before conversion to floating point.

## Gate result

Phases 0–3 are verified for their documented scope. Automatic reverse resnapshot requests from an independently invalidated consumer remain unimplemented. Matching, execution, risk and trading remain outside the completed scope.

## Phase 4 prerequisite gate

Before matching implementation, Phases 0–3 were checked against their recorded scope and the existing C++ foundation was inspected. Rust formatting, Clippy and 30 tests passed. CMake release build and CTest 1/1 passed. Python pytest 5/5, frontend lint/build, Compose validation and PostgreSQL health and migration-ledger query passed using `QE_POSTGRES_PORT=15432`. No prior gate blocker was found.

## Phase 4 final verification

- Phases 0–3 were checked before implementation and again in the final regression run.
- Rust formatting, Clippy and all 30 workspace tests passed.
- CMake Release build and CTest passed 4/4. Tests include the requested A/B/C/D example, cancellation, invalid inputs, price improvement, IOC/FOK, self-trade prevention, integration replay and 12,000 seeded commands compared with an independent reference model.
- A separate Debug build with AddressSanitizer and UndefinedBehaviorSanitizer passed CTest 4/4 using `-fsanitize=address,undefined -fno-omit-frame-pointer`.
- The release matching benchmark completed. Workload, hardware, compiler and measured percentiles are in [Performance report](PERFORMANCE_REPORT.md).
- Python pytest passed 5/5. Frontend lint and production build passed.
- Compose validation passed. PostgreSQL was healthy and the migration ledger query passed with `QE_POSTGRES_PORT=15432`, preserving the existing listener on port 5432.

## Gate result

Phases 0–4 are verified for their documented scope. The matching core is local and single-writer. Rust simulator integration, persistence, and live routing are unimplemented. Accepted IDs are retained for the engine lifetime.

## Phase 5 verification

Phases 0–4 passed their prerequisite checks. Final Rust formatting, Clippy and 33 workspace tests passed. The PostgreSQL integration test is opt-in and was run separately against a fresh dedicated database. It passed concurrent duplicate submissions and fills, cancel/fill races, idempotency conflicts, immutable history, snapshot corruption and restart replay, and HTTP handler validation.

CMake Release build and CTest passed 4/4. Python tests passed 5/5. Frontend lint and build passed. Compose validation and PostgreSQL health passed using port 15432. Migration 0002 was applied to the development database and the migration ledger verified.

The HTTP handlers remain unbound and authenticated access is incomplete. The Phase 5 acceptance gate remains open.

## Phase 6 prerequisite check

Rust formatting, Clippy and workspace tests passed. CMake Release and CTest passed 4/4. Python passed 5/5, and frontend lint/build passed. PostgreSQL was healthy on port 15432 and both migrations were present. The dedicated OMS PostgreSQL integration test passed.

The Phase 5 authenticated HTTP acceptance criterion remains incomplete. Phase 6 implementation has not started.

## Phase 5 service integration — Step 1

The actual qe-service binary now initializes PostgreSQL, applies migrations and rebuilds OMS snapshots before binding its listener. Readiness checks database availability. The existing OMS routes are mounted with DELETE and events aliases.

| Command | Exit | Outcome |
|---|---:|---|
| cargo fmt --all -- --check | 0 | Passed |
| cargo clippy --workspace --all-targets --all-features -- -D warnings | 0 | Passed |
| cargo test --workspace | 0 | 35 passed, 3 ignored |
| cargo test -p qe-oms --test postgres -- --ignored | 0 | 2 passed on disposable PostgreSQL |
| cargo test -p qe-service --test application -- --ignored | 0 | 1 passed on disposable PostgreSQL |

The actual-process test covers health, readiness, submission, retrieval, listing, history and cancellation. It supplies a simulated acknowledgement through the OMS interface, stops the process, damages the derived snapshot, and verifies that restart reconstructs the order and its three events. The ordinary workspace suite also checks that an unavailable database prevents the service from binding.

The initial full test run failed because an existing configuration test expected lowercase postgres in the error message. The message was corrected and the suite rerun successfully. Integration testing also exposed an existing QE_MODE parsing error, which was corrected.

Authenticated access and venue reconciliation remain incomplete. Supabase connectivity was not tested. Phase 6 has not started.

## Phase 5 startup and recovery verification

The service now counts nonterminal orders after replay, before binding the listener. The count is a startup snapshot for operations. Venue reconciliation remains unimplemented. Graceful shutdown closes the OMS connection pool after the HTTP server drains.

| Command | Exit | Result |
|---|---:|---|
| cargo fmt --all -- --check | 0 | Passed |
| cargo clippy --workspace --all-targets --all-features -- -D warnings | 0 | Passed |
| cargo test --workspace | 0 | 35 passed, 4 ignored |
| cargo test -p qe-oms --test postgres -- --ignored | 0 | 2 passed |
| cargo test -p qe-service --test application -- --ignored | 0 | 2 passed |
| cmake -S cpp -B build/cpp -DCMAKE_BUILD_TYPE=Release | 0 | Passed |
| cmake --build build/cpp --parallel | 0 | Passed |
| ctest --test-dir build/cpp --output-on-failure | 0 | 4 passed |
| uv run pytest -q | 0 | 5 passed |
| npm run lint and npm run build in frontend | 0 | Passed |
| QE_POSTGRES_PORT=15432 docker compose config --quiet | 0 | Passed |

The ordinary workspace suite checks unavailable-database startup. The disposable PostgreSQL service tests cover migration rollback, failed recovery before binding, and repeated actual-process restarts after submission, partial fill and cancellation. Migration failure testing requires a disposable PostgreSQL server with database creation permission. No Supabase connection was tested.

Authentication and account authorization were not implemented or verified in this step. Phase 5 remains IN_PROGRESS. Phase 6 has not begun.

The Phase 5 authentication, authorization and related security-test requirements remain outstanding. No security verification is claimed.

## Phase 5 venue reconciliation and final verification

Verdict: PARTIALLY VERIFIED. Phase 5 remains IN_PROGRESS.

The actual service mounts OMS after PostgreSQL migration and recovery. The prior service integration and startup-failure tests passed again. Authentication and account authorization remain incomplete and were not tested in this run.

The new typed venue boundary queries by stable client order ID. Reconciliation never calls submit or cancel. It records unresolved issues and validates the complete observed fill set against durable history before applying new fills. Late fills are retained after cancellation. PostgreSQL coordination prevents simultaneous reconciliation of the same order. The fake venue is test-only.

Supabase was not configured for a dedicated test connection. No remote database connection or order submission was attempted. Local PostgreSQL results do not establish Supabase compatibility.

| Command | Exit | Result |
|---|---:|---|
| cargo fmt --all -- --check | 0 | Passed |
| cargo clippy --workspace --all-targets --all-features -- -D warnings | 0 | Passed |
| cargo test --workspace | 0 | 35 passed, 6 ignored |
| cargo test -p qe-oms --test postgres -- --ignored | 0 | 2 passed |
| cargo test -p qe-oms --test reconciliation -- --ignored | 0 | 2 passed |
| cargo test -p qe-service --test application -- --ignored | 0 | 2 passed |
| cmake -S cpp -B build/cpp -DCMAKE_BUILD_TYPE=Release | 0 | Passed |
| cmake --build build/cpp --parallel | 0 | Passed |
| ctest --test-dir build/cpp --output-on-failure | 0 | 4 passed |
| uv run pytest -q | 0 | 5 passed |
| npm ci, npm run lint, npm run build in frontend | 0 | Passed |
| QE_POSTGRES_PORT=15432 docker compose config --quiet | 0 | Passed |

The six ignored workspace tests were run separately against disposable local PostgreSQL. No tests failed in the final run.

### Acceptance checklist

| Requirement | Status |
|---|---|
| OMS mounted and actual HTTP routes | VERIFIED |
| Authentication | BLOCKED |
| Account authorization | BLOCKED |
| Lifecycle and duplicate submission/fill handling | VERIFIED for tested local cases |
| PostgreSQL persistence and immutable history | VERIFIED locally |
| Restart recovery and readiness gating | VERIFIED locally |
| Uncertain outcomes and idempotent reconciliation | VERIFIED with simulated venue |
| No blind resubmission | VERIFIED in reconciliation tests |
| Phases 0–4 regression | VERIFIED for executed suites |
| Required local integration tests | VERIFIED |
| Supabase connectivity | BLOCKED |
| Real venue connectivity | NOT_STARTED |
| Documentation | UPDATED for implemented scope |

Phase 6 has not started. Final acceptance remains open.

## Phase 6 prerequisite recheck

Rust formatting, Clippy and workspace tests passed. C++ CTest passed 4/4, Python passed 5/5, and frontend lint/build passed. Compose validation and local PostgreSQL health passed. The separately run OMS, reconciliation and actual-service PostgreSQL suites each passed 2/2.

Phase 5 remains IN_PROGRESS with authentication and account authorization outstanding. Supabase remains unverified. The mandatory prerequisite is not satisfied, so Phase 6 has not started.

## Phase 6 verification

The Phase 5 prerequisite gate was still open at this snapshot. This entry does
not establish that the gate was waived or change its acceptance criteria.
Local regression checks were rerun. Authentication and Supabase connectivity
were not verified by this work.

- `cargo fmt --all -- --check` passed.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` passed.
- `cargo test --workspace` passed 39 tests, with 7 opt-in tests ignored.
- Against a disposable local PostgreSQL database on port 15432,
  `cargo test -p qe-oms --test postgres -- --ignored` passed 2 tests,
  `cargo test -p qe-oms --test reconciliation -- --ignored` passed 2 tests,
  `cargo test -p qe-service --test application -- --ignored` passed 2 tests,
  and `cargo test -p qe-exchange-sim --test oms -- --ignored` passed 1 test.
- The simulator integration test exercised real C++ matching, a PostgreSQL
  OMS, out-of-order and duplicate acknowledgements, partial fill, cancellation,
  event history and reopening the OMS.
- `cmake -S cpp -B build/cpp -DCMAKE_BUILD_TYPE=Release`,
  `cmake --build build/cpp --parallel` and
  `ctest --test-dir build/cpp --output-on-failure` passed 4/4 CTest tests.
- `uv run pytest` passed 5/5 tests.
- `npm run lint` and `npm run build` in `frontend` passed.
- `docker compose config --quiet` passed.

Phase 6 is verified as a local simulation library within the assumptions in
[Exchange simulator](EXCHANGE_SIMULATOR.md). Service orchestration and durable
fee/slippage accounting remain unimplemented. Hosted CI was not run locally.

## Phase 7 prerequisite recheck

The mandatory gate remains open. Previous authentication and Supabase
verification remained unverified in this recheck. Phase 7
implementation has not started.

- `cargo fmt --all -- --check` initially failed on existing formatting in
  `crates/qe-service/src/config.rs`. `cargo fmt --all` corrected formatting
  and the check then passed.
- Workspace Clippy and Rust tests passed.
- CMake release build and CTest passed 4/4.
- `uv run pytest` passed 5/5.
- Frontend lint and production build passed.
- `docker compose config --quiet` passed.
- PostgreSQL integration tests passed against a disposable local database
  on port 15432. OMS 2/2, reconciliation 2/2, service 2/2 and simulator 1/1.

The earlier Phase 6 limitations concerning service orchestration and durable
fee accounting remain open.
