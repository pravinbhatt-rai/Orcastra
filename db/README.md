# Database foundation

Supabase Postgres is the hosted database. Set `SUPABASE_DB_URL` to a TLS-enabled connection for the restricted `qe_service` role and `SUPABASE_MIGRATOR_DB_URL` to a separate TLS-enabled migration connection. Local development may use `QE_DATABASE_URL` for both roles.

For local development, `docker compose up -d postgres` starts PostgreSQL with development-only credentials. Do not reuse those credentials outside local development.

The service applies migrations with the migration connection, closes it, then opens the runtime connection and recovers OMS snapshots before serving requests. Migration 0003 scopes new orders by Supabase user ID and enables row-level security. Migration 0004 revokes direct Data API table access and grants the restricted runtime role only the OMS reads/writes it needs. Browser clients must use the Rust API rather than the Supabase Data API for OMS data. See [Supabase integration](../docs/SUPABASE_INTEGRATION.md) for role setup and deployment checks.
