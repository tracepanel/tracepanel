//! The tools: what an AI coding agent asks of the store, each answered as compact text (`compact`), some with the
//! same as JSON (`structuredContent`), each ending with a console link to what it names (`links`). They read the
//! store; `request` and `request_write` call the app on this machine, `baseline_save` writes the baseline next to the
//! store, `report` its files under it.

use crate::Server;
use crate::budgets::Limits;
use crate::check;
use crate::compact::{self, Focus, ago, fit, trace_line};
use crate::links::{self, Console};
use crate::profile::{self, Kind};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::time::{Duration, Instant};
use tracepanel_store_local::{
    Chain, Member, ReadError, Selection, Unanswered, call_summary, chain_issues, log_summary,
    search,
};

const SEARCH: &str = "Search: free text and filters, e.g. `route:/api/* status>=500`, `has:n+1 duration>200ms`, \
    `kind:task state:FAILURE since:1h`. An unknown filter's error lists the known ones.";

/// The tools' definitions, as `tools/list` returns them.
pub(crate) fn list() -> Value {
    let query = |what: &str| json!({"type": "string", "description": format!("{what} {SEARCH}")});
    let limit = |default: i64, most: i64| json!({"type": "integer", "minimum": 1, "maximum": most, "default": default});
    let tools = [
        (
            "find_traces",
            "Find traces",
            "Recent requests, tasks and commands the app ran, newest first: what each was, its time, SQL and issues. \
             Start here to find the request you just made.",
            json!({"query": query("Which traces; empty for all."), "limit": limit(10, 50)}),
            vec![],
        ),
        (
            "get_trace",
            "Get a trace",
            "One trace, compact: its issues (N+1, duplicate and slow queries, errors…) with where in the code and how to \
             fix them, the error with its stack, the call tree with repeats folded, warnings, what the developer \
             printed to look at (debug() dumps, with their values), related tasks, the \
             traces down its chain of calls and whether it and they were profiled (and why: a setting, a header, the \
             panel's cookie, its caller, the code).",
            json!({
                "id": {"type": "string", "description": "The trace's id."},
                "focus": {
                    "type": "string",
                    "enum": ["issues", "tree", "sql", "logs"],
                    "default": "issues",
                    "description": "issues: the branches with issues, errors and most of the time; tree: the whole \
                                    call tree; sql: every statement, grouped; logs: every log record.",
                },
            }),
            vec!["id"],
        ),
        (
            "get_profile",
            "Get a profile",
            "Where a profiled trace's time went in code (cpu: functions by self and total time, the hottest paths, \
             waiting) or its memory (memory: peak, kept, the top allocation sites), with file:line. Then the \
             profiles of every trace down its chain of calls (the services its calls reached, theirs in turn), each \
             app's apart, its traces added up as one: never one profile across apps. To profile a request, send it \
             with an `X-Tracepanel-Profile: 1` header (`memory` for its memory too); the header goes on to the \
             services it calls.",
            json!({
                "id": {"type": "string", "description": "The trace's id."},
                "kind": {"type": "string", "enum": ["cpu", "memory"], "default": "cpu"},
                "top": {"type": "integer", "minimum": 1, "maximum": 50, "default": 10, "description": "Functions or sites listed, in each profile."},
                "chain": {"type": "boolean", "default": true, "description": "false for the trace's own profile only."},
            }),
            vec!["id"],
        ),
        (
            "wait_for_trace",
            "Wait for a trace",
            "Waits for the next trace that matches, recorded after `after` (or after this call), and returns it as \
             get_trace does. Make the request (curl, a test) while waiting, then check what it did.",
            json!({
                "query": query("Which trace, e.g. `route:/api/orders`; empty for any."),
                "after": {"type": "string", "description": "A trace id: only traces recorded after it."},
                "timeout_s": {"type": "integer", "minimum": 1, "maximum": 120, "default": 30},
            }),
            vec![],
        ),
        (
            "compare_traces",
            "Compare two traces",
            "What changed between two traces of the same thing, e.g. before and after a fix: time, SQL, statements, \
             issues fixed and new, and with profiles the functions' self time and memory (each trace's own profile; \
             get_profile has those of its chain of calls).",
            json!({
                "before": {"type": "string", "description": "The earlier trace's id."},
                "after": {"type": "string", "description": "The later trace's id."},
            }),
            vec!["before", "after"],
        ),
        (
            "list_issues",
            "List issues",
            "The project's issues, grouped as one per place in the code: N+1, duplicate and slow queries, long \
             transactions, work before commit, htmx errors and exceptions; most recent first.",
            json!({"query": query("Which issues, e.g. `kind:n+1`; empty for all."), "limit": limit(20, 100)}),
            vec![],
        ),
        (
            "get_issue",
            "Get an issue",
            "One issue: where, how to fix it, how often, on which endpoints, and its latest traces.",
            json!({"fingerprint": {"type": "string", "description": "The issue's fingerprint."}}),
            vec!["fingerprint"],
        ),
        (
            "list_endpoints",
            "List endpoints",
            "HTTP endpoints by traffic: calls, p50 and p95 time, SQL per call, errors and issues.",
            json!({"query": query("Which traces count; empty for all."), "limit": limit(20, 100)}),
            vec![],
        ),
        (
            "list_calls",
            "List calls",
            "Calls to databases, Redis, caches, HTTP services and other systems across all traces, grouped by \
             statement or operation, heaviest first: how often, how many per trace, total and slowest time, and \
             where in the code. With `trace`: that trace's calls and those of every trace down its chain of calls, \
             by statement or endpoint with how many traces ran each, added up (count, time, on the clock, by app); \
             `span` narrows to what is under those spans, `only` to the spans' own.",
            json!({
                "query": query("Which calls, e.g. `system:sql op:select` or `system:redis failed:true`; empty for all. Not with `trace`."),
                "limit": limit(20, 100),
                "trace": {"type": "string", "description": "A trace's id: its calls and its chain's."},
                "system": {"type": "string", "default": "sql", "description": "With `trace`: sql, http, redis, cache, datastore, rpc, storage or llm."},
                "chain": {"type": "boolean", "default": true, "description": "With `trace`: false for the trace's own calls only."},
                "span": {"type": "string", "description": "With `trace`: span ids (comma-separated) or a chain trace's id; what is under them."},
                "only": {"type": "boolean", "default": false, "description": "With `span`: the spans' own calls, not those under them."},
            }),
            vec![],
        ),
        (
            "search_logs",
            "Search logs",
            "Log records, newest first, with their level, logger and trace. With `trace`: that trace's records and \
             those of every trace down its chain of calls (the services its calls reached, theirs in turn), in time \
             order on its clock with each record's app, added up by level and app; `span` narrows to what is under \
             those spans (a span's own records, its children's and its calls' traces'), `only` to the spans' own. \
             A dump, what the developer printed to look at (devtools' `debug()`), comes with its values; `has:dump` \
             finds them.",
            json!({
                "query": query("Which records, e.g. `level>=warning logger:app.*`; empty for all. Not with `trace`."),
                "limit": limit(50, 200),
                "trace": {"type": "string", "description": "A trace's id: its records and its chain's."},
                "chain": {"type": "boolean", "default": true, "description": "With `trace`: false for the trace's own records only."},
                "span": {"type": "string", "description": "With `trace`: span ids (comma-separated) or a chain trace's id; what is under them."},
                "only": {"type": "boolean", "default": false, "description": "With `span`: the spans' own records, not those under them."},
            }),
            vec![],
        ),
        (
            "request",
            "Request the app",
            "Makes a GET (or HEAD) request to the app on this machine and returns its status, time and body, then \
             the trace it left: id, time, SQL, issues. Reproduce, fix, request again, then check. The app's address \
             is the server's --app-url, else the Host of the newest request the app recorded (localhost only). \
             profile: cpu (or memory) profiles the request; get_profile reads it.",
            request_properties(&["GET", "HEAD"]),
            vec!["path"],
        ),
        (
            "request_write",
            "Send a request that changes data",
            "Sends a POST, PUT, PATCH, DELETE or OPTIONS request to the app on this machine, as request does: it can \
             change the app's data, so the client asks its user first. Returns the status, time, body and the trace \
             it left.",
            request_properties(&["POST", "PUT", "PATCH", "DELETE", "OPTIONS"]),
            vec!["method", "path"],
        ),
        (
            "check",
            "Check traces",
            "A verdict: PASS or FAIL, then a line per rule with its numbers (`sql 74 > 10 (budget GET /api/*)`, \
             `new issue: N+1 … at shop/api.py:40`, `time 182 ms (baseline 31 ms, +487%)`, `sql 13 (baseline 9–16)`: SQL \
             within the baseline's range, a percent only over its most). The rules: `rules` when given; else the \
             project's budgets ([budgets] in tracepanel.toml: sql_max, time_max_ms, no_new_issues, no_errors by \
             endpoint or task pattern) and the baseline (baseline_save); always no errors and no new \
             issues unless set false. New is against the baseline, else the endpoint's previous trace. With query: \
             the newest trace of each endpoint or task it finds.",
            json!({
                "query": query("Which endpoints: the newest trace of each, e.g. `route:/api/orders`; empty for all."),
                "trace": {"type": "string", "description": "One trace's id, in place of query."},
                "rules": {
                    "type": "object",
                    "description": "In place of the project's budgets and baseline.",
                    "properties": {
                        "sql_max": {"type": "integer", "minimum": 0},
                        "time_max_ms": {"type": "number", "exclusiveMinimum": 0},
                        "no_new_issues": {"type": "boolean", "default": true},
                        "no_errors": {"type": "boolean", "default": true},
                    },
                    "additionalProperties": false,
                },
            }),
            vec![],
        ),
        (
            "baseline_save",
            "Save a baseline",
            "Keeps each endpoint's p50 time, most SQL and issues, from its latest 10 traces the query finds, \
             in the store's directory (.tracepanel/baseline.json, not in git); check then compares with it. Save it \
             before a change, right after making the requests, check after.",
            json!({"query": query("Which traces; empty for all.")}),
            vec![],
        ),
        (
            "report",
            "Report a change",
            "Once a change is verified: Markdown for the PR description or the chat, to show the user what it did \
             at runtime. A heading and a summary line (`GET /api/products: 74 → 2 SQL, 22 ms → 6 ms, 3 N+1 \
             fixed`), a before/after table (time, SQL, status, issues), the issues fixed, new and still there with \
             where in the code, the statements that changed, the profiles when both have them, console links to \
             both traces. Writes both traces as snapshot files (the console's Share: one HTML file each, opens in \
             any browser offline) and report.md to .tracepanel/reports/<date>-<slug>/, to attach to the PR.",
            json!({
                "before": {"type": "string", "description": "The trace before the change."},
                "after": {"type": "string", "description": "The trace after it."},
                "title": {"type": "string", "description": "The heading, e.g. \"Fix N+1 in the product list\"; default: the endpoint."},
            }),
            vec!["before", "after"],
        ),
        (
            "annotate",
            "Note on a trace",
            "A short note on a trace for the user: what was changed and why, e.g. `N+1 removed with \
             select_related(), commit abc123`. The console and the panel show it on the trace, and the console's \
             Agent page on this session's timeline. report notes its summary on the after trace by itself.",
            json!({
                "trace": {"type": "string", "description": "The trace's id."},
                "text": {"type": "string", "maxLength": 500, "description": "The note: a line or two."},
            }),
            vec!["trace", "text"],
        ),
    ];
    Value::Array(
        tools
            .into_iter()
            .map(|(name, title, description, properties, required)| {
                let mut tool = json!({
                    "name": name,
                    "title": title,
                    "description": description.split_whitespace().collect::<Vec<_>>().join(" "),
                    "inputSchema": {"type": "object", "properties": properties, "required": required, "additionalProperties": false},
                    "annotations": annotations(name),
                });
                if let Some(schema) = output_schema(name) {
                    tool["outputSchema"] = schema;
                }
                tool
            })
            .collect(),
    )
}

/// What a tool does to the world, for the client to decide whether to ask its user.
fn annotations(name: &str) -> Value {
    match name {
        // A GET to the app on this machine: reads, as the other tools do.
        "request" => json!({"readOnlyHint": true, "openWorldHint": false}),
        "request_write" => json!({
            "readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": false,
        }),
        "baseline_save" => json!({
            "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false,
        }),
        // Writes its files under .tracepanel/reports, a new folder each time; annotate a note in the store.
        "report" | "annotate" => json!({
            "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false,
        }),
        _ => json!({"readOnlyHint": true, "openWorldHint": false}),
    }
}

fn request_properties(methods: &[&str]) -> Value {
    let mut method = json!({"type": "string", "enum": methods});
    if methods.contains(&"GET") {
        method["default"] = json!("GET");
    }
    json!({
        "method": method,
        "path": {"type": "string", "description": "The path and query, e.g. /api/orders?page=2."},
        "body": {"description": "The body: a string as it is, anything else as JSON (with Content-Type: application/json)."},
        "headers": {"type": "object", "additionalProperties": {"type": "string"}, "description": "Headers to send, e.g. {\"Authorization\": \"Bearer …\"}."},
        "profile": {"type": "string", "enum": ["cpu", "memory"], "description": "Profile the request (the X-Tracepanel-Profile header)."},
        "timeout_s": {"type": "integer", "minimum": 1, "maximum": 120, "default": 30, "description": "For the response, then for its trace."},
    })
}

/// The JSON a tool's `structuredContent` holds, for clients that read it.
fn output_schema(name: &str) -> Option<Value> {
    let strings = json!({"type": "array", "items": {"type": "string"}});
    let issue = json!({
        "type": "object",
        "properties": {
            "fingerprint": {"type": "string"}, "kind": {"type": "string"},
            "title": {"type": "string"}, "culprit": {"type": "string"},
        },
        "required": ["fingerprint", "kind", "title", "culprit"],
    });
    // Where it is in the console, as the text's links say; null when the console isn't running.
    let link = json!({"type": ["string", "null"]});
    let side = json!({
        "type": "object",
        "properties": {
            "id": {"type": "string"}, "duration_us": {"type": "integer"}, "sql": {"type": "integer"},
            "status": {"type": "string"}, "http_status": {"type": ["integer", "null"]},
            "issues": {"type": "integer"}, "console_url": link,
        },
        "required": ["id", "duration_us", "sql", "status", "http_status", "issues", "console_url"],
    });
    Some(match name {
        "find_traces" => json!({
            "type": "object",
            "properties": {"traces": {"type": "array", "items": {
                "type": "object",
                "properties": {
                    "id": {"type": "string"}, "kind": {"type": "string"}, "name": {"type": "string"},
                    "method": {"type": ["string", "null"]}, "path": {"type": ["string", "null"]},
                    "route": {"type": ["string", "null"]}, "status": {"type": "string"},
                    "http_status": {"type": ["integer", "null"]}, "duration_us": {"type": "integer"},
                    "sql": {"type": "integer"}, "issue_kinds": strings, "start_us": {"type": "integer"},
                    "console_url": link,
                },
                "required": [
                    "id", "kind", "name", "status", "duration_us", "sql", "issue_kinds", "start_us", "console_url",
                ],
            }}, "console": link},
            "required": ["traces", "console"],
        }),
        "compare_traces" => json!({
            "type": "object",
            "properties": {
                "before": side, "after": side,
                "issues": {
                    "type": "object",
                    "properties": {
                        "fixed": {"type": "array", "items": issue},
                        "new": {"type": "array", "items": issue},
                        "still": {"type": "array", "items": issue},
                    },
                    "required": ["fixed", "new", "still"],
                },
                "statements": {"type": "array", "items": {
                    "type": "object",
                    "properties": {"statement": {"type": "string"}, "before": {"type": "integer"}, "after": {"type": "integer"}},
                    "required": ["statement", "before", "after"],
                }},
                "console": link,
            },
            "required": ["before", "after", "issues", "statements", "console"],
        }),
        "check" => json!({
            "type": "object",
            "properties": {
                "verdict": {"type": "string", "enum": ["PASS", "FAIL"]},
                "endpoints": {"type": "array", "items": {
                    "type": "object",
                    "properties": {
                        "endpoint": {"type": "string"},
                        "verdict": {"type": "string", "enum": ["PASS", "FAIL"]},
                        "traces": strings,
                        "results": {"type": "array", "items": {
                            "type": "object",
                            "properties": {
                                "rule": {"type": "string", "enum": [
                                    "no_errors", "no_new_issues", "sql_max", "time_max_ms",
                                    "baseline_time", "baseline_sql", "previous",
                                ]},
                                "status": {"type": "string", "enum": ["ok", "fail", "info"]},
                                "text": {"type": "string"},
                                "trace": {"type": ["string", "null"]},
                            },
                            "required": ["rule", "status", "text", "trace"],
                        }},
                        "console_url": link,
                    },
                    "required": ["endpoint", "verdict", "traces", "results", "console_url"],
                }},
                "console": link,
            },
            "required": ["verdict", "endpoints", "console"],
        }),
        "report" => {
            let side = json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string"}, "duration_us": {"type": "integer"}, "sql": {"type": "integer"},
                    "status": {"type": "string"}, "http_status": {"type": ["integer", "null"]},
                    "issues": {"type": "integer"}, "console_url": link,
                },
                "required": ["id", "duration_us", "sql", "status", "http_status", "issues", "console_url"],
            });
            let placed = json!({
                "type": "object",
                "properties": {
                    "fingerprint": {"type": "string"}, "kind": {"type": "string"},
                    "title": {"type": "string"}, "culprit": {"type": "string"},
                    "file": {"type": ["string", "null"]}, "line": {"type": ["integer", "null"]},
                },
                "required": ["fingerprint", "kind", "title", "culprit", "file", "line"],
            });
            let path = json!({"type": ["string", "null"]});
            json!({
                "type": "object",
                "properties": {
                    "title": {"type": "string"}, "summary": {"type": "string"}, "endpoint": {"type": "string"},
                    "before": side, "after": side,
                    "issues": {
                        "type": "object",
                        "properties": {
                            "fixed": {"type": "array", "items": placed},
                            "new": {"type": "array", "items": placed},
                            "still": {"type": "array", "items": placed},
                        },
                        "required": ["fixed", "new", "still"],
                    },
                    "statements": {"type": "array", "items": {
                        "type": "object",
                        "properties": {"statement": {"type": "string"}, "before": {"type": "integer"}, "after": {"type": "integer"}},
                        "required": ["statement", "before", "after"],
                    }},
                    "files": {
                        "type": "object",
                        "properties": {"folder": path, "report": path, "before": path, "after": path},
                        "required": ["folder", "report", "before", "after"],
                    },
                    "values": {"type": "boolean"},
                    "markdown": {"type": "string"},
                    "console": link,
                },
                "required": [
                    "title", "summary", "endpoint", "before", "after", "issues", "statements", "files", "values",
                    "markdown", "console",
                ],
            })
        }
        _ => return None,
    })
}

/// A call that can't be answered: said to the model as the tool's result (`isError`), so it can correct itself.
pub(crate) struct Refusal(pub(crate) String);

impl From<ReadError> for Refusal {
    fn from(error: ReadError) -> Self {
        match error {
            ReadError::Search(message) => Self(message),
            ReadError::Store(error) => Self(format!("the store can't be read: {error}")),
        }
    }
}

impl From<tracepanel_store_local::Error> for Refusal {
    fn from(error: tracepanel_store_local::Error) -> Self {
        Self::from(ReadError::Store(error))
    }
}

pub(crate) fn string(args: &Value, key: &str) -> String {
    args.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned()
}

pub(crate) fn number(args: &Value, key: &str, default: i64, most: i64) -> i64 {
    args.get(key)
        .and_then(Value::as_i64)
        .map_or(default, |value| value.clamp(1, most))
}

pub(crate) fn required(args: &Value, key: &str) -> Result<String, Refusal> {
    let value = string(args, key);
    if value.is_empty() {
        return Err(Refusal(format!("{key} is required")));
    }
    Ok(value)
}

/// A tool's answer: the text, and for some tools the same as JSON.
pub(crate) struct Answer {
    pub(crate) text: String,
    pub(crate) structured: Option<Value>,
    /// What the session's record of the call needs that the answer doesn't say as JSON (the trace a request or a
    /// wait found), never sent to the client.
    pub(crate) facts: Value,
}

impl From<String> for Answer {
    fn from(text: String) -> Self {
        Self {
            text,
            structured: None,
            facts: Value::Null,
        }
    }
}

/// A known tool's answer; `None` for a tool that isn't one. `session`: the session the call is of, for `annotate`.
pub(crate) fn call(
    server: &Server,
    name: &str,
    args: &Value,
    session: Option<&str>,
) -> Option<Result<Answer, Refusal>> {
    let started = Instant::now();
    let answer = match name {
        "find_traces" => find_traces(server, args),
        "get_trace" => get_trace(server, args).map(Answer::from),
        "get_profile" => get_profile(server, args).map(Answer::from),
        "wait_for_trace" => wait_for_trace(server, args),
        "compare_traces" => compare_traces(server, args),
        "list_issues" => list_issues(server, args).map(Answer::from),
        "get_issue" => get_issue(server, args).map(Answer::from),
        "list_endpoints" => list_endpoints(server, args).map(Answer::from),
        "list_calls" => list_calls(server, args).map(Answer::from),
        "search_logs" => search_logs(server, args).map(Answer::from),
        "request" => crate::request::request(server, args, false),
        "request_write" => crate::request::request(server, args, true),
        "annotate" => crate::session::annotate(server, args, session),
        "check" => check_tool(server, args),
        "report" => crate::report::report(server, args),
        "baseline_save" => check::save_baseline(&server.dir, &string(args, "query"))
            .map(Answer::from)
            .map_err(Refusal),
        _ => return None,
    };
    Some(answer.map(|answer| Answer {
        text: with_silent(fit(answer.text), &server.silent_since(started)),
        ..answer
    }))
}

/// The answer saying which other projects' agents didn't answer, their traces left out of the chain: those that
/// have stopped, then those that didn't in time; before its console link, which ends it.
fn with_silent(mut answer: String, silent: &[Unanswered]) -> String {
    let agents = |stopped: bool| {
        let agents: Vec<String> = silent
            .iter()
            .filter(|agent| agent.stopped == stopped)
            .map(|agent| format!("{} ({})", agent.project, agent.console))
            .collect();
        (!agents.is_empty()).then(|| agents.join(", "))
    };
    let mut note = String::new();
    if let Some(agents) = agents(true) {
        note.push_str(&format!(
            "\nnote: the agent of {agents} didn't answer: it has stopped, and its traces down the chain are left \
             out until it runs again"
        ));
    }
    if let Some(agents) = agents(false) {
        note.push_str(&format!(
            "\nnote: the agent of {agents} didn't answer in time: its traces down the chain are left out"
        ));
    }
    let at = answer.rfind("\n\nconsole").unwrap_or(answer.len());
    answer.insert_str(at, &note);
    answer
}

/// The console of the project another project's trace in a chain is in: its agent's, as the console links it. None
/// for this project's traces.
fn neighbour_console(member: &Member) -> Option<Console> {
    let console = member.row.as_ref()?["console"].as_str()?.to_owned();
    Some(Console(Some(console)))
}

fn check_tool(server: &Server, args: &Value) -> Result<Answer, Refusal> {
    let rules = match args.get("rules") {
        None | Some(Value::Null) => None,
        Some(rules) => Some(Limits::from_json(rules).map_err(Refusal)?),
    };
    let request = check::Request {
        query: string(args, "query"),
        trace: string(args, "trace"),
        rules,
        ..check::Request::default()
    };
    let mut report = check::check(&server.dir, &request).map_err(Refusal)?;
    let links = check_links(server, &mut report.structured);
    report.text.push_str(&format!("\n\n{links}"));
    Ok(Answer {
        text: report.text,
        structured: Some(report.structured),
        facts: Value::Null,
    })
}

/// Where a check's endpoints are in the console: the newest trace of each, on the tab of what broke (its error, its
/// new issues, else its call tree). The text names those that failed (each that passed, when none did); the JSON gets
/// each endpoint's as `console_url`, and the first named as `console`, for clients that show the model the JSON.
fn check_links(server: &Server, structured: &mut Value) -> String {
    let console = server.console();
    let endpoints = structured["endpoints"]
        .as_array_mut()
        .map_or(&mut [][..], Vec::as_mut_slice);
    for endpoint in endpoints.iter_mut() {
        let broke = |rule: &str| {
            endpoint["results"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|result| result["rule"] == rule && result["status"] == "fail")
        };
        let tab = if broke("no_errors") {
            "error"
        } else if broke("no_new_issues") {
            "issues"
        } else {
            "tree"
        };
        let link = endpoint["traces"][0]
            .as_str()
            .and_then(|id| console.trace(id, Some(tab), None));
        endpoint["console_url"] = json!(link);
    }
    let failed = |endpoint: &&Value| endpoint["verdict"] == "FAIL";
    let shown: Vec<&Value> = if endpoints.iter().any(|endpoint| failed(&endpoint)) {
        endpoints.iter().filter(failed).collect()
    } else {
        endpoints.iter().collect()
    };
    let lines: Vec<(String, String)> = shown
        .iter()
        .take(5)
        .filter_map(|endpoint| {
            let link = endpoint["console_url"].as_str()?;
            Some((
                compact::text(endpoint, "endpoint").to_owned(),
                link.to_owned(),
            ))
        })
        .collect();
    structured["console"] = json!(lines.first().map(|(_, link)| link));
    if console.0.is_none() {
        return links::NOT_RUNNING.to_owned();
    }
    match lines.as_slice() {
        [(_, link)] => format!("console: {link}"),
        _ => {
            let rows: Vec<String> = lines
                .iter()
                .map(|(endpoint, link)| format!("\n  {endpoint}: {link}"))
                .collect();
            format!("console:{}", rows.concat())
        }
    }
}

/// Where a trace is in the console, on `tab`; on its issues' tab, each issue's row of the call tree too.
pub(crate) fn trace_links(server: &Server, doc: &Value, tab: &str) -> String {
    let console = server.console();
    let id = compact::text(doc, "id");
    let Some(link) = console.trace(id, Some(tab), None) else {
        return links::NOT_RUNNING.to_owned();
    };
    let mut out = format!("console: {link}");
    if tab == "issues" || tab == "error" {
        for issue in doc["issues"].as_array().into_iter().flatten().take(5) {
            if let Some(row) = links::issue_span(issue)
                .and_then(|span| console.trace(id, Some("tree"), Some(span)))
            {
                out.push_str(&format!("\n  {}: {row}", compact::text(issue, "title")));
            }
        }
    }
    out
}

fn store_ready(server: &Server) -> Result<(), Refusal> {
    if server.store.exists() {
        return Ok(());
    }
    Err(Refusal(check::no_store(&server.dir)))
}

fn lines(header: String, rows: Vec<String>, empty: &str) -> String {
    if rows.is_empty() {
        return empty.to_owned();
    }
    format!("{header}\n{}", rows.join("\n"))
}

fn find_traces(server: &Server, args: &Value) -> Result<Answer, Refusal> {
    store_ready(server)?;
    let query = string(args, "query");
    let page = server
        .reader
        .search_traces(&query, number(args, "limit", 10, 50), None)?;
    let now = search::now_us();
    let text = lines(
        format!("traces ({}, newest first):", page.items.len()),
        page.items
            .iter()
            .map(|row| trace_line(row, now, &|id| document(server, id).ok()))
            .collect(),
        "No traces match.",
    );
    let console = server.console();
    let list = console.list("traces", &query);
    let text = format!("{text}\n\n{}", Console::line(list.clone()));
    let traces: Vec<Value> = page
        .items
        .iter()
        .map(|row| {
            json!({
                "id": row["id"], "kind": row["kind"], "name": row["name"], "method": row["method"],
                "path": row["path"], "route": row["route"], "status": row["status"],
                "http_status": row["http_status"], "duration_us": compact::int(row, "duration"),
                "sql": compact::int(row, "queries"), "issue_kinds": row["issue_kinds"],
                "start_us": compact::int(row, "start"),
                "console_url": console.trace(compact::text(row, "id"), None, None),
            })
        })
        .collect();
    Ok(Answer {
        text,
        structured: Some(json!({"traces": traces, "console": list})),
        facts: Value::Null,
    })
}

/// The trace as stored, or why not.
pub(crate) fn document(server: &Server, id: &str) -> Result<Value, Refusal> {
    store_ready(server)?;
    let raw = server
        .reader
        .get_trace(id)?
        .ok_or_else(|| Refusal(format!("No trace {id}: find_traces lists the recent ones.")))?;
    serde_json::from_str(&raw)
        .map_err(|error| Refusal(format!("trace {id} can't be read: {error}")))
}

fn shown(server: &Server, doc: &Value, focus: Focus) -> Result<String, Refusal> {
    let related = server.reader.related(compact::text(doc, "id"))?;
    let mut answer = compact::trace(
        doc,
        &related,
        focus,
        server.values,
        search::now_us(),
        &|id| document(server, id).ok(),
    );
    let asked = Instant::now();
    let chain = server.chain(compact::text(doc, "id"), true)?;
    // An agent that didn't answer in time may have the traces of calls none answered: they aren't said untraced. Nor
    // are the calls an agent that stopped served, or others to their hosts.
    let silent = server.silent_since(asked);
    let late = silent.iter().any(|agent| !agent.stopped);
    let stopped: HashSet<&str> = silent
        .iter()
        .flat_map(|agent| agent.calls.iter().map(String::as_str))
        .collect();
    if let Some(chain) = &chain {
        if let Some(section) = chain_section(chain, compact::text(doc, "id")) {
            answer.push_str(&format!("\n\n{section}"));
        }
        if let Some(section) = untraced_section(chain, search::now_us(), &stopped).filter(|_| !late)
        {
            answer.push_str(&format!("\n\n{section}"));
        }
    }
    let tab = match focus {
        Focus::Issues => links::trace_tab(doc),
        Focus::Tree => "tree",
        Focus::Sql => "sql",
        Focus::Logs => "logs",
    };
    answer.push_str(&format!("\n\n{}", trace_links(server, doc, tab)));
    Ok(answer)
}

fn get_trace(server: &Server, args: &Value) -> Result<String, Refusal> {
    let id = required(args, "id")?;
    let focus = match string(args, "focus").as_str() {
        "" => Focus::Issues,
        name => Focus::parse(name).ok_or_else(|| {
            Refusal(format!(
                "focus is one of issues, tree, sql, logs; not {name}"
            ))
        })?,
    };
    let doc = document(server, &id)?;
    shown(server, &doc, focus)
}

fn get_profile(server: &Server, args: &Value) -> Result<String, Refusal> {
    let id = required(args, "id")?;
    let kind = match string(args, "kind").as_str() {
        "" => Kind::Cpu,
        name => Kind::parse(name)
            .ok_or_else(|| Refusal(format!("kind is cpu or memory; not {name}")))?,
    };
    let doc = document(server, &id)?;
    let top = number(args, "top", 10, 50) as usize;
    let chain = if flag(args, "chain", true) {
        chain_profiles(server, &id, kind, top)?
    } else {
        None
    };
    let own = profile::profile(&doc, kind, top);
    let body = match (own, &chain) {
        (Ok(body), _) => body,
        (Err(why), None) => return Err(Refusal(why)),
        (Err(_), Some(_)) => format!(
            "this trace: no {} profile; those of its chain follow.",
            kind.name()
        ),
    };
    let mut answer = format!("{id}  {}\n{body}", compact::trace_head(&doc));
    if let Some(chain) = chain {
        answer.push_str(&format!("\n\n{chain}"));
    }
    answer.push_str(&format!(
        "\n\n{}",
        Console::line(server.console().profile(&id, kind == Kind::Memory))
    ));
    Ok(answer)
}

/// The traces down a trace's chain of calls whose profile measured `kind`, by app in the order the apps came; the
/// trace itself left out.
fn profiled_chain(chain: &Chain, kind: Kind) -> Vec<(&str, Vec<&Value>)> {
    let mut apps: Vec<(&str, Vec<&Value>)> = Vec::new();
    for member in chain.members[1..]
        .iter()
        .filter(|member| profile::has(&member.doc, kind))
    {
        match apps.iter_mut().find(|(app, _)| *app == member.app()) {
            Some((_, docs)) => docs.push(&member.doc),
            None => apps.push((member.app(), vec![&member.doc])),
        }
    }
    apps
}

/// The profiles of `kind` down a trace's chain of calls, each app's apart (its traces merged); none without any.
fn chain_profiles(
    server: &Server,
    id: &str,
    kind: Kind,
    top: usize,
) -> Result<Option<String>, Refusal> {
    let Some(chain) = server.chain(id, true)? else {
        return Ok(None);
    };
    let apps = profiled_chain(&chain, kind);
    let traces: usize = apps.iter().map(|(_, docs)| docs.len()).sum();
    if traces == 0 {
        return Ok(None);
    }
    let mut out = format!(
        "chain: {} profiles of {} down its calls, each app's apart (never one profile across apps):",
        kind.name(),
        compact::count(traces as i64, "trace", "traces"),
    );
    for (app, docs) in apps {
        let Some(body) = profile::app_profile(&docs, kind, top) else {
            continue;
        };
        let ids: Vec<&str> = docs.iter().map(|doc| compact::text(doc, "id")).collect();
        let what = if docs.len() > 1 {
            format!(
                "{} added up",
                compact::count(docs.len() as i64, "trace", "traces")
            )
        } else {
            compact::trace_head(docs[0])
        };
        out.push_str(&format!("\n\n{app} · {what} · {}", ids.join(", ")));
        // Another project's: its profile is in that project's console.
        let link = chain
            .members
            .iter()
            .find(|member| member.id() == ids[0])
            .and_then(neighbour_console)
            .and_then(|console| console.profile(ids[0], kind == Kind::Memory));
        if let Some(link) = link {
            out.push_str(&format!(" · in its project's console: {link}"));
        }
        out.push_str(&format!("\n{body}"));
    }
    Ok(Some(out))
}

fn wait_for_trace(server: &Server, args: &Value) -> Result<Answer, Refusal> {
    let query = string(args, "query");
    let after = string(args, "after");
    let since = if after.is_empty() {
        search::now_us()
    } else {
        compact::int(&document(server, &after)?, "start")
    };
    let timeout = Duration::from_secs(number(args, "timeout_s", 30, 120) as u64);
    let deadline = Instant::now() + timeout;
    loop {
        if server.store.exists() {
            let page = server.reader.search_traces(&query, 20, None)?;
            // The first one recorded after: the request that was made, not what followed it.
            let found = page
                .items
                .iter()
                .filter(|row| {
                    compact::int(row, "start") > since && compact::text(row, "id") != after
                })
                .min_by_key(|row| compact::int(row, "start"));
            if let Some(row) = found {
                let doc = document(server, compact::text(row, "id"))?;
                return Ok(Answer {
                    text: shown(server, &doc, Focus::Issues)?,
                    structured: None,
                    facts: json!({"trace": compact::text(row, "id")}),
                });
            }
        }
        if Instant::now() >= deadline {
            let matching = if query.is_empty() {
                String::new()
            } else {
                format!(" matching `{query}`")
            };
            return Err(Refusal(format!(
                "No new trace{matching} in {} s. Is the app running with Tracepanel, and did the request reach it? \
                 find_traces shows what was recorded.",
                timeout.as_secs()
            )));
        }
        std::thread::sleep(server.poll);
    }
}

fn compare_traces(server: &Server, args: &Value) -> Result<Answer, Refusal> {
    let (old, new) = (required(args, "before")?, required(args, "after")?);
    let before = document(server, &old)?;
    let after = document(server, &new)?;
    let (mut answer, mut structured) = compact::compare(&before, &after);
    // Their profiles are their own: those of the traces down their calls are get_profile's.
    let mut chains = Vec::new();
    for id in [&old, &new] {
        if chains.contains(&format!("get_profile id:{id}")) {
            continue;
        }
        let chain = server.chain(id, true)?;
        if chain.is_some_and(|chain| !profiled_chain(&chain, Kind::Cpu).is_empty()) {
            chains.push(format!("get_profile id:{id}"));
        }
    }
    if !chains.is_empty() {
        answer.push_str(&format!(
            "\nnote: the profiles compared are the traces' own; those down their chain of calls → {}",
            chains.join(", ")
        ));
    }
    let console = server.console();
    let (before_link, after_link) = (
        console.trace(&old, Some(links::trace_tab(&before)), None),
        console.trace(&new, Some(links::trace_tab(&after)), None),
    );
    match (&before_link, &after_link) {
        (Some(before), Some(after)) => {
            answer.push_str(&format!(
                "\n\nconsole before: {before}\nconsole after:  {after}"
            ));
        }
        _ => answer.push_str(&format!("\n\n{}", links::NOT_RUNNING)),
    }
    // The links for clients that show the model the JSON, not the text.
    structured["before"]["console_url"] = json!(before_link);
    structured["after"]["console_url"] = json!(after_link);
    structured["console"] = json!(after_link);
    Ok(Answer {
        text: answer,
        structured: Some(structured),
        facts: Value::Null,
    })
}

fn list_issues(server: &Server, args: &Value) -> Result<String, Refusal> {
    store_ready(server)?;
    let query = string(args, "query");
    let rows = server
        .reader
        .list_issues(&query, number(args, "limit", 20, 100))?;
    let now = search::now_us();
    Ok(with_link(
        lines(
            format!("issues ({}, most recent first):", rows.len()),
            rows.iter()
                .map(|row| compact::issue_lines(row, now))
                .collect(),
            "No issues.",
        ),
        server.console().list("issues", &query),
    ))
}

fn get_issue(server: &Server, args: &Value) -> Result<String, Refusal> {
    store_ready(server)?;
    let fingerprint = required(args, "fingerprint")?;
    let detail = server
        .reader
        .issue_detail(&fingerprint, "", 1, 10)?
        .ok_or_else(|| Refusal(format!("No issue {fingerprint}: list_issues lists them.")))?;
    let now = search::now_us();
    let traces: Vec<String> = detail
        .get("traces")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| {
            format!(
                "  {}",
                trace_line(row, now, &|id| document(server, id).ok())
            )
        })
        .collect();
    Ok(with_link(
        format!(
            "{}\nfirst seen {}\n\nlatest traces:\n{}",
            compact::issue_lines(&detail, now),
            ago(compact::int(&detail, "first_seen"), now),
            traces.join("\n")
        ),
        server
            .console()
            .issue(&fingerprint, compact::text(&detail, "kind")),
    ))
}

fn list_endpoints(server: &Server, args: &Value) -> Result<String, Refusal> {
    store_ready(server)?;
    let query = string(args, "query");
    let rows = server
        .reader
        .list_endpoints(&query, number(args, "limit", 20, 100))?;
    let now = search::now_us();
    Ok(with_link(
        lines(
            format!("endpoints ({}, busiest first):", rows.len()),
            rows.iter()
                .map(|row| compact::endpoint_line(row, now))
                .collect(),
            "No endpoints.",
        ),
        server.console().list("endpoints", &query),
    ))
}

fn list_calls(server: &Server, args: &Value) -> Result<String, Refusal> {
    store_ready(server)?;
    if !string(args, "trace").is_empty() {
        return trace_calls(server, args);
    }
    let query = string(args, "query");
    let rows = server
        .reader
        .list_calls(&query, number(args, "limit", 20, 100))?;
    // A system's page lists its operations: the query's system:, else SQL's.
    let system = query
        .split_whitespace()
        .find_map(|term| term.strip_prefix("system:"))
        .unwrap_or("sql");
    let rest: Vec<&str> = query
        .split_whitespace()
        .filter(|term| !term.starts_with("system:"))
        .collect();
    Ok(with_link(
        lines(
            format!("calls ({}, heaviest first):", rows.len()),
            rows.iter().map(compact::call_lines).collect(),
            "No calls.",
        ),
        server
            .console()
            .list(&format!("calls/{system}"), &rest.join(" ")),
    ))
}

fn search_logs(server: &Server, args: &Value) -> Result<String, Refusal> {
    store_ready(server)?;
    if !string(args, "trace").is_empty() {
        return trace_logs(server, args);
    }
    let query = string(args, "query");
    let page = server
        .reader
        .search_logs(&query, number(args, "limit", 50, 200), None)?;
    let now = search::now_us();
    Ok(with_link(
        lines(
            format!("logs ({}, newest first):", page.items.len()),
            page.items
                .iter()
                .map(|row| compact::log_line(row, now))
                .collect(),
            "No log records match.",
        ),
        server.console().list("logs", &query),
    ))
}

/// An answer, then its console link (or how to start the console).
fn with_link(answer: String, link: Option<String>) -> String {
    format!("{answer}\n\n{}", Console::line(link))
}

/// The one span `span` names, if it names one (not several, not a chain trace's id): the row a link picks.
fn one_span(args: &Value) -> Option<String> {
    let span = string(args, "span");
    (!span.is_empty() && !span.contains(',') && !links::is_trace_id(&span)).then_some(span)
}

fn flag(args: &Value, key: &str, default: bool) -> bool {
    args.get(key).and_then(Value::as_bool).unwrap_or(default)
}

/// The chain of the trace `trace` names (its own alone without `chain`), and the part `span` and `only` ask for.
fn scope_args(server: &Server, args: &Value) -> Result<(String, Chain, Selection), Refusal> {
    let id = string(args, "trace");
    let chain = server
        .chain(&id, flag(args, "chain", true))?
        .ok_or_else(|| Refusal(format!("No trace {id}: find_traces lists the recent ones.")))?;
    let selection = Selection {
        targets: string(args, "span")
            .split(',')
            .map(str::trim)
            .filter(|span| !span.is_empty())
            .map(str::to_owned)
            .collect(),
        only: flag(args, "only", false),
    };
    Ok((id, chain, selection))
}

/// A trace's calls of one family, its chain's with `chain`, under `span`: added up, then each statement or endpoint
/// they repeat, the most first.
fn trace_calls(server: &Server, args: &Value) -> Result<String, Refusal> {
    let (id, chain, selection) = scope_args(server, args)?;
    let family = match string(args, "system").as_str() {
        "" | "db" => "sql".to_owned(),
        "http.client" => "http".to_owned(),
        other => other.to_owned(),
    };
    let calls = chain.select(&selection).calls(&family);
    let summary = call_summary(&calls);
    let head = format!(
        "{family} calls of {id}{}{}: {}",
        if chain.members.len() > 1 {
            " and its chain"
        } else {
            ""
        },
        if selection.targets.is_empty() {
            String::new()
        } else {
            format!(" under {}", selection.targets.join(","))
        },
        compact::call_summary_line(&summary),
    );
    let tab = match family.as_str() {
        "sql" | "cache" | "http" => family.as_str(),
        _ => "tree",
    };
    let link = server
        .console()
        .trace(&id, Some(tab), one_span(args).as_deref());
    if calls.is_empty() {
        return Ok(with_link(head, link));
    }
    let rows: Vec<String> = summary["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .take(number(args, "limit", 20, 100) as usize)
        .map(compact::scope_group_line)
        .collect();
    Ok(with_link(format!("{head}\n{}", rows.join("\n")), link))
}

/// A trace's records, its chain's with `chain`, under `span`: in time order, added up first.
fn trace_logs(server: &Server, args: &Value) -> Result<String, Refusal> {
    let (id, chain, selection) = scope_args(server, args)?;
    let scope = chain.select(&selection);
    let logs = scope.logs();
    let start = compact::int(&chain.members[0].doc, "start");
    let limit = number(args, "limit", 50, 200) as usize;
    let summary = log_summary(&logs, scope.window);
    let mut head = format!(
        "logs of {id}{}{} ({} in {}):",
        if chain.members.len() > 1 {
            " and its chain"
        } else {
            ""
        },
        if selection.targets.is_empty() {
            String::new()
        } else {
            format!(" under {}", selection.targets.join(","))
        },
        compact::count(logs.len() as i64, "record", "records"),
        compact::count(chain.members.len() as i64, "trace", "traces"),
    );
    let link = server
        .console()
        .trace(&id, Some("logs"), one_span(args).as_deref());
    if logs.is_empty() {
        return Ok(with_link(format!("{head}\nNo log records."), link));
    }
    head.push_str(&format!("\n{}", compact::scope_counts(&summary)));
    if !summary["first_error"].is_null() {
        head.push_str(&format!(
            "\nfirst error: {}",
            compact::scope_log_line(&summary["first_error"], start)
        ));
    }
    let more = if logs.len() > limit {
        format!(
            "\n… {} more: raise limit or narrow with span",
            logs.len() - limit
        )
    } else {
        String::new()
    };
    let rows: Vec<String> = logs
        .iter()
        .take(limit)
        .map(|log| compact::scope_log_line(log, start))
        .collect();
    Ok(with_link(
        format!("{head}\n{}{more}", rows.join("\n")),
        link,
    ))
}

/// The traces down a trace's chain of calls, when it has any: their apps, and their warnings and worse (the trace's
/// own are in its logs).
fn chain_section(chain: &Chain, id: &str) -> Option<String> {
    if chain.members.len() < 2 {
        return None;
    }
    let start = compact::int(&chain.members[0].doc, "start");
    let mut apps: Vec<&str> = Vec::new();
    for member in &chain.members[1..] {
        if !apps.contains(&member.app()) {
            apps.push(member.app());
        }
    }
    let loud: Vec<Value> = chain
        .select(&Selection::default())
        .logs()
        .into_iter()
        .filter(|log| {
            log["trace_id"] != id
                && (compact::is_dump(log)
                    || matches!(
                        compact::text(log, "level"),
                        "warning" | "error" | "critical"
                    ))
        })
        .collect();
    let listed = chain.members.len() - 1;
    // A limit left some out: the counts below are of the first ones.
    let cut = if chain.left_out > 0 {
        format!(", the first {listed} of {}", listed + chain.left_out)
    } else {
        String::new()
    };
    let mut out = format!(
        "chain: {} down its calls ({}){cut}; logs → search_logs trace:{id}",
        compact::count(listed as i64, "trace", "traces"),
        apps.join(", ")
    );
    out.push_str(&neighbours_lines(chain));
    let profiled = profiled_chain(chain, Kind::Cpu);
    if !profiled.is_empty() {
        let traces: usize = profiled.iter().map(|(_, docs)| docs.len()).sum();
        let names: Vec<&str> = profiled.iter().map(|(app, _)| *app).collect();
        out.push_str(&format!(
            "\nprofiled down its calls: {} ({}) → get_profile id:{id}",
            compact::count(traces as i64, "trace", "traces"),
            names.join(", ")
        ));
    }
    for (at, issue) in chain_issues(chain) {
        out.push_str(&format!(
            "\nissue across apps on {}: {} → list_calls trace:{id}\n  hint: {}",
            chain.members[at].app(),
            compact::text(&issue, "title"),
            compact::text(&issue, "hint"),
        ));
        if !cut.is_empty() {
            out.push_str(&format!(
                "\n  counted in the first {listed} traces of {}: there are more",
                listed + chain.left_out
            ));
        }
    }
    if !loud.is_empty() {
        let dumps = if loud.iter().any(compact::is_dump) {
            ", and dumps"
        } else {
            ""
        };
        out.push_str(&format!(
            "\ntheir warnings and worse{dumps} ({}):",
            loud.len()
        ));
        for log in loud.iter().take(10) {
            out.push_str(&format!("\n  {}", compact::scope_log_line(log, start)));
        }
    }
    Some(out)
}

/// How many of another project's traces in a chain are named, each with its link into that project's console.
const NEIGHBOUR_TRACES: usize = 3;

/// The traces of a chain that other projects' agents hold, by project: how many, the first few with their link into
/// that project's console. Empty when the chain stays in this project.
fn neighbours_lines(chain: &Chain) -> String {
    let mut projects: Vec<(&str, Vec<&Member>)> = Vec::new();
    for member in &chain.members[1..] {
        let Some(project) = member.project.as_deref() else {
            continue;
        };
        match projects.iter_mut().find(|(each, _)| *each == project) {
            Some((_, members)) => members.push(member),
            None => projects.push((project, vec![member])),
        }
    }
    let mut out = String::new();
    for (project, members) in projects {
        out.push_str(&format!(
            "\nin project {project}, from its agent: {}",
            compact::count(members.len() as i64, "trace", "traces")
        ));
        for member in members.iter().take(NEIGHBOUR_TRACES) {
            let link = neighbour_console(member)
                .and_then(|console| console.trace(member.id(), None, None))
                .unwrap_or_default();
            out.push_str(&format!(
                "\n  {}  {} → {link}",
                member.id(),
                compact::trace_head(&member.doc)
            ));
        }
        if members.len() > NEIGHBOUR_TRACES {
            out.push_str(&format!("\n  … {} more", members.len() - NEIGHBOUR_TRACES));
        }
    }
    out
}

/// The kinds of span that call another service, which answers with a trace when it records them.
const CALL_KINDS: [&str; 4] = ["http.client", "grpc", "rpc", "otel"];
/// How long after it ended a call's trace is waited for (µs), as the console waits: then it is not coming.
const WAITED_US: i64 = 5_000_000;

/// Where a call went: its URL's host and port, else its peer's address.
fn call_host(span: &Value) -> Option<String> {
    let attrs = &span["attrs"];
    if let Some(url) = attrs["url.full"]
        .as_str()
        .or_else(|| attrs["http.url"].as_str())
    {
        let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
        if !host.is_empty() {
            return Some(host.to_string());
        }
    }
    let address = attrs["server.address"]
        .as_str()
        .or_else(|| attrs["net.peer.name"].as_str())
        .filter(|address| !address.is_empty())?;
    let port = attrs
        .get("server.port")
        .or_else(|| attrs.get("net.peer.port"))
        .filter(|port| port.is_number() || port.is_string())
        .map(|port| {
            port.as_str()
                .map_or_else(|| port.to_string(), str::to_string)
        });
    Some(port.map_or_else(|| address.to_string(), |port| format!("{address}:{port}")))
}

/// A call that carried the trace on: a service that records traces answers it with one.
fn carries(span: &Value) -> bool {
    CALL_KINDS.contains(&compact::text(span, "kind"))
        && span["attrs"]["w3c.span_id"]
            .as_str()
            .is_some_and(|id| !id.is_empty())
        && span["attrs"].get("messaging.system").is_none()
}

/// The calls down the chain no trace answered and none will, as the console says them ("not traced"): they carried
/// the trace on, ended (not cut short) more than WAITED_US ago, and no call of the chain to the same host was answered,
/// nor served by an agent that stopped (`stopped`, the calls its store has). None when a limit left traces out of the
/// chain.
fn untraced_section(chain: &Chain, now: i64, stopped: &HashSet<&str>) -> Option<String> {
    if chain.capped {
        return None;
    }
    let answered: HashSet<(usize, &str)> = chain
        .members
        .iter()
        .filter_map(|member| Some((member.parent?, member.via.as_deref()?)))
        .collect();
    let calls: Vec<(&Value, bool)> = chain
        .members
        .iter()
        .enumerate()
        .flat_map(|(at, member)| {
            let answered = &answered;
            member.doc["spans"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|span| carries(span))
                .map(move |span| {
                    let id = compact::text(span, "id");
                    (span, answered.contains(&(at, id)) || stopped.contains(id))
                })
        })
        .collect();
    let known: HashSet<String> = calls
        .iter()
        .filter(|(_, served)| *served)
        .filter_map(|(span, _)| call_host(span))
        .collect();
    let mut hosts: Vec<(String, Vec<String>)> = Vec::new();
    for (span, served) in calls {
        let cut = span["attrs"]["http.unfinished"] == true;
        let ended = compact::int(span, "start") + compact::int(span, "duration");
        let Some(host) = call_host(span) else {
            continue;
        };
        if served || cut || known.contains(&host) || now - ended < WAITED_US {
            continue;
        }
        let name = compact::text(span, "name").to_string();
        match hosts.iter_mut().find(|(each, _)| *each == host) {
            Some((_, names)) => names.push(name),
            None => hosts.push((host, vec![name])),
        }
    }
    if hosts.is_empty() {
        return None;
    }
    let mut out = String::from(
        "not traced (these hosts send no traces to Tracepanel: what ran there isn't recorded):",
    );
    for (host, names) in hosts {
        let calls = compact::count(names.len() as i64, "call", "calls");
        out.push_str(&format!("\n  {host}: {calls}, as {}", names[0]));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracepanel_store_local::Member;

    fn member(id: &str, project: Option<&str>) -> Member {
        Member {
            doc: json!({"id": id, "kind": "http", "name": "GET /authors/1", "start": 0, "duration": 1000,
                        "status": "ok", "attrs": {"service.name": "api"}, "spans": [], "logs": []}),
            parent: project.map(|_| 0),
            via: project.map(|_| "CALL".to_owned()),
            level: usize::from(project.is_some()),
            shift: 0,
            project: project.map(str::to_owned),
            row: None,
        }
    }

    #[test]
    fn a_cut_chain_says_how_many_it_holds_of_how_many() {
        let mut chain = Chain {
            members: vec![
                member("ROOT", None),
                member("API1", Some("api")),
                member("API2", Some("api")),
            ],
            capped: true,
            left_out: 3,
        };

        let cut = chain_section(&chain, "ROOT").unwrap();
        chain.left_out = 0;
        chain.capped = false;
        let whole = chain_section(&chain, "ROOT").unwrap();

        assert_eq!(
            cut.lines().next(),
            Some(
                "chain: 2 traces down its calls (api), the first 2 of 5; logs → search_logs trace:ROOT"
            )
        );
        assert_eq!(
            whole.lines().next(),
            Some("chain: 2 traces down its calls (api); logs → search_logs trace:ROOT")
        );
    }
}
