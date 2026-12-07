//! The console as served (`serve_on`, over TCP): DNS rebinding and other sites' writes are refused, this machine's
//! callers, the console's own page and the SDKs' console proxies are answered.

use std::io::{Read, Write};
use std::net::TcpStream;
use tracepanel_protocol::{Activity, Sink};
use tracepanel_store_local::{Reader, Store};

/// A console on a free port with a store of `test`'s own, with `names` given to `--serve`; its port.
async fn console(test: &str, names: &[&str]) -> u16 {
    let dir =
        std::env::temp_dir().join(format!("tracepanel-browsers-{}-{test}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = tracepanel_store_local::path_in(&dir);
    Store::open(&path).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let sink: Sink = std::sync::Arc::new(|_| {});
    let names = names.iter().map(|name| (*name).to_owned()).collect();
    tokio::spawn(tracepanel_server::serve_on(
        listener,
        Reader::new(&path),
        Activity::default(),
        Some(sink),
        None,
        names,
    ));
    port
}

/// The status and body of a raw HTTP/1.1 request with exactly `headers` (Host included only when given).
async fn send(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, String) {
    let mut request = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
    tokio::task::spawn_blocking(move || {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        let status = answer[9..12].parse().unwrap();
        let body = answer.split_once("\r\n\r\n").unwrap().1.to_owned();
        (status, body)
    })
    .await
    .unwrap()
}

const REBINDING: &str = "Forbidden: the Tracepanel agent answers a Host of localhost, 127.0.0.1, [::1] or another IP \
                         address (or the name given to --serve); this one may be another site's name pointed at this \
                         machine (DNS rebinding)";
const CROSS_SITE: &str = "Forbidden: the Tracepanel agent takes no requests that change something from another site's \
                          page (Origin, Sec-Fetch-Site)";

#[tokio::test]
async fn a_rebound_host_is_refused() {
    let port = console("rebound", &[]).await;
    let host = format!("evil.example:{port}");

    assert_eq!(
        send(port, "GET", "/api/traces", &[("Host", &host)], "").await,
        (403, serde_json::json!({"error": REBINDING}).to_string())
    );

    assert_eq!(
        send(port, "DELETE", "/api/store", &[("Host", &host)], "").await,
        (403, serde_json::json!({"error": REBINDING}).to_string())
    );

    // The page itself: text.
    assert_eq!(
        send(port, "GET", "/", &[("Host", &host)], "").await,
        (403, REBINDING.to_owned())
    );
}

#[tokio::test]
async fn hosts_of_this_machine_are_answered() {
    let port = console("hosts", &["devbox.lan"]).await;
    for host in [
        format!("127.0.0.1:{port}"),
        format!("localhost:{port}"),
        format!("[::1]:{port}"),
        format!("app.localhost:{port}"),
        format!("devbox.lan:{port}"),
        format!("host.docker.internal:{port}"),
    ] {
        let (status, _) = send(port, "GET", "/api/counts", &[("Host", &host)], "").await;
        assert_eq!(status, 200, "{host}");
    }
    let (status, _) = send(port, "GET", "/", &[("Host", "localhost")], "").await;
    assert_eq!(status, 200);
}

#[tokio::test]
async fn writes_of_the_console_and_of_the_sdks_proxies_are_answered() {
    let port = console("own-writes", &[]).await;
    let host = format!("127.0.0.1:{port}");
    let own = format!("http://127.0.0.1:{port}");

    // The console's own page: Clear.
    assert_eq!(
        send(
            port,
            "DELETE",
            "/api/store",
            &[("Host", &host), ("Origin", &own)],
            ""
        )
        .await,
        (200, r#"{"deleted":0}"#.to_owned())
    );

    // An SDK's proxy (Python, Java): the agent's Host, its header, no Origin.
    assert_eq!(
        send(
            port,
            "DELETE",
            "/api/store",
            &[("Host", &host), ("Tracepanel-Console", "shop")],
            ""
        )
        .await,
        (200, r#"{"deleted":0}"#.to_owned())
    );

    // The JavaScript proxy on an app's own name: the page's Origin, the agent's Host, a JSON body.
    let ingest = [
        ("Host", host.as_str()),
        ("Origin", "http://myapp.test:5173"),
        ("Content-Type", "application/json"),
    ];
    assert_eq!(
        send(port, "POST", "/api/ingest", &ingest, "[]").await,
        (202, r#"{"taken":0}"#.to_owned())
    );

    // curl.
    assert_eq!(
        send(port, "DELETE", "/api/store", &[("Host", &host)], "").await,
        (200, r#"{"deleted":0}"#.to_owned())
    );
}

#[tokio::test]
async fn writes_of_other_sites_are_refused() {
    let port = console("cross-site", &[]).await;
    let host = format!("127.0.0.1:{port}");
    let refused = (403, serde_json::json!({"error": CROSS_SITE}).to_string());

    // A form's POST.
    let form = [
        ("Host", host.as_str()),
        ("Origin", "https://evil.example"),
        ("Content-Type", "text/plain"),
    ];
    assert_eq!(
        send(
            port,
            "POST",
            "/api/snapshot/01ARZ3NDEKTSV4RRFFQ69G5FAV",
            &form,
            "{}"
        )
        .await,
        refused
    );

    // An image's GET of EXPLAIN ANALYZE.
    let image = [("Host", host.as_str()), ("Sec-Fetch-Site", "cross-site")];
    assert_eq!(
        send(
            port,
            "GET",
            "/api/explain?trace=x&span=y&analyze=1",
            &image,
            ""
        )
        .await,
        refused
    );

    // What the browser calls cross-site, whatever it is.
    let said = [
        ("Host", host.as_str()),
        ("Origin", "https://evil.example"),
        ("Sec-Fetch-Site", "cross-site"),
    ];
    assert_eq!(send(port, "DELETE", "/api/store", &said, "").await, refused);

    // Reads are answered: the page can't read them (no CORS for other sites).
    let (status, _) = send(port, "GET", "/api/counts", &said, "").await;
    assert_eq!(status, 200);
}
