# Known Limitations

- Market data supports Binance Spot public streams and ASCII alphanumeric symbols. Instrument rules are loaded at startup.
- Gateway snapshots are limited to the exchange default depth. Reconstructed books cannot guarantee completeness outside the snapshot range.
- Events and metrics are process local. There is no durable event delivery or external metrics exporter.
- Market data recovery has controlled integration coverage and a short live smoke test. Long duration behavior has not been measured.
- The local matching core is implemented. Order management services, execution orchestration, risk, portfolio, paper trading and live exchange order submission remain unimplemented.
- The Rust health service does not connect to PostgreSQL. The database container and initial migration were verified separately.
- Hosted GitHub Actions execution remains unverified until the workflow runs on a GitHub repository.
- The workspace has no Git metadata, so history and tracked-file status cannot be inspected.

- L2 reconstruction cannot identify individual orders or separate cancellations from executions. OFI is computed per aggregated quote observation.
- A consumer that independently invalidates a book needs a fresh snapshot. There is no reverse resnapshot request interface yet.
- Book metrics use floating point for derived values; exact levels remain integer units. The CLI is a local JSON-lines process.
- Accepted order IDs are retained for the matching engine lifetime. Memory retention and persistence require further design for long-running deployment.
- Matching is single-writer, with no Rust integration or live routing. Allocation failure is not transactional.
- OMS HTTP handlers are unbound and authenticated access is incomplete. The foundation service does not expose them.
- OMS amendments are local only. External venue reconciliation and matching-engine integration remain unimplemented.
