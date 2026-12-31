# Quant Execution Engine

The project includes foundation services, public market data ingestion and aggregated L2 reconstruction. Local simulated price-time matching is implemented. Trading execution remains unimplemented.

## Requirements

- Rust stable with `rustfmt` and `clippy`
- CMake 3.20+ and a C++20 compiler
- Python 3.11+ and `uv`
- Node.js 22 and npm
- Docker Compose v2 only for the local PostgreSQL service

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

The service reads `config/development.toml`, with optional `QE_BIND_ADDR`, `QE_LOG_LEVEL`, `QE_MODE`, and `QE_DATABASE_URL` overrides. Copy `.env.example` to `.env` for local shell tooling if desired; the service reads process environment variables and does not parse `.env` itself. The health endpoint is `GET http://127.0.0.1:8080/health`.

Run the frontend separately:

```sh
cd frontend
NEXT_PUBLIC_QE_API_URL=http://127.0.0.1:8080 npm run dev
```

If port 5432 is occupied, set `QE_POSTGRES_PORT=15432` when running Compose and update `QE_DATABASE_URL` to use port 15432.

The database service is available locally, but the Rust service does not yet connect to it. Only a schema migration ledger exists; business tables are deferred.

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

The OMS provides a transactional PostgreSQL event store and local order lifecycle. See [Order management](docs/ORDER_MANAGEMENT.md) for migrations, tests and the incomplete HTTP integration.
# Orcastra
