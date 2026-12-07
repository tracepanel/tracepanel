//! The Agent page's API: the sessions the MCP server recorded (`api/agent/sessions`), one session's calls with the
//! traces they named, and the files a session's `report` wrote, served from the store's `reports/` and from nowhere
//! else.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use serde_json::{Value, json};
use tower::ServiceExt;
use tracepanel_protocol::{Activity, Received};
use tracepanel_store_local::{AgentCall, AgentSession, Reader, Store};

async fn get(router: &axum::Router, uri: &str) -> (StatusCode, String, String) {
    let request = Request::get(uri).body(Body::empty()).unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let kind = response
        .headers()
        .get(header::CONTENT_TYPE)
        .map(|kind| kind.to_str().unwrap().to_owned())
        .unwrap_or_default();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, kind, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn sessions_their_calls_and_their_report_files() {
    let dir = std::env::temp_dir().join(format!("tracepanel-server-agent-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = tracepanel_store_local::path_in(&dir);
    let doc = json!({
        "id": "01M4GPC1BHG83SW8X460V23TM0", "kind": "http", "name": "GET /", "start": 5, "duration": 10,
        "status": "ok", "attrs": {"service.name": "shop"}, "spans": [], "logs": [], "errors": [], "links": [],
        "issues": [],
    });
    Store::open(&path)
        .unwrap()
        .write(&[Received {
            trace: serde_json::from_value(doc.clone()).unwrap(),
            doc: doc.to_string(),
        }])
        .unwrap();
    let reader = Reader::new(&path);
    let session = AgentSession {
        id: "19a3f2c4e1b-5f3a".into(),
        client: "claude-code".into(),
        client_version: "2.1.3".into(),
        transport: "stdio".into(),
        project: "shop".into(),
    };
    let call = AgentCall {
        tool: "request".into(),
        args: json!({"path": "/"}),
        ok: true,
        summary: "GET / → 200 · 0.0 ms".into(),
        detail: json!({"method": "GET", "status": 200}),
        made: vec!["01M4GPC1BHG83SW8X460V23TM0".into()],
        time: 7,
        duration: 3,
        ..AgentCall::default()
    };
    reader.record_call(&session, &call).unwrap();
    let folder = dir.join("reports").join("2026-12-06-fix");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("report.md"), "## Fix\n").unwrap();
    std::fs::write(folder.join("fix-after.html"), "<!doctype html>").unwrap();
    std::fs::write(dir.join("agent.token"), "secret").unwrap();
    let router = tracepanel_server::router(Reader::new(&path), Activity::default());

    let (status, _, listed) = get(&router, "/api/agent/sessions").await;
    let (_, _, one) = get(&router, "/api/agent/sessions/19a3f2c4e1b-5f3a").await;
    let one: Value = serde_json::from_str(&one).unwrap();
    let (missing, _, _) = get(&router, "/api/agent/sessions/nope").await;
    let (made, _, traces) = get(&router, "/api/traces?q=by%3Aagent").await;
    let traces: Value = serde_json::from_str(&traces).unwrap();

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        serde_json::from_str::<Value>(&listed).unwrap(),
        json!({"sessions": [{
            "id": "19a3f2c4e1b-5f3a", "client": "claude-code", "client_version": "2.1.3", "transport": "stdio",
            "project": "shop", "started": 7, "last_seen": 7,
            "counts": {
                "calls": 1, "requests": 1, "checks_passed": 0, "checks_failed": 0, "reports": 0, "notes": 0,
                "refused": 0,
            },
        }]})
    );
    assert_eq!(
        one["calls"],
        json!([{
            "id": 1, "time": 7, "duration": 3, "tool": "request", "args": {"path": "/"}, "ok": true, "verdict": null,
            "summary": "GET / → 200 · 0.0 ms", "detail": {"method": "GET", "status": 200},
            "traces": ["01M4GPC1BHG83SW8X460V23TM0"],
        }])
    );
    assert_eq!(one["traces"]["01M4GPC1BHG83SW8X460V23TM0"]["agent"], true);
    assert_eq!(missing, StatusCode::NOT_FOUND);
    assert_eq!(made, StatusCode::OK);
    assert_eq!(traces["traces"][0]["id"], "01M4GPC1BHG83SW8X460V23TM0");

    assert_eq!(
        get(&router, "/api/agent/files/reports/2026-12-06-fix/report.md").await,
        (
            StatusCode::OK,
            "text/plain; charset=utf-8".into(),
            "## Fix\n".into()
        )
    );
    assert_eq!(
        get(
            &router,
            "/api/agent/files/reports/2026-12-06-fix/fix-after.html"
        )
        .await,
        (
            StatusCode::OK,
            "text/html; charset=utf-8".into(),
            "<!doctype html>".into()
        )
    );
    // Nothing of the store's directory but its reports: not the token, not a way up.
    for path in [
        "agent.token",
        "reports/../agent.token",
        "reports/2026-12-06-fix/../../agent.token",
        "reports/..%2Fagent.token",
        "reports/2026-12-06-fix/missing.html",
    ] {
        let (status, ..) = get(&router, &format!("/api/agent/files/{path}")).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
