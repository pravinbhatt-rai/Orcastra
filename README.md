# Quant Execution Engine

The project includes foundation services, public market data ingestion and aggregated L2 reconstruction. Local simulated price-time matching is implemented. Trading execution remains unimplemented.

## Requirements

- Rust stable with `rustfmt` and `clippy`
- CMake 3.20+ and a C++20 compiler
- Python 3.11+ and `uv`
- Node.js 22 and npm
- Docker Compose v2 for optional local PostgreSQL development
- A Supabase project for database hosting and Auth

## Build and test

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

`uv sync` creates and uses the repository-local `.venv`; no Python packages are installed globally. Docker is only required for the PostgreSQL service/compose validation.

## Run locally

```sh
docker compose up -d postgres
cargo run -p qe-service
```

The service reads `config/development.toml`, with `SUPABASE_DB_URL` preferred over the local `QE_DATABASE_URL` and `QE_BIND_ADDR`, `QE_LOG_LEVEL`, `QE_MODE`, and `QE_CORS_ORIGIN` overrides. Set `SUPABASE_URL` and `SUPABASE_PUBLISHABLE_KEY` for server-side access-token verification. Copy `.env.example` to `.env` and replace the Supabase placeholders; the Rust service reads process environment variables and does not parse `.env` itself.

`GET /health` and `GET /ready` are public. All `/orders` routes require a valid Supabase access token in `Authorization: Bearer <token>`. New orders are scoped to the authenticated Supabase user; existing rows created before the ownership migration remain internal and are not exposed to users. The database migration enables row-level security on OMS tables so browser clients cannot bypass the Rust API through Supabase's Data API.

Use TLS-enabled Supabase connection strings for both database roles. `SUPABASE_MIGRATOR_DB_URL` is used only to apply migrations and is closed before the service starts serving requests. `SUPABASE_DB_URL` is the restricted `qe_service` runtime role; create that role without `SUPERUSER`, `CREATEDB`, `CREATEROLE`, or `BYPASSRLS`. Migration 0004 grants it only OMS table access and a server-only RLS policy. Never expose either URL or a service-role key to the browser. See the [Supabase integration guide](docs/SUPABASE_INTEGRATION.md) before configuring a hosted project.

Run the frontend separately:

```sh
cd frontend
NEXT_PUBLIC_QE_API_URL=http://127.0.0.1:8080 \
NEXT_PUBLIC_SUPABASE_URL=https://your-project.supabase.co \
NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY=sb_publishable_replace_me \
npm run dev
```

If port 5432 is occupied, set `QE_POSTGRES_PORT=15432` when running Compose and update `QE_DATABASE_URL` to use port 15432. Set `QE_CORS_ORIGIN` to the exact dashboard origin when it is not `http://localhost:3000`.

The Rust service requires PostgreSQL and Supabase Auth configuration at startup. It applies OMS migrations and recovers snapshots before opening its listener. `QE_MODE=paper` is currently rejected because the simulator is not durably orchestrated with HTTP orders and a market-data feed.

## Market data gateway

```sh
cargo run -p qe-market-data --bin market-gateway -- BTCUSDT
```

The public Binance Spot gateway writes normalized JSON events to stdout and metrics to stderr. See [Market data](docs/MARKET_DATA.md) for configuration, precision and recovery details.

## Order books

```sh
cargo build -p qe-market-data --bin market-gateway
cargo build -p qe-order-book --bin order-book
target/debug/market-gateway BTCUSDT | target/debug/order-book
```

See [Order book reconstruction](docs/ORDER_BOOK.md) for metrics, recovery and historical replay settings.

## Matching engine

Build and test with the CMake commands above. Run build/cpp/qe_price_time_benchmark for the local benchmark. See [Matching engine](docs/MATCHING_ENGINE.md).

## Order management

The OMS provides a transactional PostgreSQL event store and local order lifecycle. See [Order management](docs/ORDER_MANAGEMENT.md) for migrations, tests and authenticated HTTP routes.
# Orcastra

The service exposes public /health and /ready endpoints and Supabase-authenticated OMS routes. Venue reconciliation remains incomplete. See [OMS design](docs/ORDER_MANAGEMENT.md).

[Venue reconciliation](docs/VENUE_RECONCILIATION.md) describes the query-only workflow and its test-only fake venue.

### Exchange simulation

See [Exchange simulator](docs/EXCHANGE_SIMULATOR.md) for the local simulator,
OMS integration, scenario tests and modeling limitations.
