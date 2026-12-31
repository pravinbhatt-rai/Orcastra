use axum::{extract::Extension, http::StatusCode, routing::get, Json, Router};
use qe_oms::{Oms, OrderType, Side, SubmitOrder};
use qe_service::auth::{require_authenticated_user, SupabaseAuth};
use serde_json::json;
use std::{env, net::SocketAddr};
use tokio::net::TcpListener;
use uuid::Uuid;

fn required(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("required live-test variable is missing: {name}"))
}

fn check_required_variables() {
    let names = [
        "QE_ENABLE_SUPABASE_LIVE_TESTS",
        "QE_SUPABASE_TEST_ENV",
        "QE_SUPABASE_TEST_PROJECT_REF",
        "SUPABASE_URL",
        "SUPABASE_PUBLISHABLE_KEY",
        "SUPABASE_DB_URL",
        "SUPABASE_MIGRATOR_DB_URL",
        "QE_SUPABASE_TEST_USER_A_ACCESS_TOKEN",
        "QE_SUPABASE_TEST_USER_B_ACCESS_TOKEN",
        "QE_SUPABASE_TEST_EXPIRED_ACCESS_TOKEN",
        "QE_SUPABASE_TEST_USER_A_ID",
        "QE_SUPABASE_TEST_USER_B_ID",
    ];
    let missing: Vec<_> = names
        .into_iter()
        .filter(|name| env::var_os(name).is_none())
        .collect();
    assert!(
        missing.is_empty(),
        "missing required live-test variables: {}",
        missing.join(", ")
    );
}

async fn auth_endpoint(auth: SupabaseAuth) -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let app = Router::new()
        .route(
            "/whoami",
            get(
                |Extension(user_id): Extension<Uuid>| async move { Json(json!({ "id": user_id })) },
            ),
        )
        .layer(axum::middleware::from_fn_with_state(
            auth,
            require_authenticated_user,
        ));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, server)
}

async fn authenticated_id(client: &reqwest::Client, address: SocketAddr, token: &str) -> Uuid {
    let response = client
        .get(format!("http://{address}/whoami"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    response.json::<serde_json::Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

#[tokio::test]
#[ignore = "manual only; requires an explicitly identified dedicated development/test Supabase project"]
async fn dedicated_supabase_auth_database_ownership_and_restart() {
    check_required_variables();
    assert_eq!(
        required("QE_ENABLE_SUPABASE_LIVE_TESTS"),
        "I_UNDERSTAND_DEVELOPMENT_PROJECT_ONLY"
    );
    assert!(matches!(
        required("QE_SUPABASE_TEST_ENV").as_str(),
        "development" | "test"
    ));

    let project_ref = required("QE_SUPABASE_TEST_PROJECT_REF");
    let supabase_url = required("SUPABASE_URL");
    let parsed_url = url::Url::parse(&supabase_url).unwrap();
    assert!(
        parsed_url
            .host_str()
            .is_some_and(|host| host == format!("{project_ref}.supabase.co")),
        "SUPABASE_URL does not match the explicitly identified test project"
    );

    let auth = SupabaseAuth::new(&supabase_url, &required("SUPABASE_PUBLISHABLE_KEY")).unwrap();
    let (address, server) = auth_endpoint(auth).await;
    let client = reqwest::Client::new();
    let user_a = authenticated_id(
        &client,
        address,
        &required("QE_SUPABASE_TEST_USER_A_ACCESS_TOKEN"),
    )
    .await;
    let user_b = authenticated_id(
        &client,
        address,
        &required("QE_SUPABASE_TEST_USER_B_ACCESS_TOKEN"),
    )
    .await;
    assert_eq!(
        user_a,
        required("QE_SUPABASE_TEST_USER_A_ID")
            .parse::<Uuid>()
            .unwrap()
    );
    assert_eq!(
        user_b,
        required("QE_SUPABASE_TEST_USER_B_ID")
            .parse::<Uuid>()
            .unwrap()
    );
    assert_ne!(user_a, user_b);

    let expired = client
        .get(format!("http://{address}/whoami"))
        .bearer_auth(required("QE_SUPABASE_TEST_EXPIRED_ACCESS_TOKEN"))
        .send()
        .await
        .unwrap();
    assert_eq!(expired.status(), StatusCode::UNAUTHORIZED);
    server.abort();

    let mut oms = Oms::open_with_connections(
        &required("SUPABASE_MIGRATOR_DB_URL"),
        &required("SUPABASE_DB_URL"),
    )
    .await
    .unwrap();
    let client_order_id = format!("qe-live-test-{}", Uuid::new_v4());
    let order = oms
        .submit_for_user(
            SubmitOrder {
                client_order_id,
                venue: "supabase-live-test".into(),
                instrument: "SUPABASETEST".into(),
                side: Side::Buy,
                order_type: OrderType::Limit,
                price: Some(1),
                quantity: 1,
            },
            user_a,
        )
        .await
        .unwrap();

    assert_eq!(oms.get_for_user(user_a, order.id).await.unwrap(), order);
    assert!(matches!(
        oms.get_for_user(user_b, order.id).await,
        Err(qe_oms::OmsError::NotFound)
    ));
    assert!(matches!(
        oms.cancel_for_user(user_b, order.id, "other-user-cancel")
            .await,
        Err(qe_oms::OmsError::NotFound)
    ));
    assert!(!oms
        .list_for_user(user_b, None, 100)
        .await
        .unwrap()
        .iter()
        .any(|candidate| candidate.id == order.id));
    oms.close().await;

    oms = Oms::open_with_connections(
        &required("SUPABASE_MIGRATOR_DB_URL"),
        &required("SUPABASE_DB_URL"),
    )
    .await
    .unwrap();
    assert_eq!(oms.get_for_user(user_a, order.id).await.unwrap(), order);
    oms.close().await;
}
