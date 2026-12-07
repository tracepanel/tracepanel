//! The console from another machine: refused without the agent's token, served with it (`Authorization: Bearer`, or
//! the cookie its one-time `?token=` link sets). This machine needs none, as before.

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use serde_json::{Value, json};
use std::net::SocketAddr;
use tower::ServiceExt;
use tracepanel_protocol::Activity;
use tracepanel_protocol::access::Access;
use tracepanel_store_local::{Reader, Store};

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

/// The console on port 7702, as served to `peer`, for an agent with `token`.
fn console(name: &str, peer: &str, token: Option<&str>) -> axum::Router {
    let dir = std::env::temp_dir().join(format!("tracepanel-remote-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = tracepanel_store_local::path_in(&dir);
    Store::open(&path).unwrap();
    let access = token.map(Access::with_token).unwrap_or_default();
    let router = tracepanel_server::router(Reader::new(&path), Activity::default());
    let peer: SocketAddr = peer.parse().unwrap();
    tracepanel_server::access::guarded(router, access, 7702)
        .layer(axum::Extension(ConnectInfo(peer)))
}

/// Status, the headers asked for, and the body (JSON when it is).
async fn get(
    router: &axum::Router,
    uri: &str,
    headers: &[(&str, &str)],
    want: &[header::HeaderName],
) -> (StatusCode, Vec<Option<String>>, Value) {
    let mut request = Request::get(uri);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let found = want
        .iter()
        .map(|name| {
            response
                .headers()
                .get(name)
                .map(|value| value.to_str().unwrap().to_owned())
        })
        .collect();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let body = serde_json::from_slice(&body)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned()));
    (status, found, body)
}

const ASKS: &str = "This Tracepanel console answers other machines only with the agent's token, the one in agent.token \
                    in its store directory: open this address once with ?token=<token>, or send Authorization: \
                    Bearer <token>.";

#[tokio::test]
async fn another_machine_without_the_token_is_refused() {
    let console = console("refused", "172.17.0.5:50000", Some(TOKEN));

    assert_eq!(
        get(&console, "/api/counts", &[], &[header::WWW_AUTHENTICATE]).await,
        (
            StatusCode::UNAUTHORIZED,
            vec![Some("Bearer".into())],
            json!({"error": ASKS}),
        )
    );

    let wrong = format!("Bearer {}", "f".repeat(32));
    assert_eq!(
        get(&console, "/api/counts", &[("authorization", &wrong)], &[]).await,
        (
            StatusCode::UNAUTHORIZED,
            vec![],
            json!({"error": "The token sent is not this agent's: this Tracepanel console takes the one in \
                              agent.token in its store directory (open this address once with ?token=<token>, or \
                              send Authorization: Bearer <token>)."}),
        )
    );

    // The page itself and the browser's traces too.
    let (status, _, body) = get(&console, "/", &[], &[]).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body, ASKS);
    // The MCP server at /mcp: told as an MCP client sends the token, not a browser.
    assert_eq!(
        get(&console, "/mcp", &[], &[header::WWW_AUTHENTICATE]).await,
        (
            StatusCode::UNAUTHORIZED,
            vec![Some("Bearer".into())],
            json!(
                "This Tracepanel MCP server answers other machines only with the agent's token, the one in \
                   agent.token in its store directory: send Authorization: Bearer <token>."
            ),
        )
    );
    let ingest = console
        .clone()
        .oneshot(
            Request::post("/api/ingest")
                .header("content-type", "application/json")
                .body(Body::from("[]"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ingest.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn another_machine_with_the_token_is_served() {
    let console = console("bearer", "172.17.0.5:50000", Some(TOKEN));
    let bearer = format!("Bearer {TOKEN}");

    let (status, _, body) = get(&console, "/api/counts", &[("authorization", &bearer)], &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.is_object(), "{body}");

    let cookie = format!("other=1; tracepanel_token_7702={TOKEN}");
    let (status, _, _) = get(&console, "/api/counts", &[("cookie", &cookie)], &[]).await;
    assert_eq!(status, StatusCode::OK);

    // Another console's cookie (another port) is not this one's.
    let cookie = format!("tracepanel_token_7703={TOKEN}");
    let (status, _, _) = get(&console, "/api/counts", &[("cookie", &cookie)], &[]).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_one_time_link_sets_the_cookie_and_drops_the_token_from_the_address() {
    let console = console("link", "192.168.1.20:50000", Some(TOKEN));
    let want = [header::LOCATION, header::SET_COOKIE, header::CACHE_CONTROL];

    assert_eq!(
        get(
            &console,
            &format!("/traces/01J?token={TOKEN}&tab=sql"),
            &[],
            &want
        )
        .await,
        (
            StatusCode::SEE_OTHER,
            vec![
                Some("/traces/01J?tab=sql".into()),
                Some(format!(
                    "tracepanel_token_7702={TOKEN}; Path=/; HttpOnly; SameSite=Strict"
                )),
                Some("no-store".into()),
            ],
            json!(""),
        )
    );
    assert_eq!(
        get(&console, &format!("/?token={TOKEN}"), &[], &want[..1])
            .await
            .1,
        vec![Some("/".into())]
    );

    // A wrong token in the link sets nothing.
    let (status, headers, _) = get(&console, "/?token=nope", &[], &want[1..2]).await;
    assert_eq!((status, headers), (StatusCode::UNAUTHORIZED, vec![None]));
}

#[tokio::test]
async fn this_machine_needs_no_token_as_before() {
    for peer in ["127.0.0.1:50000", "[::1]:50000"] {
        let console = console("local", peer, Some(TOKEN));
        let (status, _, _) = get(&console, "/api/counts", &[], &[]).await;
        assert_eq!(status, StatusCode::OK, "{peer}");
    }
}

#[tokio::test]
async fn an_agent_without_a_token_answers_this_machine_only() {
    let console = console("local-only", "172.17.0.5:50000", None);
    let bearer = format!("Bearer {TOKEN}");

    assert_eq!(
        get(
            &console,
            "/api/counts",
            &[("authorization", &bearer)],
            &[header::WWW_AUTHENTICATE]
        )
        .await,
        (
            StatusCode::FORBIDDEN,
            vec![None],
            json!({"error": "This Tracepanel console answers this machine only."}),
        )
    );
}
