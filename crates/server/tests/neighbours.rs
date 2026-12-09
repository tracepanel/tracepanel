//! Another project's agent on this machine served a call of this one's app: asked by the W3C ids the call carried,
//! with the token its registry entry gives, it names its trace, and the call's relations list it with its console.
//! Its trace's own calls a third project served are asked about in turn, down the chain.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;
use tracepanel_protocol::{Activity, Received};
use tracepanel_store_local::{Reader, Store};

const W3C_TRACE: &str = "4bf92f3577b34da6a3ce929d0e0e4736";
const W3C_SPAN: &str = "00f067aa0ba902b7";
/// The orders service's call to the payments service.
const W3C_PAYMENT: &str = "00f067aa0ba902c8";

fn received(doc: Value) -> Received {
    Received {
        trace: serde_json::from_value(doc.clone()).unwrap(),
        doc: doc.to_string(),
    }
}

/// The shop's request, calling the orders service with the W3C ids.
fn caller() -> Received {
    received(json!({
        "id": "01M4R1ER9RWER0QHV07BJDSZ7A", "kind": "http", "name": "POST /checkout", "start": 0, "duration": 50,
        "status": "ok", "attrs": {"service.name": "shop", "w3c.trace_id": W3C_TRACE},
        "logs": [], "errors": [], "links": [], "issues": [],
        "spans": [
            {"id": "R", "parent_id": null, "kind": "http", "name": "POST /checkout", "start": 0, "duration": 50,
             "status": "ok", "attrs": {}},
            {"id": "C", "parent_id": "R", "kind": "http.client", "name": "POST orders/orders", "start": 5,
             "duration": 30, "status": "ok", "attrs": {"http.method": "POST", "server.address": "127.0.0.1",
             "server.port": 9100, "url.full": "http://127.0.0.1:9100/orders", "w3c.span_id": W3C_SPAN}},
        ],
    }))
}

/// The orders service's request that served it, in its own project's store: it calls the payments service.
fn callee() -> Received {
    received(json!({
        "id": "01M4R1ER9RWER0QHV07BJDSZ7B", "kind": "http", "name": "POST /orders", "start": 10, "duration": 20,
        "status": "ok", "attrs": {"service.name": "orders", "w3c.trace_id": W3C_TRACE, "w3c.parent_span_id": W3C_SPAN,
                                  "http.method": "POST", "http.path": "/orders", "http.route": "/orders"},
        "logs": [], "errors": [], "links": [], "issues": [],
        "spans": [
            {"id": "R", "parent_id": null, "kind": "http", "name": "POST /orders", "start": 10, "duration": 20,
             "status": "ok", "attrs": {}},
            {"id": "P", "parent_id": "R", "kind": "http.client", "name": "POST payments/pay", "start": 12,
             "duration": 10, "status": "ok", "attrs": {"http.method": "POST", "server.address": "127.0.0.1",
             "server.port": 9200, "url.full": "http://127.0.0.1:9200/pay", "w3c.span_id": W3C_PAYMENT}},
        ],
    }))
}

/// The payments service's request that served the orders service's call, in a third project's store.
fn payment() -> Received {
    received(json!({
        "id": "01M4R1ER9RWER0QHV07BJDSZ7C", "kind": "http", "name": "POST /pay", "start": 14, "duration": 6,
        "status": "ok", "attrs": {"service.name": "payments", "w3c.trace_id": W3C_TRACE,
                                  "w3c.parent_span_id": W3C_PAYMENT, "http.method": "POST", "http.path": "/pay",
                                  "http.route": "/pay"},
        "logs": [], "errors": [], "links": [], "issues": [],
        "spans": [{"id": "R", "parent_id": null, "kind": "http", "name": "POST /pay", "start": 14, "duration": 6,
                   "status": "ok", "attrs": {}}],
    }))
}

/// An agent serving the console of the store at `path`, registered as a neighbour: its console.
async fn neighbour(
    cache: &std::path::Path,
    name: &str,
    path: &std::path::Path,
    token: &str,
) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let console = format!("http://{}/", listener.local_addr().unwrap());
    let agent = tracepanel_server::router(Reader::new(path), Activity::default());
    tokio::spawn(axum::serve(listener, agent).into_future());
    std::fs::create_dir_all(cache.join("agents")).unwrap();
    std::fs::write(
        cache.join("agents").join(format!("{name}.json")),
        json!({"pid": std::process::id(), "dir": path.parent().unwrap(), "console": console, "token": token})
            .to_string(),
    )
    .unwrap();
    console
}

fn store(name: &str, traces: &[Received]) -> std::path::PathBuf {
    let dir = std::env::temp_dir()
        .join(format!(
            "tracepanel-neighbours-{}-{name}",
            std::process::id()
        ))
        .join(".tracepanel");
    let _ = std::fs::remove_dir_all(&dir);
    let path = tracepanel_store_local::path_in(&dir);
    Store::open(&path).unwrap().write(traces).unwrap();
    path
}

async fn get(router: &axum::Router, uri: &str) -> (StatusCode, Value) {
    let response = router
        .clone()
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

#[tokio::test]
async fn a_call_another_projects_app_served_is_listed_with_that_projects_console() {
    let cache = std::env::temp_dir().join(format!(
        "tracepanel-neighbours-cache-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&cache);
    // SAFETY: the other test of this file reads no environment: its call is answered in its own store.
    unsafe { std::env::set_var("TRACEPANEL_CACHE_DIR", &cache) };
    let token = tracepanel_server::neighbors::token();
    tracepanel_server::identify(token.clone(), "http://127.0.0.1:1/".to_owned());

    // The orders and payments projects' agents, each serving its console, registered as neighbours.
    let orders = store("orders", &[callee()]);
    let console = neighbour(&cache, "orders", &orders, &token).await;
    let payments = store("payments", &[payment()]);
    let payments_console = neighbour(&cache, "payments", &payments, &token).await;

    let shop = tracepanel_server::router(
        Reader::new(&store("shop", &[caller()])),
        Activity::default(),
    );
    let (status, related) = get(&shop, "/api/traces/01M4R1ER9RWER0QHV07BJDSZ7A/related").await;
    let (_, chain) = get(&shop, "/api/traces/01M4R1ER9RWER0QHV07BJDSZ7A/chain").await;
    let orders_agent = tracepanel_server::router(Reader::new(&orders), Activity::default());
    let (refused, _) = get(
        &orders_agent,
        &format!("/api/w3c?trace={W3C_TRACE}&span={W3C_SPAN}"),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let remote = &related["remote_calls"];
    assert_eq!(remote.as_array().map(Vec::len), Some(1), "{related}");
    assert_eq!(remote[0]["span_id"], "C");
    assert_eq!(remote[0]["trace"]["id"], "01M4R1ER9RWER0QHV07BJDSZ7B");
    assert_eq!(remote[0]["console"], console.as_str());
    assert_eq!(
        remote[0]["project"],
        format!("tracepanel-neighbours-{}-orders", std::process::id())
    );
    // The whole trace comes too, for the call tree to open under the call, and not in the list of calls.
    assert_eq!(remote[0].get("detail"), None);
    assert_eq!(
        related["call_traces"]["01M4R1ER9RWER0QHV07BJDSZ7B"]["id"],
        "01M4R1ER9RWER0QHV07BJDSZ7B"
    );
    assert_eq!(
        related["call_traces"]["01M4R1ER9RWER0QHV07BJDSZ7B"]["spans"][0]["name"],
        "POST /orders"
    );
    // The payments trace that served the orders service's call, asked of the agents in turn: under that call.
    assert_eq!(remote[0].get("calls"), None);
    assert_eq!(
        remote[0]["remote_calls"],
        json!([{
            "span_id": "P",
            "trace": related["remote_calls"][0]["remote_calls"][0]["trace"],
            "console": payments_console,
            "project": format!("tracepanel-neighbours-{}-payments", std::process::id()),
        }])
    );
    assert_eq!(
        remote[0]["remote_calls"][0]["trace"]["id"],
        "01M4R1ER9RWER0QHV07BJDSZ7C"
    );
    assert_eq!(
        related["call_traces"]["01M4R1ER9RWER0QHV07BJDSZ7C"]["spans"][0]["name"],
        "POST /pay"
    );
    // The chain the same: three projects, each trace under the call it served.
    let traces: Vec<Value> = chain["traces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|trace| json!([trace["id"], trace["parent"], trace["via"], trace["level"]]))
        .collect();
    assert_eq!(
        traces,
        [
            json!(["01M4R1ER9RWER0QHV07BJDSZ7A", null, null, 0]),
            json!([
                "01M4R1ER9RWER0QHV07BJDSZ7B",
                "01M4R1ER9RWER0QHV07BJDSZ7A",
                "C",
                1
            ]),
            json!([
                "01M4R1ER9RWER0QHV07BJDSZ7C",
                "01M4R1ER9RWER0QHV07BJDSZ7B",
                "P",
                2
            ]),
        ]
    );
    assert_eq!(chain["capped"], false);
    // Without the registry's token, a neighbour says nothing.
    assert_eq!(refused, StatusCode::FORBIDDEN);
    let _ = std::fs::remove_dir_all(&cache);
}

#[tokio::test]
async fn a_call_another_app_of_this_project_served_comes_whole() {
    let both = tracepanel_server::router(
        Reader::new(&store("both", &[caller(), callee()])),
        Activity::default(),
    );

    let (status, related) = get(&both, "/api/traces/01M4R1ER9RWER0QHV07BJDSZ7A/related").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(related["calls"][0]["id"], "01M4R1ER9RWER0QHV07BJDSZ7B");
    assert_eq!(
        related["call_traces"]["01M4R1ER9RWER0QHV07BJDSZ7B"]["spans"][0]["name"],
        "POST /orders"
    );
}
