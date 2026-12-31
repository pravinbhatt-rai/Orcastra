use qe_oms::{Event, Order, OrderType, RecordedEvent, Side, Status, SubmitOrder};
use std::{
    net::TcpListener,
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};
use uuid::Uuid;

struct Service(Child);

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn unused_address() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().to_string()
}

fn start(address: &str, database: &str, supabase_url: Option<&str>) -> Service {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut command = Command::new(env!("CARGO_BIN_EXE_qe-service"));
    command
        .current_dir(root)
        .env("QE_ENV", "test")
        .env("QE_BIND_ADDR", address)
        .env("QE_MODE", "simulation")
        .env("QE_DATABASE_URL", database)
        .env(
            "SUPABASE_URL",
            supabase_url.unwrap_or("https://project.supabase.co"),
        )
        .env("SUPABASE_PUBLISHABLE_KEY", "test-publishable-key")
        .env_remove("SUPABASE_DB_URL")
        .env_remove("SUPABASE_MIGRATOR_DB_URL")
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    Service(command.spawn().unwrap())
}

async fn mock_supabase() -> (String, tokio::task::JoinHandle<()>) {
    use axum::{routing::get, Json, Router};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().route(
        "/auth/v1/user",
        get(|| async { Json(serde_json::json!({ "id": Uuid::nil() })) }),
    );
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{address}"), task)
}

async fn wait_ready(service: &mut Service, address: &str) -> reqwest::Client {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        reqwest::header::AUTHORIZATION,
        reqwest::header::HeaderValue::from_static("Bearer test-access-token"),
    );
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(1))
        .default_headers(headers)
        .build()
        .unwrap();
    for _ in 0..150 {
        assert!(
            service.0.try_wait().unwrap().is_none(),
            "service exited before readiness"
        );
        if let Ok(response) = client.get(format!("http://{address}/ready")).send().await {
            if response.status().is_success() {
                return client;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("service did not become ready");
}

#[tokio::test]
#[ignore = "requires a dedicated PostgreSQL database in QE_OMS_TEST_DATABASE_URL"]
async fn actual_service_persists_and_recovers_orders() {
    let database = std::env::var("QE_OMS_TEST_DATABASE_URL").unwrap();
    let address = unused_address();
    let base = format!("http://{address}");
    let (supabase_url, auth_server) = mock_supabase().await;
    let mut service = start(&address, &database, Some(&supabase_url));
    let client = wait_ready(&mut service, &address).await;
    assert!(client
        .get(format!("{base}/health"))
        .send()
        .await
        .unwrap()
        .status()
        .is_success());
    assert!(client
        .get(format!("{base}/ready"))
        .send()
        .await
        .unwrap()
        .status()
        .is_success());
    let anonymous = reqwest::Client::new()
        .get(format!("{base}/orders"))
        .send()
        .await
        .unwrap();
    assert_eq!(anonymous.status(), reqwest::StatusCode::UNAUTHORIZED);
    let request = SubmitOrder {
        client_order_id: Uuid::new_v4().to_string(),
        venue: "simulation".into(),
        instrument: "ABC".into(),
        side: Side::Buy,
        order_type: OrderType::Limit,
        price: Some(100),
        quantity: 10,
    };
    let order: Order = client
        .post(format!("{base}/orders"))
        .json(&request)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(order.status, Status::PendingNew);
    let retrieved: Order = client
        .get(format!("{base}/orders/{}", order.id))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(retrieved, order);
    let listed: Vec<Order> = client
        .get(format!("{base}/orders?limit=100"))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(listed.iter().any(|o| o.id == order.id));
    let initial: Vec<RecordedEvent> = client
        .get(format!("{base}/orders/{}/events", order.id))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(initial.len(), 1);

    // Supply a simulated acknowledgement through the existing OMS report interface.
    let oms = qe_oms::Oms::connect(&database).await.unwrap();
    oms.report(
        order.id,
        "test-ack",
        Event::Accepted {
            exchange_order_id: None,
        },
    )
    .await
    .unwrap();
    let canceled: Order = client
        .delete(format!("{base}/orders/{}", order.id))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(canceled.status, Status::PendingCancel);
    drop(service);

    // Damage only the derived snapshot to demonstrate startup replay.
    let pool = sqlx::PgPool::connect(&database).await.unwrap();
    sqlx::query("UPDATE oms_orders SET state='{}'::jsonb WHERE order_id=$1")
        .bind(order.id)
        .execute(&pool)
        .await
        .unwrap();
    let mut restarted = start(&address, &database, Some(&supabase_url));
    let client = wait_ready(&mut restarted, &address).await;
    let restored: Order = client
        .get(format!("{base}/orders/{}", order.id))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(restored, canceled);
    let events: Vec<RecordedEvent> = client
        .get(format!("{base}/orders/{}/events", order.id))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(events.len(), 3);
    assert!(matches!(events[2].event, Event::CancelRequested));

    oms.report(
        order.id,
        "partial",
        Event::Fill {
            fill_id: format!("{}-fill", order.id),
            quantity: 3,
            price: 99,
        },
    )
    .await
    .unwrap();
    drop(restarted);
    let mut after_partial = start(&address, &database, Some(&supabase_url));
    let client = wait_ready(&mut after_partial, &address).await;
    let partial: Order = client
        .get(format!("{base}/orders/{}", order.id))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(partial.id, order.id);
    assert_eq!(partial.status, Status::PendingCancel);
    assert_eq!(partial.filled_quantity, 3);
    oms.report(order.id, "cancel-confirm", Event::CancelConfirmed)
        .await
        .unwrap();
    drop(after_partial);
    let mut after_cancel = start(&address, &database, Some(&supabase_url));
    let client = wait_ready(&mut after_cancel, &address).await;
    let final_order: Order = client
        .get(format!("{base}/orders/{}", order.id))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(final_order.status, Status::Canceled);
    assert_eq!(final_order.filled_quantity, 3);
    let final_events: Vec<RecordedEvent> = client
        .get(format!("{base}/orders/{}/events", order.id))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(final_events.len(), 5);
    drop(after_cancel);
    auth_server.abort();

    // A deliberately incomplete record in this disposable database must
    // prevent startup when history cannot be replayed.
    let orphan = Uuid::new_v4();
    sqlx::query("INSERT INTO oms_orders(order_id,client_order_id,venue,original_request,version,state) VALUES($1,$2,'simulation','{}',1,'{}')")
        .bind(orphan).bind(orphan.to_string()).execute(&pool).await.unwrap();
    assert_startup_failure(&address, &database, "CorruptHistory").await;
    sqlx::query("DELETE FROM oms_orders WHERE order_id=$1")
        .bind(orphan)
        .execute(&pool)
        .await
        .unwrap();
}

async fn assert_startup_failure(address: &str, database: &str, expected: &str) {
    let mut service = start(address, database, None);
    for _ in 0..150 {
        if let Some(status) = service.0.try_wait().unwrap() {
            assert!(!status.success());
            use std::io::Read;
            let mut stderr = String::new();
            service
                .0
                .stderr
                .take()
                .unwrap()
                .read_to_string(&mut stderr)
                .unwrap();
            assert!(
                stderr.contains(expected),
                "expected {expected}, got {stderr}"
            );
            return;
        }
        assert!(tokio::net::TcpStream::connect(address).await.is_err());
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("service did not exit after initialization failure");
}

#[tokio::test]
async fn unavailable_database_prevents_startup() {
    let address = unused_address();
    let database = format!("postgres://{}/unused", unused_address());
    assert_startup_failure(&address, &database, "Oms(Database(").await;
}

#[tokio::test]
#[ignore = "requires a disposable PostgreSQL server with CREATE DATABASE support"]
async fn migration_failure_prevents_startup() {
    let database = std::env::var("QE_OMS_TEST_DATABASE_URL").unwrap();
    let admin = sqlx::PgPool::connect(&database).await.unwrap();
    let name = format!("qe_migration_{}", Uuid::new_v4().simple());
    sqlx::query(&format!("CREATE DATABASE {name}"))
        .execute(&admin)
        .await
        .unwrap();
    let mut url = url::Url::parse(&database).unwrap();
    url.set_path(&name);
    let isolated = url.to_string();
    let pool = sqlx::PgPool::connect(&isolated).await.unwrap();
    sqlx::query("CREATE TABLE oms_orders (id integer)")
        .execute(&pool)
        .await
        .unwrap();
    assert_startup_failure(&unused_address(), &isolated, "Oms(Database(").await;
    let ledger: Option<String> =
        sqlx::query_scalar("SELECT to_regclass('qe_schema_migrations')::text")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        ledger.is_none(),
        "failed migration must roll back its ledger"
    );
    pool.close().await;
    sqlx::query(&format!("DROP DATABASE {name}"))
        .execute(&admin)
        .await
        .unwrap();
    admin.close().await;
}
