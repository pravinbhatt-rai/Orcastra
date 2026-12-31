# Testing Strategy

## Phase 1 commands

From the repository root:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cmake -S cpp -B build/cpp -DCMAKE_BUILD_TYPE=Release
cmake --build build/cpp --parallel
ctest --test-dir build/cpp --output-on-failure
uv sync --extra dev
uv run pytest
cd frontend && npm ci && npm run lint && npm run build
cd .. && docker compose config --quiet
```

Docker Compose is now installed through Homebrew with Colima as the local runtime. CI runs the same language checks on GitHub-hosted runners and also validates Compose there.

## Commands to establish with implementation

Keep tests deterministic; use property-based tests for complex state transitions, integration tests for service boundaries, and reproducible benchmarks for performance-sensitive code. The C++ matching benchmark measures a synthetic local workload.

## Verification principles

- Verify behavior against acceptance criteria; a successful compile alone does not verify trading semantics.
- Test order lifecycle transitions, duplicate requests/fills, sequence gaps, risk rejects, and replay determinism as applicable.
- Record command, exit status, and relevant failure output in `VERIFICATION_REPORT.md`.
- Mark a feature VERIFIED only after relevant tests pass and evidence is recorded.

## Phase 2

`cargo test -p qe-market-data` runs decimal, sequence, reconnect backoff, recorded message parser and controlled WebSocket/REST integration tests. The controlled server exercises invalid messages, duplicate updates, a sequence gap, reconnect and snapshot recovery. Live Binance smoke checks are separate from automated tests.

## Phase 3

Run `cargo test -p qe-order-book` for reconstruction, hand-calculated metrics, property-based reference comparisons, invalid states, independent instruments and CLI tests including idle expiry. Run `cargo bench -p qe-order-book --bench book` for the release microbenchmark. Results and hardware are recorded in [Performance report](PERFORMANCE_REPORT.md).

## Phase 4

CTest runs foundation types, matching unit tests, integration replay, and seeded reference-model property tests. Run the release benchmark with build/cpp/qe_price_time_benchmark. Tests use explicit checks that remain active in Release builds.

## Phase 5

Run `cargo test -p qe-oms` for lifecycle tests. Run the opt-in PostgreSQL test against a dedicated database using the instructions in [Order management](ORDER_MANAGEMENT.md). It checks concurrent duplicates, transaction effects, history immutability, restart recovery and HTTP validation.

## Phase 5 service integration

Set QE_OMS_TEST_DATABASE_URL to a disposable PostgreSQL database and run `cargo test -p qe-service --test application -- --ignored`. This starts the actual service process, exercises HTTP and restarts it after snapshot damage. The unavailable-database startup test runs in the ordinary workspace suite.

## Startup failure tests

The ignored qe-service application tests require disposable PostgreSQL. The migration failure test creates and drops a temporary database, so the test database role needs database-creation permission. The tests also exercise repeated restarts and failure before listener binding.

## Venue reconciliation

Run `cargo test -p qe-oms --test reconciliation -- --ignored` with a dedicated disposable PostgreSQL database. The fake venue is test-only.

## Phase 6

Run `cargo test -p qe-exchange-sim` for scenario tests. With
`QE_OMS_TEST_DATABASE_URL` pointing to a disposable PostgreSQL database, run
`cargo test -p qe-exchange-sim --test oms -- --ignored` for OMS integration.
See [Exchange simulator](EXCHANGE_SIMULATOR.md) for modeling assumptions.
