# Supabase integration

## Request and data flow

The dashboard uses the Supabase publishable key for email/password Auth. It
sends the resulting access token to `qe-service` as a bearer token. The Rust
service verifies each token with `GET /auth/v1/user`, then uses the verified
user UUID to scope order reads and writes. Browser code never receives a
Postgres URL or a Supabase secret/service-role key.

OMS data is accessed through the Rust API, not the Supabase Data API. Database
row-level security is enabled on OMS tables. The `qe_service` database role
gets a narrowly scoped server policy and table privileges; `anon` and
`authenticated` receive no direct OMS table privileges or policies.

## Database roles

Configure separate URLs:

- `SUPABASE_MIGRATOR_DB_URL`: a migration-capable connection, used only during
  startup schema migrations and closed before runtime recovery.
- `SUPABASE_DB_URL`: the `qe_service` runtime connection, with TLS enabled.

The runtime role must exist before the service applies migration 0004 so that
the migration can grant it access. Create it using the Supabase project
database administrator, set its password through your approved secret
manager, and do not grant elevated role attributes:

~~~sql
CREATE ROLE qe_service LOGIN
    NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOBYPASSRLS;
~~~

Migration 0004 grants `USAGE` on `public`, `SELECT/INSERT/UPDATE` on
`oms_orders`, and `SELECT/INSERT` on the append-only event, receipt, and fill
tables. Its RLS policy applies only to `qe_service`; the Rust API remains
responsible for per-user ownership checks. This is a server trust boundary,
not per-user database RLS. Do not expose the runtime connection to clients.

Use `sslmode=require` or `sslmode=verify-full` in both hosted PostgreSQL URLs.
For local development, `QE_DATABASE_URL` can be used for both connections.
The service reads process environment variables and does not load `.env`.

## Environment

Backend:

- `SUPABASE_URL`
- `SUPABASE_PUBLISHABLE_KEY`
- `SUPABASE_DB_URL`
- `SUPABASE_MIGRATOR_DB_URL`
- `QE_CORS_ORIGIN`

Frontend:

- `NEXT_PUBLIC_SUPABASE_URL`
- `NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY`
- `NEXT_PUBLIC_QE_API_URL`

The publishable key is intended for browser use; the database URLs must remain
server-side. Keep `.env` out of source control and never print or paste its
values into logs, issue reports, or test output.

## Local checks and deployment

1. Use a dedicated development/test Supabase project before applying
   migrations or creating test orders. Never use production data for
   verification.
2. Create `qe_service` before the service's first startup, configure both
   database URLs, and apply migrations through the service startup or the
   `oms-admin` migration command.
3. Configure the Supabase Auth email/password provider and the exact dashboard
   origin in `QE_CORS_ORIGIN`.
4. Start the Rust service and frontend. Verify sign-up/sign-in, an
   authenticated order request, and cross-user order isolation.
5. Verify that the runtime role cannot create/alter schema objects and that
   `anon`/`authenticated` cannot query OMS tables through the Data API.

Automated live-project checks are intentionally opt-in and require explicit
development/test markers and dedicated test users. Mocked Auth tests and
local PostgreSQL tests do not prove hosted Supabase connectivity or deployed
role grants.

The ignored `qe-service` live test requires `QE_ENABLE_SUPABASE_LIVE_TESTS` to
equal `I_UNDERSTAND_DEVELOPMENT_PROJECT_ONLY`, `QE_SUPABASE_TEST_ENV` to be
`development` or `test`, and `QE_SUPABASE_TEST_PROJECT_REF` to match the
`SUPABASE_URL` hostname. It also requires both database URLs, the Auth
configuration, `QE_SUPABASE_TEST_USER_A_ACCESS_TOKEN`,
`QE_SUPABASE_TEST_USER_B_ACCESS_TOKEN`,
`QE_SUPABASE_TEST_EXPIRED_ACCESS_TOKEN`,
`QE_SUPABASE_TEST_USER_A_ID`, and `QE_SUPABASE_TEST_USER_B_ID`.

After verifying that the project is dedicated to development/testing, run:

~~~sh
cargo test -p qe-service --test supabase_live -- --ignored --exact \
  dedicated_supabase_auth_database_ownership_and_restart
~~~
