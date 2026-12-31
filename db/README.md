# Database foundation

PostgreSQL is the only local database service. `docker compose up -d postgres` starts it with development-only credentials. Do not reuse those credentials outside local development.

`migrations/0001_schema_migrations.sql` establishes the migration ledger. Order and portfolio tables are intentionally deferred until their ownership and transaction requirements are implemented. Apply SQL migrations with `psql "$QE_DATABASE_URL" -v ON_ERROR_STOP=1 -f db/migrations/<file>` after exporting the local URL. The service currently validates but does not connect to PostgreSQL.
