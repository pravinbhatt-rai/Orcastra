use qe_exchange_sim::{
    Command, Config, DeliveryOutcome, Fault, Market, OmsDelivery, Order, Simulator,
};
use qe_oms::{Oms, OrderType, Side, Status, SubmitOrder};
use uuid::Uuid;

#[tokio::test]
#[ignore = "requires disposable PostgreSQL in QE_OMS_TEST_DATABASE_URL"]
async fn actual_matching_reports_update_persistent_oms() {
    let url = std::env::var("QE_OMS_TEST_DATABASE_URL").unwrap();
    let oms = Oms::open(&url).await.unwrap();
    let venue = format!("simulation-{}", Uuid::new_v4());
    let request = |client: &str, price: Option<i64>| SubmitOrder {
        client_order_id: format!("{venue}-{client}"),
        venue: venue.clone(),
        instrument: "ABC".into(),
        side: Side::Buy,
        order_type: if price.is_some() {
            OrderType::Limit
        } else {
            OrderType::Market
        },
        price,
        quantity: 5,
    };
    let market_order = oms.submit(request("market", None)).await.unwrap();
    let limit_order = oms.submit(request("limit", Some(99))).await.unwrap();
    let mut delivery = OmsDelivery::default();
    delivery.register(1, market_order.id).unwrap();
    delivery.register(2, limit_order.id).unwrap();
    let mut sim = Simulator::new(Config {
        depth_levels: 2,
        ..Config::default()
    })
    .unwrap();
    sim.schedule(
        0,
        Command::Market(Market {
            bid: 99,
            ask: 101,
            bid_quantity: 3,
            ask_quantity: 3,
            volatility_ticks: 0,
        }),
    )
    .unwrap();
    sim.schedule(
        1,
        Command::Submit {
            order: Order {
                id: 1,
                owner: 1,
                side: Side::Buy,
                price: None,
                quantity: 5,
            },
            fault: Fault::OutOfOrder { extra_ms: 10 },
        },
    )
    .unwrap();
    sim.schedule(
        2,
        Command::Submit {
            order: Order {
                id: 2,
                owner: 2,
                side: Side::Buy,
                price: Some(99),
                quantity: 5,
            },
            fault: Fault::DuplicateAck,
        },
    )
    .unwrap();
    let reports = sim.advance(20).unwrap();
    let mut buffered = 0;
    for report in reports {
        if delivery.deliver(&oms, report.report).await.unwrap() == DeliveryOutcome::Buffered {
            buffered += 1;
        }
    }
    assert!(buffered >= 1);
    let filled = oms.get(market_order.id).await.unwrap();
    assert_eq!(filled.status, Status::Filled);
    assert_eq!(filled.filled_quantity, 5);
    assert_eq!(oms.get(limit_order.id).await.unwrap().status, Status::New);

    sim.schedule(
        21,
        Command::Market(Market {
            bid: 97,
            ask: 99,
            bid_quantity: 3,
            ask_quantity: 3,
            volatility_ticks: 0,
        }),
    )
    .unwrap();
    for report in sim.advance(21).unwrap() {
        delivery.deliver(&oms, report.report).await.unwrap();
    }
    assert_eq!(oms.get(limit_order.id).await.unwrap().filled_quantity, 3);
    oms.cancel(limit_order.id, "cancel").await.unwrap();
    sim.schedule(
        22,
        Command::Cancel {
            id: 2,
            fault: Fault::DuplicateAck,
        },
    )
    .unwrap();
    for report in sim.advance(22).unwrap() {
        delivery.deliver(&oms, report.report).await.unwrap();
    }
    let canceled = oms.get(limit_order.id).await.unwrap();
    assert_eq!(canceled.status, Status::Canceled);
    assert_eq!(canceled.filled_quantity, 3);
    let history = oms.history(limit_order.id).await.unwrap();
    assert_eq!(
        history
            .iter()
            .filter(|e| matches!(e.event, qe_oms::Event::Fill { .. }))
            .count(),
        1
    );
    let restarted = Oms::open(&url).await.unwrap();
    assert_eq!(restarted.get(limit_order.id).await.unwrap(), canceled);
}
