# Known Limitations

- Market data supports Binance Spot public streams and ASCII alphanumeric symbols. Instrument rules are loaded at startup.
- Gateway snapshots are limited to the exchange default depth. Reconstructed books cannot guarantee completeness outside the snapshot range.
- Events and metrics are process local. There is no durable event delivery or external metrics exporter.
- Market data recovery has controlled integration coverage and a short live smoke test. Long duration behavior has not been measured.
- The local matching core and OMS are implemented. Risk, portfolio, durable paper-trading orchestration and live exchange order submission remain unimplemented.
- Hosted Supabase Auth and database connectivity have not been tested against a dedicated development/test project. Migrations require the migration URL; runtime requires the separately configured `qe_service` role.
- Hosted GitHub Actions execution remains unverified until the workflow runs on a GitHub repository.
- Historical reports state that Git metadata was unavailable at the time they were written; the current workspace has Git metadata.

- L2 reconstruction cannot identify individual orders or separate cancellations from executions. OFI is computed per aggregated quote observation.
- A consumer that independently invalidates a book needs a fresh snapshot. There is no reverse resnapshot request interface yet.
- Book metrics use floating point for derived values; exact levels remain integer units. The CLI is a local JSON-lines process.
- Accepted order IDs are retained for the matching engine lifetime. Memory retention and persistence require further design for long-running deployment.
- Matching is single-writer, with no Rust integration or live routing. Allocation failure is not transactional.
- OMS routes are mounted and require Supabase Auth access tokens. Auth verification and order ownership have local tests, but a live Supabase deployment has not been verified.
- OMS amendments are local only. Real venue integration and service-level matching-engine integration remain unimplemented. Query-only reconciliation is tested with a fake venue.
- Startup records an unresolved-order count. The `qe-oms` library has a bounded reconciliation worker with concurrency, timeouts, retry backoff and graceful shutdown; `qe-service` does not start it because no venue adapter is configured. Backoff state is process-local.
- Supabase Auth and Postgres credentials must be configured per deployment; no dedicated remote project has been authorized for this workspace's live tests.

## Exchange simulation

The simulator is explicitly driven by a caller and is not automatically
connected to the HTTP service. Fee and slippage values are returned in
reports and are not persisted by the OMS. Simulator state and pending report
buffers require replay after restart. No durable run namespace/mapping or
market-data feed is wired to HTTP orders. `QE_MODE=paper` therefore fails
configuration validation. Market impact and queue positions are simplified
assumptions. See [Exchange simulator](EXCHANGE_SIMULATOR.md).
