//! The session's record: each tool call kept in the store as the console's Agent page shows it (a line that sums it
//! up, its verdict, the traces it made or read), and `annotate`, the agent's note on a trace. A session is one
//! connection: a stdio process, or an HTTP session; a client that sends each request on its own (no `initialize`)
//! goes on in its latest session over HTTP for half an hour. Recording never fails a call: a store that can't take it
//! leaves the answer as it is.

use crate::Server;
use crate::compact::{self, int, short, text};
use crate::links::Console;
use crate::split;
use crate::tools::{Answer, Refusal, document, required};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Mutex;
use tracepanel_store_local::{AgentCall, AgentSession, NOTE_CHARS, search};

/// How long a client without sessions (each request on its own) goes on in its latest one.
const STATELESS_US: i64 = 30 * 60 * 1_000_000;
/// A summary line, at most (characters).
const SUMMARY: usize = 300;
/// An argument's text, at most (characters).
const ARG: usize = 200;

/// The session of one connection: its id once its first call is recorded.
#[derive(Default)]
pub(crate) struct Slot(Mutex<Option<String>>);

/// A new session id: the time and this process, in hex (`19a3f2c4e1b-5f3a`).
fn new_id() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let mixed = (now.subsec_nanos() ^ std::process::id().rotate_left(16)) & 0xffff;
    format!("{:x}-{mixed:04x}", now.as_millis())
}

/// The project: the directory the store is in (`.tracepanel`), else the store's own.
fn project(dir: &Path) -> String {
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_owned());
    let named = if dir.file_name().is_some_and(|name| name == ".tracepanel") {
        dir.parent()
    } else {
        Some(dir.as_path())
    };
    named
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The session a call of `client` over `transport` is recorded in. `stateless`: the client sent no `initialize`.
pub(crate) fn session_of(
    server: &Server,
    slot: &Slot,
    client: (String, String),
    transport: &str,
    stateless: bool,
    now: i64,
) -> AgentSession {
    let mut held = slot
        .0
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let id = match held.as_ref() {
        Some(id) => id.clone(),
        None => {
            // Over HTTP, each such request is a connection of its own: the client's latest session goes on.
            let recent = (stateless && transport == "http")
                .then(|| {
                    server
                        .reader
                        .recent_session(&client.0, &client.1, transport, now, STATELESS_US)
                        .ok()
                        .flatten()
                })
                .flatten();
            let id = recent.unwrap_or_else(new_id);
            *held = Some(id.clone());
            id
        }
    };
    AgentSession {
        id,
        client: client.0,
        client_version: client.1,
        transport: transport.to_owned(),
        project: project(&server.dir),
    }
}

/// Records a tool call in its session, and for `report` its note on the after trace. Nothing without a store.
pub(crate) fn record(
    server: &Server,
    session: &AgentSession,
    tool: &str,
    args: &Value,
    answer: &Result<Answer, Refusal>,
    (time, duration): (i64, i64),
) {
    if !server.store.exists() {
        return;
    }
    let mut call = summed_up(server, tool, args, answer);
    call.time = time;
    call.duration = duration;
    if server.reader.record_call(session, &call).is_err() {
        return;
    }
    if let (Ok(answer), "report") = (answer, tool)
        && let Some(report) = &answer.structured
    {
        let summary = text(report, "summary");
        let note = if text(report, "title") == text(report, "endpoint") {
            summary.to_owned()
        } else {
            format!("{}: {summary}", text(report, "title"))
        };
        let after = text(&report["after"], "id");
        let _ = server
            .reader
            .annotate(after, Some(&session.id), "report", &note, time + duration);
    }
}

/// The arguments as the timeline shows them: no request body or header values, a path without its query, unless
/// the server shows values.
fn shown_args(args: &Value, values: bool) -> Value {
    let Some(given) = args.as_object() else {
        return json!({});
    };
    let mut shown = serde_json::Map::new();
    for (key, value) in given {
        let value = match (key.as_str(), value) {
            ("body", _) if !values => json!("…"),
            ("headers", Value::Object(headers)) if !values => {
                json!(headers.keys().collect::<Vec<_>>())
            }
            ("path", Value::String(path)) if !values => match path.split_once('?') {
                Some((path, _)) => json!(format!("{path}?…")),
                None => json!(path),
            },
            (_, Value::String(text)) => json!(short(text, ARG)),
            (_, value) => {
                let raw = value.to_string();
                if raw.chars().count() > ARG {
                    json!(short(&raw, ARG))
                } else {
                    value.clone()
                }
            }
        };
        shown.insert(key.clone(), value);
    }
    Value::Object(shown)
}

/// `reports/<folder>/<file>`: where the agent serves a report's file, from the path the report wrote.
fn report_file(path: &Value) -> Value {
    let Some(path) = path.as_str() else {
        return Value::Null;
    };
    let path = Path::new(path);
    match (path.parent().and_then(Path::file_name), path.file_name()) {
        (Some(folder), Some(file)) => json!(format!(
            "reports/{}/{}",
            folder.to_string_lossy(),
            file.to_string_lossy()
        )),
        _ => Value::Null,
    }
}

/// The first line of a text, short.
fn first_line(text: &str) -> String {
    short(text.lines().next().unwrap_or(""), SUMMARY)
}

/// A trace as a line: `GET /api/products → 200 · 182 ms · 74 SQL (12 ms)`; its id when it is gone.
fn head(server: &Server, id: &str) -> String {
    document(server, id).map_or_else(|_| id.to_owned(), |doc| compact::trace_head(&doc))
}

/// `74 → 2 SQL, 182 ms → 6 ms, 3 fixed, 1 new`: two sides of a comparison.
fn change(before: &Value, after: &Value, issues: &Value) -> String {
    let time = |side: &Value| split::duration(int(side, "duration_us") as f64);
    let mut said = vec![
        format!("{} → {} SQL", int(before, "sql"), int(after, "sql")),
        format!("{} → {}", time(before), time(after)),
    ];
    for (list, word) in [("fixed", "fixed"), ("new", "new")] {
        let count = issues[list].as_array().map_or(0, Vec::len);
        if count > 0 {
            said.push(format!("{count} {word}"));
        }
    }
    said.join(", ")
}

/// A tool call as the timeline shows it: its verdict, a line, what it draws, the traces it named.
fn summed_up(
    server: &Server,
    tool: &str,
    args: &Value,
    answer: &Result<Answer, Refusal>,
) -> AgentCall {
    let mut call = AgentCall {
        tool: tool.to_owned(),
        args: shown_args(args, server.values),
        ok: answer.is_ok(),
        detail: json!({}),
        ..AgentCall::default()
    };
    let answer = match answer {
        Ok(answer) => answer,
        Err(Refusal(why)) => {
            call.summary = first_line(why);
            return call;
        }
    };
    let id = |key: &str| {
        let id = text(args, key).trim();
        (!id.is_empty()).then(|| id.to_owned())
    };
    let structured = answer.structured.as_ref().unwrap_or(&Value::Null);
    match tool {
        "request" | "request_write" => {
            let trace = text(&answer.facts, "trace").to_owned();
            let issues = document(server, &trace)
                .map(|doc| doc["issues"].as_array().map_or(0, Vec::len))
                .unwrap_or(0);
            call.summary = head(server, &trace);
            if issues > 0 {
                call.summary.push_str(&format!(
                    " · {issues} issue{}",
                    if issues == 1 { "" } else { "s" }
                ));
            }
            call.detail = json!({
                "method": answer.facts["method"],
                "status": answer.facts["status"],
            });
            call.made.push(trace);
        }
        "check" => {
            let verdict = text(structured, "verdict");
            call.verdict = (!verdict.is_empty()).then(|| verdict.to_owned());
            let endpoints = structured["endpoints"]
                .as_array()
                .map_or(&[][..], Vec::as_slice);
            // What broke, a line per rule: several new issues as their number.
            let failed: Vec<String> = endpoints
                .iter()
                .flat_map(|endpoint| {
                    let broke: Vec<&Value> = endpoint["results"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|result| result["status"] == "fail")
                        .collect();
                    let new = broke
                        .iter()
                        .filter(|result| result["rule"] == "no_new_issues")
                        .count();
                    let mut lines: Vec<String> = Vec::new();
                    for result in &broke {
                        if result["rule"] == "no_new_issues" && new > 1 {
                            if !lines.iter().any(|line| line.ends_with(" new issues")) {
                                lines.push(format!("{new} new issues"));
                            }
                        } else {
                            lines.push(text(result, "text").to_owned());
                        }
                    }
                    let name = text(endpoint, "endpoint");
                    let many = endpoints.len() > 1;
                    lines.into_iter().map(move |line| {
                        if many {
                            format!("{name}: {line}")
                        } else {
                            line
                        }
                    })
                })
                .collect();
            call.summary = if failed.is_empty() {
                match endpoints {
                    [one] => text(one, "endpoint").to_owned(),
                    many => format!("{} endpoints", many.len()),
                }
            } else {
                failed.join("; ")
            };
            call.summary = short(&call.summary, SUMMARY);
            call.detail = json!({"endpoints": endpoints});
            for endpoint in endpoints {
                if let Some(trace) = endpoint["traces"][0].as_str() {
                    call.read.push(trace.to_owned());
                }
            }
        }
        "report" => {
            call.summary = short(text(structured, "summary"), SUMMARY);
            let files = &structured["files"];
            let count = |list: &str| structured["issues"][list].as_array().map_or(0, Vec::len);
            call.detail = json!({
                "title": structured["title"],
                "endpoint": structured["endpoint"],
                "before": structured["before"],
                "after": structured["after"],
                "issues": {"fixed": count("fixed"), "new": count("new"), "still": count("still")},
                "files": {
                    "report": report_file(&files["report"]),
                    "before": report_file(&files["before"]),
                    "after": report_file(&files["after"]),
                },
            });
            call.read.extend(id("before"));
            call.read.extend(id("after"));
        }
        "compare_traces" => {
            call.summary = change(
                &structured["before"],
                &structured["after"],
                &structured["issues"],
            );
            let count = |list: &str| structured["issues"][list].as_array().map_or(0, Vec::len);
            call.detail = json!({
                "before": structured["before"],
                "after": structured["after"],
                "issues": {"fixed": count("fixed"), "new": count("new"), "still": count("still")},
            });
            call.read.extend(id("before"));
            call.read.extend(id("after"));
        }
        "get_trace" | "get_profile" => {
            let trace = id("id").unwrap_or_default();
            call.summary = head(server, &trace);
            call.read.push(trace);
        }
        "wait_for_trace" => {
            let trace = text(&answer.facts, "trace").to_owned();
            call.summary = head(server, &trace);
            call.read.push(trace);
        }
        "annotate" => {
            call.summary = text(&answer.facts, "note").to_owned();
            call.read.extend(id("trace"));
        }
        "find_traces" => {
            let found = structured["traces"].as_array().map_or(0, Vec::len);
            call.summary = format!("{found} trace{}", if found == 1 { "" } else { "s" });
        }
        _ => call.summary = first_line(&answer.text),
    }
    call
}

/// `annotate`: a note on a trace, from this session.
pub(crate) fn annotate(
    server: &Server,
    args: &Value,
    session: Option<&str>,
) -> Result<Answer, Refusal> {
    let id = required(args, "trace")?;
    let note = required(args, "text")?;
    let length = note.chars().count();
    if length > NOTE_CHARS {
        return Err(Refusal(format!(
            "text is a short note: at most {NOTE_CHARS} characters, not {length}"
        )));
    }
    let doc = document(server, &id)?;
    server
        .reader
        .annotate(&id, session, "annotate", &note, search::now_us())?
        .ok_or_else(|| Refusal(format!("No trace {id}: find_traces lists the recent ones.")))?;
    let console = server.console();
    let text = format!(
        "Noted on {id}  {}:\n  {note}\nThe console and the panel show it on the trace.\n\n{}",
        compact::trace_head(&doc),
        Console::line(console.trace(&id, None, None))
    );
    Ok(Answer {
        text,
        structured: None,
        facts: json!({"trace": id, "note": note}),
    })
}
