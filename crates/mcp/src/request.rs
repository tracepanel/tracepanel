//! `request` and `request_write`: a request to the app, then the trace it left, so an agent reproduces and checks
//! without a shell. Only to the app on this machine: the address `--app-url` gives, else the Host the app's newest
//! recorded request came with, when it is local (localhost, 127.0.0.1, ::1). `request` sends GET and HEAD;
//! `request_write` the methods that change data, marked destructive so the client asks its user first.

use crate::Server;
use crate::compact::{self, int, text};
use crate::tools::{Answer, Refusal, number, string};
use serde_json::Value;
use std::io::Read;
use std::time::{Duration, Instant};
use tracepanel_store_local::search;

pub(crate) const SAFE: [&str; 2] = ["GET", "HEAD"];
pub(crate) const WRITES: [&str; 5] = ["POST", "PUT", "PATCH", "DELETE", "OPTIONS"];
/// The response body shown, at most (characters).
const BODY_SHOWN: usize = 300;
/// The response body read, at most (bytes).
const BODY_READ: u64 = 16 << 20;
/// Recent requests looked at for the app's address.
const RECENT: i64 = 50;

/// Whether `authority` (`host[:port]`) is this machine.
fn is_local(authority: &str) -> bool {
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) if port.chars().all(|char| char.is_ascii_digit()) => host,
            _ => authority,
        }
    };
    matches!(
        host.to_ascii_lowercase().as_str(),
        "localhost" | "127.0.0.1" | "::1"
    )
}

/// The app's address as `--app-url` gives it, checked: http(s) on this machine, without the trailing slash.
pub fn app_url(url: &str) -> Result<String, String> {
    let url = url.trim().trim_end_matches('/');
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .ok_or_else(|| format!("--app-url is an http:// address, not {url}"))?;
    let authority = rest.split('/').next().unwrap_or("");
    if !is_local(authority) {
        return Err(format!(
            "--app-url is the app on this machine (localhost, 127.0.0.1 or [::1]), not {authority}"
        ));
    }
    Ok(url.to_owned())
}

/// Where the app listens: `--app-url`, else the Host of its newest recorded request that came to this machine.
fn base(server: &Server) -> Result<String, Refusal> {
    if let Some(url) = &server.app_url {
        return Ok(url.clone());
    }
    if server.store.exists() {
        let rows = server
            .reader
            .search_traces("kind:http", RECENT, None)?
            .items;
        for row in rows {
            let Ok(Some(raw)) = server.reader.get_trace(text(&row, "id")) else {
                continue;
            };
            let Ok(doc) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let host = text(&doc["attrs"], "http.request.header.host");
            if !host.is_empty() && is_local(host) {
                return Ok(format!("http://{host}"));
            }
        }
    }
    Err(Refusal(
        "Where does the app listen? No recent request recorded a Host on this machine. Start the MCP server with \
         the app's address, e.g. `tracepanel-agent mcp --app-url http://127.0.0.1:8000` (in the client's MCP \
         config), or open the app once in a browser or with curl."
            .into(),
    ))
}

/// The headers the call gives, as name and value.
fn headers(args: &Value) -> Result<Vec<(String, String)>, Refusal> {
    let Some(given) = args.get("headers") else {
        return Ok(Vec::new());
    };
    let object = given
        .as_object()
        .ok_or_else(|| Refusal("headers is an object of names and values".into()))?;
    object
        .iter()
        .map(|(name, value)| match value {
            Value::String(value) => Ok((name.clone(), value.clone())),
            other => Ok((name.clone(), other.to_string())),
        })
        .collect()
}

/// A request to the app and the trace it left.
pub(crate) fn request(server: &Server, args: &Value, write: bool) -> Result<Answer, Refusal> {
    let method = match string(args, "method").to_ascii_uppercase() {
        method if method.is_empty() && !write => "GET".to_owned(),
        method => method,
    };
    let allowed: &[&str] = if write { &WRITES } else { &SAFE };
    if !allowed.contains(&method.as_str()) {
        return Err(Refusal(if !write && WRITES.contains(&method.as_str()) {
            format!(
                "request sends GET and HEAD; {method} changes the app's data: request_write sends it (your client \
                 asks you first)"
            )
        } else if write && SAFE.contains(&method.as_str()) {
            format!(
                "request_write sends {}; {method} goes with request",
                WRITES.join(", ")
            )
        } else {
            format!("method is one of {}; not {method}", allowed.join(", "))
        }));
    }
    let path = string(args, "path");
    if !path.starts_with('/') || path.starts_with("//") || path.contains(char::is_whitespace) {
        return Err(Refusal(format!(
            "path is the app's path, e.g. /api/orders?page=2; not {path:?}"
        )));
    }
    let base = base(server)?;
    let url = format!("{base}{path}");
    let mut sent = headers(args)?;
    match string(args, "profile").as_str() {
        "" => {}
        "cpu" => sent.push(("X-Tracepanel-Profile".into(), "1".into())),
        "memory" => sent.push(("X-Tracepanel-Profile".into(), "memory".into())),
        other => return Err(Refusal(format!("profile is cpu or memory; not {other}"))),
    }
    let body = match args.get("body") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::String(body)) => body.clone().into_bytes(),
        Some(json) => {
            if !sent
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
            {
                sent.push(("Content-Type".into(), "application/json".into()));
            }
            json.to_string().into_bytes()
        }
    };
    let timeout = Duration::from_secs(number(args, "timeout_s", 30, 120) as u64);

    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .proxy(None)
        .timeout_global(Some(timeout))
        .build()
        .into();
    let mut builder = ureq::http::Request::builder()
        .method(method.as_str())
        .uri(&url);
    for (name, value) in &sent {
        builder = builder.header(name, value);
    }
    let since = search::now_us();
    let started = Instant::now();
    let sent_request = if body.is_empty() {
        builder.body(()).map(|request| agent.run(request))
    } else {
        builder.body(body).map(|request| agent.run(request))
    };
    let mut response = sent_request
        .map_err(|error| Refusal(format!("{method} {url}: {error}")))?
        .map_err(|error| {
            Refusal(format!(
                "{method} {url}: {error}. Is the app running there? A different address goes in --app-url."
            ))
        })?;
    let status = response.status();
    let kind = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .to_owned();
    let location = response
        .headers()
        .get("location")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let mut received = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(BODY_READ)
        .read_to_end(&mut received)
        .map_err(|error| {
            Refusal(format!(
                "{method} {url} → {}: its body: {error}",
                status.as_u16()
            ))
        })?;
    let took = started.elapsed();

    let mut head = format!(
        "{method} {url} → {} · {} · {}",
        status.as_u16(),
        crate::split::duration(took.as_micros() as f64),
        size(received.len())
    );
    if !kind.is_empty() {
        head.push_str(&format!(" · {kind}"));
    }
    if let Some(location) = location {
        head.push_str(&format!("\nlocation: {location}"));
    }
    if !received.is_empty() {
        head.push_str(&format!(
            "\nbody: {}",
            compact::short(&String::from_utf8_lossy(&received), BODY_SHOWN)
        ));
    }

    // The trace: the first of this method and path that started after the request was sent.
    let base_path = base
        .split_once("://")
        .and_then(|(_, rest)| rest.find('/').map(|at| &rest[at..]))
        .unwrap_or("");
    let traced_path = format!("{base_path}{}", path.split(['?', '#']).next().unwrap_or(""));
    let query = format!(
        "kind:http method:{method} path:\"{}\"",
        traced_path.replace('\\', "\\\\").replace('"', "\\\"")
    );
    let deadline = Instant::now() + timeout;
    let doc = loop {
        if server.store.exists() {
            let found = server
                .reader
                .search_traces(&query, 20, None)?
                .items
                .into_iter()
                .filter(|row| int(row, "start") >= since)
                .min_by_key(|row| int(row, "start"));
            if let Some(row) = found {
                break crate::tools::document(server, text(&row, "id"))?;
            }
        }
        if Instant::now() >= deadline {
            return Err(Refusal(format!(
                "{head}\n\nNo trace of it came in {} s: is the app running with Tracepanel, and is this path \
                 traced? find_traces shows what was recorded.",
                timeout.as_secs()
            )));
        }
        std::thread::sleep(server.poll);
    };

    let id = text(&doc, "id");
    let mut out = format!("{head}\n\ntrace {id}  {}", compact::trace_head(&doc));
    let profiled = crate::profile::kinds(&doc);
    if !profiled.is_empty() {
        out.push_str(&format!(
            "\nprofiled: {} → get_profile id:{id}",
            profiled.join(", ")
        ));
    }
    let issues = doc["issues"].as_array().map_or(&[][..], Vec::as_slice);
    if issues.is_empty() {
        out.push_str("\nissues: none");
    } else {
        out.push_str(&format!("\nissues ({}):", issues.len()));
        for issue in issues {
            out.push_str(&format!(
                "\n  {}  {}",
                text(issue, "kind"),
                text(issue, "title")
            ));
            if !text(issue, "culprit").is_empty() {
                out.push_str(&format!(" — {}", text(issue, "culprit")));
            }
        }
    }
    out.push_str(&format!(
        "\n\nget_trace id:{id} for what it did; check trace:{id} for a verdict"
    ));
    out.push_str(&format!(
        "\n{}",
        crate::tools::trace_links(server, &doc, crate::links::trace_tab(&doc))
    ));
    Ok(Answer {
        text: out,
        structured: None,
        facts: serde_json::json!({"trace": id, "method": method, "path": path, "status": status.as_u16()}),
    })
}

/// `512 B`, `4.1 KB`, `2.3 MB`.
fn size(bytes: usize) -> String {
    match bytes {
        0..1000 => format!("{bytes} B"),
        1000..1_000_000 => format!("{:.1} KB", bytes as f64 / 1000.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_000_000.0),
    }
}

#[cfg(test)]
mod tests {
    use super::{app_url, is_local};

    #[test]
    fn only_this_machine() {
        assert!(is_local("localhost:8000"));
        assert!(is_local("127.0.0.1"));
        assert!(is_local("[::1]:8000"));
        assert!(!is_local("example.com:8000"));
        assert!(!is_local("10.0.0.2:80"));
        assert_eq!(
            app_url("http://localhost:8000/"),
            Ok("http://localhost:8000".into())
        );
        assert_eq!(
            app_url("http://example.com"),
            Err("--app-url is the app on this machine (localhost, 127.0.0.1 or [::1]), not example.com".into())
        );
        assert_eq!(
            app_url("localhost:8000"),
            Err("--app-url is an http:// address, not localhost:8000".into())
        );
    }
}
