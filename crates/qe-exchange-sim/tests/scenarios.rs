use qe_exchange_sim::{Command, Config, ExchangeError, Fault, Market, Order, Report, Simulator};
use qe_oms::Side;

fn market(bid: i64, ask: i64, quantity: u64, volatility_ticks: u32) -> Command {
    Command::Market(Market {
        bid,
        ask,
        bid_quantity: quantity,
        ask_quantity: quantity,
        volatility_ticks,
    })
}

fn order(id: u64, side: Side, price: Option<i64>, quantity: u64) -> Order {
    Order {
        id,
        owner: id,
        side,
        price,
        quantity,
    }
}

fn submit(id: u64, side: Side, price: Option<i64>, quantity: u64, fault: Fault) -> Command {
    Command::Submit {
        order: order(id, side, price, quantity),
        fault,
    }
}

#[test]
fn depth_slippage_fees_and_impact() {
    let config = Config {
        taker_fee_bps: 100,
        impact_lots_per_tick: 2,
        ..Config::default()
    };
    let mut sim = Simulator::new(config).unwrap();
    sim.schedule(0, market(99, 100, 3, 0)).unwrap();
    sim.schedule(1, submit(1, Side::Buy, None, 5, Fault::None))
        .unwrap();
    let reports = sim.advance(1).unwrap();
    let fills: Vec<_> = reports
        .iter()
        .filter_map(|d| match &d.report {
            Report::Fill {
                price,
                quantity,
                fee_units,
                slippage_ticks,
                ..
            } => Some((*price, *quantity, *fee_units, *slippage_ticks)),
            _ => None,
        })
        .collect();
    assert_eq!(fills, vec![(100, 3, 3, 0), (101, 2, 3, 1)]);
    sim.schedule(2, market(99, 100, 3, 0)).unwrap();
    sim.schedule(3, submit(2, Side::Buy, None, 1, Fault::None))
        .unwrap();
    let reports = sim.advance(3).unwrap();
    assert!(reports.iter().any(|d| matches!(
        d.report,
        Report::Fill {
            price: 102,
            slippage_ticks: 0,
            ..
        }
    )));
}

#[test]
fn resting_fifo_partial_then_cancel() {
    let mut sim = Simulator::new(Config::default()).unwrap();
    sim.schedule(0, market(99, 101, 3, 0)).unwrap();
    sim.schedule(1, submit(1, Side::Buy, Some(99), 2, Fault::None))
        .unwrap();
    sim.schedule(2, submit(2, Side::Buy, Some(99), 5, Fault::None))
        .unwrap();
    // Requoted asks cross the two resting client bids in FIFO order.
    sim.schedule(3, market(97, 99, 3, 0)).unwrap();
    sim.schedule(
        4,
        Command::Cancel {
            id: 2,
            fault: Fault::DuplicateAck,
        },
    )
    .unwrap();
    let reports = sim.advance(4).unwrap();
    let fills: Vec<_> = reports
        .iter()
        .filter_map(|d| match d.report {
            Report::Fill { id, quantity, .. } => Some((id, quantity)),
            _ => None,
        })
        .collect();
    assert_eq!(fills, vec![(1, 2), (2, 1)]);
    assert_eq!(
        reports
            .iter()
            .filter(|d| matches!(d.report, Report::Canceled { id: 2 }))
            .count(),
        2
    );
}

fn scenario(seed: u64) -> Vec<qe_exchange_sim::Delivery> {
    let mut sim = Simulator::new(Config {
        seed,
        execution_delay_ms: 2,
        acknowledgement_delay_ms: 1,
        ..Config::default()
    })
    .unwrap();
    sim.schedule(0, market(1000, 1002, 1, 50)).unwrap();
    sim.schedule(
        1,
        submit(1, Side::Buy, None, 2, Fault::OutOfOrder { extra_ms: 10 }),
    )
    .unwrap();
    sim.schedule(4, market(1000, 1005, 0, 100)).unwrap();
    sim.schedule(5, submit(2, Side::Sell, None, 10, Fault::DuplicateAck))
        .unwrap();
    sim.schedule(8, submit(3, Side::Buy, Some(1000), 1, Fault::Reject))
        .unwrap();
    sim.schedule(9, submit(4, Side::Buy, None, 1, Fault::RateLimit))
        .unwrap();
    sim.schedule(
        10,
        submit(5, Side::Buy, None, 1, Fault::Disconnect { duration_ms: 10 }),
    )
    .unwrap();
    sim.schedule(11, submit(6, Side::Buy, None, 1, Fault::None))
        .unwrap();
    sim.schedule(21, submit(7, Side::Buy, None, 1, Fault::Unavailable))
        .unwrap();
    sim.advance(100).unwrap()
}

#[test]
fn volatility_failures_delays_and_replay() {
    let first = scenario(42);
    assert_eq!(first, scenario(42));
    assert_ne!(first, scenario(43));
    let fill = first
        .iter()
        .position(|d| matches!(d.report, Report::Fill { id: 1, .. }))
        .unwrap();
    let ack = first
        .iter()
        .position(|d| matches!(d.report, Report::Accepted { id: 1 }))
        .unwrap();
    assert!(fill < ack);
    assert!(first
        .iter()
        .any(|d| matches!(d.report, Report::Rejected { id: 3, .. })));
    for (id, error) in [
        (4, ExchangeError::RateLimited),
        (5, ExchangeError::Disconnected),
        (6, ExchangeError::Disconnected),
        (7, ExchangeError::Unavailable),
    ] {
        assert!(first
            .iter()
            .any(|d| d.report == Report::Error { id, error }));
    }
    assert_eq!(
        first
            .iter()
            .filter(|d| matches!(d.report, Report::Accepted { id: 2 }))
            .count(),
        2
    );
}

#[test]
fn illiquidity_and_invalid_inputs() {
    let mut sim = Simulator::new(Config::default()).unwrap();
    sim.schedule(0, market(99, 101, 0, 0)).unwrap();
    sim.schedule(1, submit(1, Side::Buy, None, 10, Fault::None))
        .unwrap();
    sim.schedule(2, submit(2, Side::Buy, Some(-1), 1, Fault::None))
        .unwrap();
    let reports = sim.advance(2).unwrap();
    assert!(reports
        .iter()
        .any(|d| d.report == Report::Canceled { id: 1 }));
    assert!(reports.iter().any(|d| matches!(
        d.report,
        Report::Rejected {
            id: 2,
            reason: ExchangeError::Invalid
        }
    )));
    assert!(!reports
        .iter()
        .any(|d| matches!(d.report, Report::Fill { .. })));
    assert!(sim.schedule(1, market(99, 101, 1, 0)).is_err());
    assert!(sim.advance(1).is_err());
    assert!(Simulator::new(Config {
        impact_lots_per_tick: 0,
        ..Config::default()
    })
    .is_err());
}
