//! A trace shared as one HTML file: the console's Share asks the agent for it (`POST api/snapshot/{id}`), and the MCP
//! server's `report` writes the same file (`snapshot_file`).

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use base64::Engine;
use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;
use tower::ServiceExt;
use tracepanel_protocol::{Activity, Batch, Thresholds};
use tracepanel_store_local::{Reader, Store};

const N_PLUS_ONE: &str = "01M4GPC1BHG83SW8X460V23TM0";

fn store() -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("tracepanel-server-snapshot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let doc: Value = serde_json::from_str(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../schema/examples/python-django-n-plus-one.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let batch = Batch {
        frame: serde_json::to_vec(&vec![doc]).unwrap(),
        max_traces: Some(1000),
        thresholds: Thresholds::default(),
    };
    let mut traces = batch.decode().unwrap();
    for trace in &mut traces {
        tracepanel_analysis::apply(trace, &batch.thresholds);
    }
    let path = tracepanel_store_local::path_in(&dir);
    Store::open(&path).unwrap().write(&traces).unwrap();
    path
}

async fn post(router: &axum::Router, uri: &str, body: Value) -> (StatusCode, String, String) {
    let request = Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let kind = response.headers()[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .to_owned();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, kind, String::from_utf8(body.to_vec()).unwrap())
}

/// The snapshot a file carries, unpacked, its time of making named.
fn carried(file: &str) -> Value {
    let start = file.find("id=\"tracepanel-snapshot\">").unwrap() + 25;
    let end = start + file[start..].find("</script>").unwrap();
    let parts: Value = serde_json::from_str(&file[start..end]).unwrap();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(parts["data"].as_str().unwrap())
        .unwrap();
    let mut data = String::new();
    flate2::read::GzDecoder::new(&bytes[..])
        .read_to_string(&mut data)
        .unwrap();
    let mut snapshot: Value = serde_json::from_str(&data).unwrap();
    snapshot["created"] = json!("<created>");
    snapshot
}

/// A file without its packed snapshot: the console and the loader around it.
fn without_data(file: &str) -> String {
    let start = file.find("\"data\":\"").unwrap();
    let end = start + file[start..].find("\",\"js\"").unwrap();
    format!("{}{}", &file[..start], &file[end..])
}

#[tokio::test]
async fn share_gets_the_file_the_mcp_report_writes() {
    let path = store();
    let reader = Reader::new(&path);
    let router = tracepanel_server::router(Reader::new(&path), Activity::default());
    let plans = json!({format!("{N_PLUS_ONE}/S1"): {"plan": "SCAN blog_post"}});

    let (status, kind, shared) = post(
        &router,
        &format!("/api/snapshot/{N_PLUS_ONE}"),
        json!({"values": false}),
    )
    .await;
    let (_, _, with_values) = post(
        &router,
        &format!("/api/snapshot/{N_PLUS_ONE}"),
        json!({"values": true, "plans": plans}),
    )
    .await;
    let (_, _, plans_without_values) = post(
        &router,
        &format!("/api/snapshot/{N_PLUS_ONE}"),
        json!({"values": false, "plans": plans}),
    )
    .await;
    let written = tracepanel_server::snapshot_file(
        &reader,
        N_PLUS_ONE,
        false,
        None,
        &tracepanel_store_local::no_remote,
    )
    .unwrap()
    .unwrap();

    assert_eq!(
        (status, kind.as_str()),
        (StatusCode::OK, "text/html; charset=utf-8")
    );
    assert!(shared.contains("<title>GET / · Tracepanel snapshot</title>"));
    // One builder: the same file, but for the moment it was made.
    assert_eq!(without_data(&shared), without_data(&written));
    assert_eq!(carried(&shared), carried(&written));

    assert_eq!(
        (&carried(&shared)["values"], carried(&shared).get("plans")),
        (&json!(false), None)
    );
    assert_eq!(
        (
            &carried(&with_values)["values"],
            &carried(&with_values)["plans"]
        ),
        (&json!(true), &plans)
    );
    assert_eq!(
        carried(&plans_without_values).get("plans"),
        None,
        "plans only with values"
    );

    let (missing, _, _) = post(
        &router,
        "/api/snapshot/01M4GPC1BHG83SW8X460V23TZZ",
        json!({}),
    )
    .await;
    assert_eq!(missing, StatusCode::NOT_FOUND);
}
