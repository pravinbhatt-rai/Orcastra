# Database foundation

Supabase Postgres is the hosted database. Set `SUPABASE_DB_URL` to the project's direct or pooler connection string; the service prefers it over `QE_DATABASE_URL`. The connection role must be allowed to apply migrations and access OMS tables.

For local development, `docker compose up -d postgres` starts PostgreSQL with development-only credentials. Do not reuse those credentials outside local development.

The service applies `0001_schema_migrations.sql`, `0002_order_management.sql`, and `0003_supabase_users.sql` at startup before serving requests. The ownership migration scopes new orders by Supabase user ID and enables row-level security on OMS tables. Browser clients must use the Rust API rather than the Supabase Data API for OMS data.
