# Phase 5 and 6 handoff

## Current status

Phase 5 lifecycle, persistence, idempotency, recovery and local HTTP handlers are implemented. The authenticated HTTP acceptance criterion remains open. The handlers are unbound. Phase 6 has not started.

## What you need to arrange

Have your application owner or qualified developer complete and independently verify authenticated access to the OMS API. This work remains outside the assistance provided here. No Supabase integration has been installed.

Record the acceptance result in the project verification report once that work is complete.

## Remaining project work

After the Phase 5 gate is accepted, rerun the existing regression checks:

~~~sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cmake -S cpp -B build/cpp -DCMAKE_BUILD_TYPE=Release
cmake --build build/cpp --parallel
ctest --test-dir build/cpp --output-on-failure
uv run pytest
(cd frontend && npm run lint && npm run build)
docker compose config --quiet
~~~

Run the dedicated PostgreSQL OMS integration test as described in [Order management](ORDER_MANAGEMENT.md). Use QE_POSTGRES_PORT=15432 for Compose if the default port is occupied.

## Phase 6

Once the prerequisite is accepted, the remaining work is the deterministic exchange simulator, matching and OMS integration, liquidity and fee models, failure scenarios, replay tests, and updated verification records. No Phase 6 implementation has been added.
