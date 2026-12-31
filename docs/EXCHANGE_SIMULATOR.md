# Exchange simulator

`qe-exchange-sim` is a local, deterministic simulation library. It uses the
existing C++ price-time matching engine through a private C ABI bridge and
maps reports to the PostgreSQL OMS through `OmsDelivery`. It never connects to
a real exchange. The service does not automatically start a simulator or
route HTTP orders to one. Callers explicitly construct and drive it.

## Driving a scenario

Create a `Simulator` with a `Config`, schedule `Command::Market`,
`Command::Submit` and `Command::Cancel` inputs, then call `advance` with
a nondecreasing virtual time in milliseconds. Deliver returned reports in
their returned order. Inputs scheduled at the same time execute in insertion
order. Execution delay applies to submitted commands; acknowledgement delay
applies to acknowledgements. A seed of zero uses a fixed nonzero seed.
The same configuration, initial state, scheduled inputs and seed reproduce
the same deliveries. A new simulator starts with an empty book.

For OMS integration, submit the order to `Oms`, register its UUID with
`OmsDelivery::register` under the simulator order ID, and pass each
`Delivery.report` to `OmsDelivery::deliver`. The bridge buffers fills and
cancellations received before acceptance, and uses stable report keys for
OMS deduplication. Exchange errors are returned to the caller for handling.
The caller must retain the mapping and replay inputs/deliveries to recover
the simulator and its in-memory buffer after a restart. The current service
does not provide that durable run journal or a paper-trading HTTP path. Use a unique venue
namespace per simulation run because exchange order IDs are scoped by venue.
OMS timestamps and UUIDs are generated independently of virtual time.

## Market and execution assumptions

One simulator represents one instrument. Prices are positive integer ticks
and quantities are integer lots. Each market update replaces synthetic
liquidity at up to `depth_levels` on both sides, spaced by
`level_step_ticks`. The specified quantity is available at each level.
Client orders resting at the same price retain their FIFO position ahead of
newly inserted synthetic liquidity. This is an explicit modeling assumption;
public L2 data cannot establish exact individual queue positions.

Market orders execute immediately against available liquidity and cancel
any remainder. Limit orders rest until filled or canceled. Matching uses
the existing engine's price-time and self-trade prevention rules. Synthetic
quotes may execute resting client orders when a new quote crosses them.
Spread and reference prices come from each input. Seeded uniform integer
jitter shifts both sides by up to `volatility_ticks`. Consumed taker lots
shift the next quote's corresponding side by one tick per
`impact_lots_per_tick`; this simplified impact is reset on quote refresh.
Depth depletion persists until a new market update. There is no hidden
liquidity, auction, funding, exchange-specific matching rule or calibrated
market-impact model.

Fill reports include maker/taker fees rounded upward to an integer tick-lot
unit and signed slippage in ticks relative to the opposite quote at order
submission. Positive slippage is adverse. These costs are available in
simulator reports; the current OMS stores fill price and quantity but does
not persist fee or slippage fields. A downstream accounting ledger must
retain reports if those costs are needed durably.

## Faults

`Reject` rejects a submission or returns a cancel error. `RateLimit` and
`Unavailable` return exchange errors without executing the command.
`Disconnect` makes commands fail until its virtual-time deadline.
`DelayAck` and `OutOfOrder` delay acknowledgements while fills may arrive
first. `DuplicateAck` emits a second acknowledgement. A partial fill can
be followed by a cancel command. Errors do not imply an OMS terminal state.

## Verification

Run `cargo test -p qe-exchange-sim` for deterministic scenarios. With a
disposable PostgreSQL database in `QE_OMS_TEST_DATABASE_URL`, run
`cargo test -p qe-exchange-sim --test oms -- --ignored` for the persistent
OMS integration scenario. The database role needs migration permissions.
