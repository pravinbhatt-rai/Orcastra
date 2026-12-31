# Known Limitations

- Market data supports Binance Spot public streams and ASCII alphanumeric symbols. Instrument rules are loaded at startup.
- Gateway snapshots are limited to the exchange default depth. Reconstructed books cannot guarantee completeness outside the snapshot range.
- Events and metrics are process local. There is no durable event delivery or external metrics exporter.
- Market data recovery has controlled integration coverage and a short live smoke test. Long duration behavior has not been measured.
- The local matching core is implemented. Order management services, execution orchestration, risk, portfolio, paper trading and live exchange order submission remain unimplemented.
- The service connects to PostgreSQL and applies OMS migrations at startup. A live Supabase project connection has not been tested.
- Hosted GitHub Actions execution remains unverified until the workflow runs on a GitHub repository.
- The workspace has no Git metadata, so history and tracked-file status cannot be inspected.

- L2 reconstruction cannot identify individual orders or separate cancellations from executions. OFI is computed per aggregated quote observation.
- A consumer that independently invalidates a book needs a fresh snapshot. There is no reverse resnapshot request interface yet.
- Book metrics use floating point for derived values; exact levels remain integer units. The CLI is a local JSON-lines process.
- Accepted order IDs are retained for the matching engine lifetime. Memory retention and persistence require further design for long-running deployment.
- Matching is single-writer, with no Rust integration or live routing. Allocation failure is not transactional.
- OMS routes are mounted and require Supabase Auth access tokens. Auth verification and order ownership have local tests, but a live Supabase deployment has not been verified.
- OMS amendments are local only. Real venue integration and matching-engine integration remain unimplemented. Query-only reconciliation is tested with a fake venue.
- Startup records an unresolved-order count. External venue reconciliation remains incomplete.
- Supabase Auth and Postgres credentials must be configured per deployment; no dedicated remote project is configured in this workspace.
- Reconciliation requires an explicit caller and a complete venue fill history. There is no automatic worker.

## Exchange simulation

The simulator is explicitly driven by a caller and is not automatically
connected to the HTTP service. Fee and slippage values are returned in
reports and are not persisted by the OMS. Simulator state and pending report
buffers require replay after restart. Market impact and queue positions are
simplified assumptions. See [Exchange simulator](EXCHANGE_SIMULATOR.md).
