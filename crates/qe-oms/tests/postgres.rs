use qe_oms::{Event, Oms, OmsError, OrderType, Side, Status, SubmitOrder};
use sqlx::PgPool;
use uuid::Uuid;

fn request(prefix: &str) -> SubmitOrder {
    SubmitOrder {
        client_order_id: format!("{prefix}-client"),
        venue: "simulation".into(),
        instrument: format!("{prefix}-ABC"),
        side: Side::Buy,
        order_type: OrderType::Limit,
        price: Some(100),
        quantity: 10,
    }
}

#[tokio::test]
#[ignore = "requires a dedicated PostgreSQL database in QE_OMS_TEST_DATABASE_URL"]
async fn persistence_idempotency_concurrency_and_recovery() {
    let url = std::env::var("QE_OMS_TEST_DATABASE_URL").expect("dedicated test database URL");
    let oms = Oms::connect(&url).await.unwrap();
    oms.migrate().await.unwrap();
    oms.migrate().await.unwrap();
    let prefix = Uuid::new_v4().to_string();
    let req = request(&prefix);
    let (a, b) = tokio::join!(oms.submit(req.clone()), oms.submit(req.clone()));
    let order = a.unwrap();
    assert_eq!(order.id, b.unwrap().id);
    let mut conflicting = req.clone();
    conflicting.quantity = 11;
    assert!(matches!(
        oms.submit(conflicting).await,
        Err(OmsError::Conflict)
    ));
    let id = order.id;
    let accepted = Event::Accepted {
        exchange_order_id: None,
    };
    assert_eq!(
        oms.report(id, "ack", accepted.clone())
            .await
            .unwrap()
            .status,
        Status::New
    );
    assert_eq!(
        oms.report(id, "ack", accepted.clone())
            .await
            .unwrap()
            .version,
        2
    );
    assert_eq!(
        oms.report(id, "ack-again", accepted).await.unwrap().version,
        2
    );
    let fill = Event::Fill {
        fill_id: "fill-1".into(),
        quantity: 3,
        price: 99,
    };
    let mut tasks = Vec::new();
    for i in 0..12 {
        let oms = oms.clone();
        let fill = fill.clone();
        tasks.push(tokio::spawn(async move {
            oms.report(id, &format!("fill-report-{i}"), fill).await
        }));
    }
    for task in tasks {
        task.await.unwrap().unwrap();
    }
    assert_eq!(oms.get(id).await.unwrap().filled_quantity, 3);
    assert!(matches!(
        oms.report(
            id,
            "conflict",
            Event::Fill {
                fill_id: "fill-1".into(),
                quantity: 4,
                price: 99
            }
        )
        .await,
        Err(OmsError::Conflict)
    ));
    let mut second = req.clone();
    second.client_order_id.push_str("-2");
    let second = oms.submit(second).await.unwrap();
    oms.report(
        second.id,
        "ack",
        Event::Accepted {
            exchange_order_id: None,
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        oms.report(second.id, "fill", fill).await,
        Err(OmsError::Conflict)
    ));
    let amended = oms.amend(id, "amend-1", 12, Some(100)).await.unwrap();
    assert_eq!(amended.remaining_quantity, 9);
    assert_eq!(
        oms.cancel(id, "cancel-1").await.unwrap().status,
        Status::PendingCancel
    );
    oms.report(
        id,
        "fill-final",
        Event::Fill {
            fill_id: "fill-2".into(),
            quantity: 9,
            price: 100,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        oms.report(id, "late-cancel", Event::CancelConfirmed)
            .await
            .unwrap()
            .status,
        Status::Filled
    );
    let before = oms.get(id).await.unwrap();
    let history = oms.history(id).await.unwrap();
    assert_eq!(history.len() as i64, before.version);
    assert_eq!(
        history
            .iter()
            .filter(|e| matches!(e.event, Event::Fill { .. }))
            .count(),
        2
    );
    let mut race_request = req.clone();
    race_request.client_order_id.push_str("-race");
    race_request.quantity = 1;
    let race = oms.submit(race_request).await.unwrap();
    oms.report(
        race.id,
        "ack",
        Event::Accepted {
            exchange_order_id: None,
        },
    )
    .await
    .unwrap();
    oms.cancel(race.id, "cancel").await.unwrap();
    let (fill_result, cancel_result) = tokio::join!(
        oms.report(
            race.id,
            "fill",
            Event::Fill {
                fill_id: "race-fill".into(),
                quantity: 1,
                price: 100
            }
        ),
        oms.report(race.id, "cancel-confirmed", Event::CancelConfirmed)
    );
    cancel_result.unwrap();
    let final_race = oms.get(race.id).await.unwrap();
    match final_race.status {
        Status::Filled => assert!(fill_result.is_ok()),
        Status::Canceled => assert!(matches!(fill_result, Err(OmsError::Transition(_)))),
        other => panic!("unexpected race outcome: {other:?}"),
    }
    let pool = PgPool::connect(&url).await.unwrap();
    assert!(
        sqlx::query("UPDATE oms_order_events SET occurred_at_ms=0 WHERE order_id=$1")
            .bind(id)
            .execute(&pool)
            .await
            .is_err()
    );
    sqlx::query("UPDATE oms_orders SET state='{}'::jsonb WHERE order_id=$1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let restarted = Oms::connect(&url).await.unwrap();
    assert!(restarted.recover().await.unwrap() >= 2);
    assert_eq!(restarted.get(id).await.unwrap(), before);
    assert_eq!(restarted.history(id).await.unwrap(), history);
    assert!(restarted
        .list(None, 10)
        .await
        .unwrap()
        .iter()
        .any(|o| o.id == id));
    assert!(restarted.list(None, 0).await.is_err());
    let candidates = restarted
        .reconciliation_candidates(None, 100)
        .await
        .unwrap();
    assert!(candidates.iter().any(|o| o.id == second.id));
    assert!(!candidates.iter().any(|o| o.id == id));

    use axum::{
        body::{to_bytes, Body},
        http::{Request, StatusCode},
    };
    use tower::ServiceExt;
    let routes = qe_oms::order_routes(restarted.clone());
    let response = routes
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/orders/{id}/history"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 1_000_000).await.unwrap();
    let events: Vec<qe_oms::RecordedEvent> = serde_json::from_slice(&body).unwrap();
    assert_eq!(events, history);
    let response = routes.clone().oneshot(Request::builder().method("POST").uri("/orders")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"client_order_id":"bad","venue":"sim","instrument":"ABC","side":"buy","order_type":"limit","price":100,"quantity":0}"#)).unwrap()).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let response = routes
        .clone()
        .oneshot(
            Request::builder()
                .uri("/orders?limit=0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let http_request = request(&format!("{prefix}-http"));
    let response = routes
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/orders")
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_vec(&http_request).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 1_000_000).await.unwrap();
    let created: qe_oms::Order = serde_json::from_slice(&body).unwrap();
    restarted
        .report(
            created.id,
            "ack",
            Event::Accepted {
                exchange_order_id: None,
            },
        )
        .await
        .unwrap();
    let response = routes
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/orders/{}/cancel", created.id))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"key":"cancel-http"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let response = routes
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/orders/{}", created.id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let response = routes
        .clone()
        .oneshot(
            Request::builder()
                .uri("/orders?limit=100")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let response = routes
        .oneshot(
            Request::builder()
                .uri("/orders/not-a-uuid")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}
