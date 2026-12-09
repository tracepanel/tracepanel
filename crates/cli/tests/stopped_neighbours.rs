//! A chain through three projects, each with its own store and agent: gateway → orders → payments. An agent that
//! stops, gracefully or killed, is said stopped by each MCP server after it (its registry entry is kept, marked
//! stopped), and its calls are never "not traced"; an agent gone that served none of a chain says nothing.
#![cfg(unix)]

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tracepanel_protocol::{Batch, Thresholds};

const W3C_TRACE: &str = "4bf92f3577b34da6a3ce929d0e0e4736";
const GATEWAY: &str = "01M5T0PPEDGATEWAY000000000";
const ORDERS: &str = "01M5T0PPEDORDERS0000000000";
const PAYMENTS: &str = "01M5T0PPEDPAYMENTS00000000";

/// An agent this test started: killed when dropped, so a failed assertion doesn't leave it running.
struct Agent(Child);

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A trace of `service`, called through `parent` (a W3C span id) and calling `out` (`(url, W3C span id)`).
fn trace(
    id: &str,
    service: &str,
    start: i64,
    parent: Option<&str>,
    out: Option<(&str, &str)>,
) -> Value {
    let mut attrs = json!({"service.name": service, "w3c.trace_id": W3C_TRACE});
    if let Some(parent) = parent {
        attrs["w3c.parent_span_id"] = json!(parent);
    }
    let mut spans = vec![
        json!({"id": format!("{id}-root"), "parent_id": null, "kind": "http", "name": "POST /",
                                "start": start, "duration": 10_000, "status": "ok", "attrs": {}}),
    ];
    if let Some((url, span)) = out {
        spans.push(json!({"id": format!("{id}-call"), "parent_id": format!("{id}-root"), "kind": "http.client",
                          "name": "POST", "start": start + 1_000, "duration": 5_000, "status": "ok",
                          "attrs": {"url.full": url, "w3c.span_id": span}}));
    }
    json!({"id": id, "kind": "http", "name": "POST /", "start": start, "duration": 10_000, "status": "ok",
           "attrs": attrs, "spans": spans, "logs": [], "errors": [], "links": [], "issues": []})
}

/// `<base>/<project>/.tracepanel` with this trace in its store, as the agent writes it.
fn project(base: &Path, project: &str, doc: Value) -> PathBuf {
    let dir = base.join(project).join(".tracepanel");
    std::fs::create_dir_all(&dir).unwrap();
    let mut store =
        tracepanel_store_local::Store::open(&tracepanel_store_local::path_in(&dir)).unwrap();
    let batch = Batch {
        frame: serde_json::to_vec(&[doc]).unwrap(),
        max_traces: Some(1000),
        thresholds: Thresholds::default(),
    };
    let mut traces = batch.decode().unwrap();
    for trace in &mut traces {
        tracepanel_analysis::apply(trace, &batch.thresholds);
    }
    store.write(&traces).unwrap();
    dir
}

/// The agent of the store in `dir`, its console on a free port: it and the console's URL, once it is registered.
fn start(dir: &Path, cache: &Path) -> (Agent, String) {
    let _ = std::fs::remove_file(dir.join("console.addr"));
    let agent = Agent(
        Command::new(env!("CARGO_BIN_EXE_tracepanel-agent"))
            .arg("--dir")
            .arg(dir)
            .args(["--serve", "127.0.0.1:0", "--otlp", "off"])
            .env("TRACEPANEL_CACHE_DIR", cache)
            .env("TRACEPANEL_OTLP", "off")
            .env_remove("TRACEPANEL_API_KEY")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let entry = cache.join("agents").join(format!("{}.json", agent.0.id()));
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        let console = std::fs::read_to_string(dir.join("console.addr")).unwrap_or_default();
        if !console.trim().is_empty() && entry.exists() {
            return (agent, console.trim().to_owned());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("no agent registered for {}", dir.display());
}

/// A new MCP server over stdio in the gateway's project, as a coding agent starts one: its `get_trace` of the
/// gateway's trace.
fn get_trace(dir: &Path, cache: &Path) -> String {
    let mut mcp = Command::new(env!("CARGO_BIN_EXE_tracepanel-agent"))
        .arg("mcp")
        .arg("--dir")
        .arg(dir)
        .env("TRACEPANEL_CACHE_DIR", cache)
        .env("TRACEPANEL_OTLP", "off")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = mcp.stdin.take().unwrap();
    let messages = [
        json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "2025-06-18",
               "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
               "params": {"name": "get_trace", "arguments": {"id": GATEWAY}}}),
    ];
    for message in messages {
        writeln!(input, "{message}").unwrap();
    }
    let mut answer = String::new();
    for line in BufReader::new(mcp.stdout.take().unwrap()).lines() {
        let message: Value = serde_json::from_str(&line.unwrap()).unwrap();
        if message["id"] == 1 {
            answer = message["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .to_owned();
            break;
        }
    }
    drop(input);
    let _ = mcp.kill();
    let _ = mcp.wait();
    answer
}

/// Whether the registry says the agent with this pid stopped.
fn stopped(cache: &Path, pid: u32) -> bool {
    std::fs::read_to_string(cache.join("agents").join(format!("{pid}.json")))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .is_some_and(|entry| entry["stopped_at"].is_u64())
}

fn wait_until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn an_agent_that_stopped_is_said_by_each_mcp_server_after_it() {
    let base = std::env::temp_dir().join(format!("tracepanel-stopped-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let cache = base.join("cache");
    // A minute ago: long enough that a call no trace answered would be said not traced.
    let now = tracepanel_store_local::search::now_us();
    let at = now - 60_000_000;
    let gateway = project(
        &base,
        "gateway",
        trace(
            GATEWAY,
            "gateway",
            at,
            None,
            Some(("http://127.0.0.1:9931/orders", "a000000000000001")),
        ),
    );
    let orders = project(
        &base,
        "orders",
        trace(
            ORDERS,
            "orders",
            at + 2_000,
            Some("a000000000000001"),
            Some(("http://127.0.0.1:9932/pay", "b000000000000001")),
        ),
    );
    let payments = project(
        &base,
        "payments",
        trace(
            PAYMENTS,
            "payments",
            at + 3_000,
            Some("b000000000000001"),
            None,
        ),
    );
    let (_gateway_agent, _) = start(&gateway, &cache);
    let (_orders_agent, _) = start(&orders, &cache);
    let (mut payments_agent, console) = start(&payments, &cache);

    let whole = get_trace(&gateway, &cache);

    assert!(
        whole.contains("chain: 2 traces down its calls (orders, payments)"),
        "{whole}"
    );
    assert!(!whole.contains("note:"), "{whole}");

    // Stopped gracefully: its entry stays, marked stopped, and a new MCP server says it.
    let pid = payments_agent.0.id();
    Command::new("kill").arg(pid.to_string()).status().unwrap();
    payments_agent.0.wait().unwrap();
    let after_stop = get_trace(&gateway, &cache);
    let note = format!(
        "note: the agent of payments ({console}) didn't answer: it has stopped, and its traces down the chain are left \
         out until its app runs again"
    );

    assert!(stopped(&cache, pid));
    assert!(
        after_stop.contains("chain: 1 trace down its calls (orders)"),
        "{after_stop}"
    );
    assert!(after_stop.contains(&note), "{after_stop}");
    assert!(!after_stop.contains("not traced"), "{after_stop}");

    // Started again, its stopped entry goes; an agent gone that served none of the chain says nothing.
    let (mut payments_agent, console) = start(&payments, &cache);
    let mut exited = Command::new("true").spawn().unwrap();
    exited.wait().unwrap();
    std::fs::write(
        cache.join("agents").join(format!("{}.json", exited.id())),
        json!({"pid": exited.id(), "dir": base.join("billing").join(".tracepanel"),
               "console": "http://127.0.0.1:9/", "token": "t"})
        .to_string(),
    )
    .unwrap();
    let resolved = get_trace(&gateway, &cache);

    assert!(!cache.join("agents").join(format!("{pid}.json")).exists());
    assert!(
        resolved.contains("chain: 2 traces down its calls (orders, payments)"),
        "{resolved}"
    );
    assert!(!resolved.contains("note:"), "{resolved}");

    // Killed: its entry left as it was. The first MCP server after finds it gone and marks it, the next one reads it.
    let pid = payments_agent.0.id();
    Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status()
        .unwrap();
    payments_agent.0.wait().unwrap();
    wait_until("the console still answers", || {
        std::net::TcpStream::connect(console.trim_start_matches("http://").trim_end_matches('/'))
            .is_err()
    });
    let first = get_trace(&gateway, &cache);
    let second = get_trace(&gateway, &cache);
    let note = format!(
        "note: the agent of payments ({console}) didn't answer: it has stopped, and its traces down the chain are left \
         out until its app runs again"
    );

    assert!(stopped(&cache, pid));
    for answer in [&first, &second] {
        assert!(answer.contains(&note), "{answer}");
        assert!(!answer.contains("not traced"), "{answer}");
    }
    let _ = std::fs::remove_dir_all(&base);
}
