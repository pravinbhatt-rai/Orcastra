# Supabase and reconciliation completion report

**Date:** 2026-12-31  
**Base HEAD:** `49d11b8b079f565295cd887e4b661e065b193ed9`  
**Working tree:** changes are uncommitted; no commit was created.

## Outcome

Supabase Auth and per-user OMS access are implemented, and the database role
boundary and reconciliation locking have been hardened. Mocked Auth, local
PostgreSQL, C++, Python, frontend and Compose checks passed.

The broader operational simulator goal is **not complete**. The simulator
still has no durable run journal/mapping, no automatic HTTP-order routing, and
no market-data-to-simulator service path. A bounded reconciliation worker is
available in the OMS library but is not started by `qe-service` because no
venue adapter is configured. `QE_MODE=paper` now fails validation instead of
silently starting without execution orchestration. No real venue operation
was performed, and Phase 7 work did not start.

## Implemented changes

- Added migration 0004. It removes direct `anon`/`authenticated` table
  privileges when those Supabase roles exist, and grants `qe_service` only
  necessary OMS table access plus a role-specific RLS policy.
- Split startup migration and runtime database connections. The migration
  pool is closed before recovery and request serving. Hosted database URLs
  require exactly one `sslmode=require` or `sslmode=verify-full`.
- Added a Supabase integration guide covering Auth flow, role setup, TLS,
  environment variables and deployment checks.
- Changed reconciliation coordination from a transaction advisory lock to a
  session advisory lock. Venue I/O runs with no open PostgreSQL transaction;
  cancellation closes the dedicated lock connection. Added a PostgreSQL
  assertion for transaction state during a blocked venue lookup.
- Added a bounded `qe-oms` reconciliation worker with validated batch and
  concurrency limits, lookup timeouts, capped exponential retry backoff,
  per-venue adapter selection and watch-channel shutdown.
- Expanded mocked Auth tests for missing/malformed/invalid tokens, verified
  user identity propagation, Auth outages, rate limits and server errors.
- Added an ignored, explicitly gated Supabase live test. It requires a named
  development/test project, two test users, a known expired token and separate
  database URLs. It verifies hosted Auth, user isolation and restart recovery.
- Updated current status and limitations while preserving the prior
  verification snapshots. Removed the unsupported claim that the user waived
  an open phase gate.

## Verification evidence

| Command/check | Exit | Result |
|---|---:|---|
| `cargo fmt --all -- --check` | 0 | Passed |
| `cargo test --workspace` | 0 | 52 passed; 10 ignored |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | 0 | Passed |
| `cargo test -p qe-oms --test postgres -- --ignored` on isolated local PostgreSQL | 0 | 3 passed |
| `cargo test -p qe-oms --test reconciliation -- --ignored` on isolated local PostgreSQL | 0 | 3 passed, including no-transaction and cancellation-safe lock checks |
| `cargo test -p qe-service --test application -- --ignored` on isolated local PostgreSQL | 0 | 2 passed |
| `cargo test -p qe-exchange-sim --test oms -- --ignored` on isolated local PostgreSQL | 0 | 1 passed |
| Runtime-role SQL checks on local PostgreSQL | 0 | `qe_service` could read OMS under RLS; no schema CREATE, migration-ledger read or DELETE privilege; no superuser/CREATEDB/CREATEROLE/BYPASSRLS attributes |
| `cmake -S cpp -B build/cpp -DCMAKE_BUILD_TYPE=Release && cmake --build build/cpp --parallel && ctest --test-dir build/cpp --output-on-failure` | 0 | 4/4 CTest passed |
| `uv run pytest -q` | 0 | 5 passed |
| `cd frontend && npm run lint && npm run build` | 0 | Passed |
| `QE_POSTGRES_PORT=15432 docker compose --env-file /dev/null config --quiet` | 0 | Passed without loading workspace `.env` |

The full Rust workspace run reported 10 ignored tests. Nine PostgreSQL
integration tests were then executed separately against a newly created local
test database and all passed. The tenth ignored test is the gated live
Supabase test and was not run.

Local role checks used a disposable PostgreSQL database and a `qe_service`
role. They do not establish the grants or role configuration of a hosted
Supabase project. The `anon`/`authenticated` conditional revokes were not
exercised against Supabase's managed roles.

## Live Supabase status: BLOCKED

No live request or migration was made. The attached `.env` was not read. The
process environment did not contain these required live-test variables
(names only):

- `QE_ENABLE_SUPABASE_LIVE_TESTS`
- `QE_SUPABASE_TEST_ENV`
- `QE_SUPABASE_TEST_PROJECT_REF`
- `SUPABASE_URL`
- `SUPABASE_PUBLISHABLE_KEY`
- `SUPABASE_DB_URL`
- `SUPABASE_MIGRATOR_DB_URL`
- `QE_SUPABASE_TEST_USER_A_ACCESS_TOKEN`
- `QE_SUPABASE_TEST_USER_B_ACCESS_TOKEN`
- `QE_SUPABASE_TEST_EXPIRED_ACCESS_TOKEN`
- `QE_SUPABASE_TEST_USER_A_ID`
- `QE_SUPABASE_TEST_USER_B_ID`

The test also requires explicit confirmation that the identified project is a
dedicated development/test project. The prior clarification did not confirm
that condition. Do not run the ignored live test until both the project and
its test users are explicitly authorized.

## Remaining work

1. Confirm an authorized, dedicated development/test Supabase project and run
   the gated hosted Auth/database test with its least-privilege runtime role.
2. Add a durable simulator run namespace, order mapping, command/report
   journal and restart replay.
3. Wire HTTP paper orders and cancellations to the simulator, consume a real
   configured market-data feed, and connect the simulator adapter to the
   reconciliation worker.
4. Start and stop that worker with the service lifecycle and test uncertain
   outcomes, duplicate/conflicting reports, fills/cancel races and restart
   recovery end to end.
5. Re-run the hosted checks and update this report only with observed evidence.
