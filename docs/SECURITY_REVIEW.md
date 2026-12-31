# Security Review

## Current implementation review — 2026-12-31

- Bearer tokens are verified by Supabase Auth before protected routes run.
  Missing/malformed/invalid tokens are rejected; Auth transport or server
  failures return `503`, not an unauthenticated fallback.
- OMS ownership is derived from the verified Supabase UUID, not request
  payloads. Mocked Auth, user-isolation and actual-service tests cover the
  local behavior.
- Hosted Postgres uses separate migration and runtime URLs. The runtime role
  is intended to be non-superuser, non-owner and `NOBYPASSRLS`; migration
  0004 grants only OMS table privileges and a server-only policy. Browser
  `anon`/`authenticated` roles receive no OMS table access.
- The runtime policy lets the trusted service role access all OMS rows; per-user
  isolation is enforced in Rust. This is not database-enforced per-user RLS.
- Hosted Supabase grants, Auth behavior and TLS settings have not been
  independently verified against an authorized development/test project. The
  opt-in live test is gated and was not run.
- `QE_MODE=paper` fails closed because durable simulator orchestration is not
  implemented. No real venue order or credential was used.

## Phase 1 review

- `.env`, `.env.*`, build output, virtual environments, and dependency directories are ignored. `.env.example` is explicitly retained and contains only local development database settings.
- No exchange credentials or live trading configuration are present. Service configuration accepts simulation, replay, or paper only; `live` is rejected.
- The frontend receives only a public API base URL and never receives database or exchange credentials.
- Structured logs include bind address and mode, not the database URL.
- npm audit reported 0 vulnerabilities after upgrading to Next.js 16.5.3 and resolving the locked dependency set.
- No dependency connectivity, authentication, or database security review is claimed beyond these foundation checks.

## Baseline findings

- No application code, credentials, configuration, or deployment artifacts were present to review.
- Live trading is not implemented and must remain disabled until explicitly configured and authorized.
- Exchange credentials must not be logged, committed, or exposed to frontend code.
- AI components, if added, must not bypass deterministic risk controls.

No security verification has been performed against an implementation.
