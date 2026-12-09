//! Local SQLite storage: a project's traces, logs, queries, emails and issues, and the console's reads of them. Some
//! conventions come from the store's Python origins and show in the API: "falsy" values fall back to defaults,
//! attribute values are compared as Python's `str()` writes them, booleans are 0/1.

use rusqlite::types::Value as Sql;
use rusqlite::{Connection, params};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use tracepanel_protocol::{Received, Span, Trace};

pub mod search;
use search::{Compiler, SearchError, Term};

mod agent;
mod aws;
mod groups;
mod read;
mod scope;
mod searches;
mod services;
mod slow;
mod stats;
mod values;
mod workflow;
mod write;

use read::*;
use scope::shifted;
use searches::*;
use services::*;
use stats::*;
use values::*;
use workflow::*;
use write::*;

pub use agent::{AgentCall, AgentSession, MAX_SESSIONS, NOTE_CHARS};
pub use read::{Page, ReadError, Reader};
/// The store's errors (SQLite's).
pub use rusqlite::Error;
pub use scope::{
    CALL_TRACES, CHAIN_ASK_TIME, CHAIN_LEVELS, CHAIN_TRACES, Calls, Chain, Member, Neighbours,
    Remote, SCOPE_LOGS, Scope, Selection, Served, ServedCalls, Unanswered, W3cCall, call_summary,
    chain_issues, log_summary, no_remote,
};
pub use stats::{SLOW_ACTION_US, SLOW_REQUEST_US, SLOW_VIEW_US, slow_from, slow_rule, stats};
pub use tracepanel_analysis::calls::{call_key, query_fingerprint};
pub use write::{DEFAULT_MAX_TRACES, SCHEMA, Store, path_in, version};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_from_the_schema() {
        assert!(version().chars().all(|char| char.is_ascii_digit()));
    }

    /// A request that reads three users through Django's cache (on Redis), a Redis GET under each, and one direct
    /// INCR that fails.
    fn cached_request() -> Received {
        let mut spans = vec![serde_json::json!({
            "id": "root", "parent_id": null, "kind": "http", "name": "GET /", "start": 0, "duration": 100,
            "status": "ok", "attrs": {},
        })];
        for n in 1..=3 {
            spans.push(serde_json::json!({
                "id": format!("c{n}"), "parent_id": "root", "kind": "cache", "name": "cache.get", "start": n,
                "duration": 3, "status": "ok", "attrs": {
                    "cache.alias": "default", "cache.system": "redis", "cache.op": "get", "cache.key": format!("user:{n}"),
                    "cache.hit": n == 1, "code.origin": "app/views.py:10 in feed",
                },
            }));
            spans.push(serde_json::json!({
                "id": format!("r{n}"), "parent_id": format!("c{n}"), "kind": "redis", "name": format!("GET :1:user:{n}"),
                "start": n, "duration": 2, "status": "ok", "attrs": {
                    "db.system": "redis", "db.operation": "GET", "redis.alias": "redis", "redis.key": format!(":1:user:{n}"),
                    "code.origin": "app/views.py:10 in feed",
                },
            }));
        }
        spans.push(serde_json::json!({
            "id": "incr", "parent_id": "root", "kind": "redis", "name": "INCR hits", "start": 9, "duration": 1,
            "status": "error", "attrs": {
                "db.system": "redis", "db.operation": "INCR", "redis.alias": "redis", "redis.key": "hits",
                "code.origin": "app/views.py:12 in feed",
            },
        }));
        let doc = serde_json::json!({
            "id": "t1", "kind": "http", "name": "GET /", "start": 0, "duration": 100, "status": "ok",
            "attrs": {"service.name": "shop"}, "spans": spans, "logs": [], "errors": [], "links": [], "issues": [],
        });
        Received {
            trace: serde_json::from_value(doc.clone()).unwrap(),
            doc: doc.to_string(),
        }
    }

    /// `cached_request` as the trace `id`, started at `start`.
    fn request_as(id: &str, start: i64) -> Received {
        let mut doc: Value = serde_json::from_str(&cached_request().doc).unwrap();
        doc["id"] = id.into();
        doc["start"] = start.into();
        Received {
            trace: serde_json::from_value(doc.clone()).unwrap(),
            doc: doc.to_string(),
        }
    }

    /// A view of the browser's: `/path` by `trigger`, at `start` for `duration` µs, with a call when `called`.
    fn view(
        id: &str,
        path: &str,
        trigger: &str,
        start: i64,
        duration: i64,
        called: bool,
    ) -> Received {
        let mut spans = vec![serde_json::json!({
            "id": format!("{id}-root"), "parent_id": null, "kind": "page", "name": path, "start": start,
            "duration": duration, "status": "ok", "attrs": {},
        })];
        if called {
            spans.push(serde_json::json!({
                "id": format!("{id}-call"), "parent_id": format!("{id}-root"), "kind": "http.client",
                "name": "POST 127.0.0.1:4000/", "start": start, "duration": duration, "status": "ok",
                "attrs": {"http.request.method": "POST", "url.full": "http://127.0.0.1:4000/"},
            }));
        }
        let doc = serde_json::json!({
            "id": id, "kind": "page", "name": path, "start": start, "duration": duration, "status": "ok",
            "attrs": {"service.name": "web", "page.path": path, "page.trigger": trigger, "user_agent.original": "UA"},
            "spans": spans, "logs": [], "errors": [], "links": [], "issues": [],
        });
        Received {
            trace: serde_json::from_value(doc.clone()).unwrap(),
            doc: doc.to_string(),
        }
    }

    #[test]
    fn a_view_the_spa_redirected_from_at_once_folds_into_the_view_it_sent_to() {
        let dir =
            std::env::temp_dir().join(format!("tracepanel-store-redirect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        let second = 1_000_000;
        // A route that sends on as it renders, twice in a row; a page's load that redirects (it has the load's
        // time); a view that called before the route changed; a view left two seconds later.
        let sent = [
            ("A1", "/sms", "navigation", 0, 0, false),
            ("A2", "/sms/list", "navigation", 2_000, 0, false),
            ("A3", "/sms/list/all", "navigation", 3_000, 900_000, true),
            ("L1", "/home", "load", 5 * second, 30_000, false),
            (
                "L2",
                "/home/feed",
                "navigation",
                5 * second + 30_000,
                0,
                false,
            ),
            ("C1", "/books", "navigation", 10 * second, 40_000, true),
            (
                "C2",
                "/books/1",
                "navigation",
                10 * second + 40_000,
                5_000,
                false,
            ),
            ("S1", "/authors", "navigation", 20 * second, 0, false),
            ("S2", "/authors/1", "navigation", 22 * second, 0, false),
        ];
        // Each as the browser sends it: once it ended, the one before it stored already.
        for (id, path, trigger, start, duration, called) in sent {
            store
                .write(&[view(id, path, trigger, start, duration, called)])
                .unwrap();
        }
        let reader = Reader::new(&path);

        let listed: Vec<(Value, Value)> = reader
            .list_traces(&[], 50)
            .unwrap()
            .iter()
            .rev()
            .map(|row| (row["id"].clone(), row["name"].clone()))
            .collect();
        let from = |id: &str| -> Value {
            let doc: Value = serde_json::from_str(&reader.get_trace(id).unwrap().unwrap()).unwrap();
            doc["attrs"]["page.redirected_from"].clone()
        };

        assert_eq!(
            listed,
            [
                ("A3".into(), "/sms/list/all".into()),
                ("L1".into(), "/home".into()),
                ("L2".into(), "/home/feed".into()),
                ("C1".into(), "/books".into()),
                ("C2".into(), "/books/1".into()),
                ("S1".into(), "/authors".into()),
                ("S2".into(), "/authors/1".into()),
            ]
        );

        // The first of a chain of redirects; none where the view before stayed.
        assert_eq!(
            ["A3", "L2", "C2", "S2"].map(from),
            [Value::from("/sms"), Value::Null, Value::Null, Value::Null]
        );

        assert_eq!(reader.counts(None).unwrap()["sections"]["pages"], 7);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rpc_calls_served_are_listed_by_method() {
        let dir = std::env::temp_dir().join(format!("tracepanel-store-rpc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        let call = |id: &str, method: &str, status: &str| {
            let doc = serde_json::json!({
                "id": id, "kind": "rpc", "name": format!("helloworld.Greeter/{method}"), "start": 0, "duration": 2000,
                "status": status, "attrs": {"service.name": "greeter", "rpc.system": "grpc"},
                "spans": [], "logs": [], "errors": [], "links": [], "issues": [],
            });
            Received {
                trace: serde_json::from_value(doc.clone()).unwrap(),
                doc: doc.to_string(),
            }
        };
        store
            .write(&[
                call("R1", "SayHello", "ok"),
                call("R2", "SayHello", "error"),
                call("R3", "SayBye", "ok"),
            ])
            .unwrap();
        let reader = Reader::new(&path);

        let rows = reader.list_rpcs("", 50).unwrap();
        let listed: Vec<(Value, Value, Value, Value)> = rows
            .iter()
            .map(|row| {
                (
                    row["rpc"].clone(),
                    row["system"].clone(),
                    row["calls"].clone(),
                    row["failures"].clone(),
                )
            })
            .collect();
        assert_eq!(
            listed,
            [
                (
                    "helloworld.Greeter/SayHello".into(),
                    "grpc".into(),
                    2.into(),
                    1.into()
                ),
                (
                    "helloworld.Greeter/SayBye".into(),
                    "grpc".into(),
                    1.into(),
                    0.into()
                ),
            ]
        );
        assert_eq!(reader.list_rpcs("rpc:*Bye", 50).unwrap().len(), 1);
        assert_eq!(reader.counts(None).unwrap()["sections"]["rpc"], 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotation_keeps_the_newest_traces_and_only_their_rows() {
        let dir =
            std::env::temp_dir().join(format!("tracepanel-store-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        store.max_traces = 10;
        for n in 0..30 {
            store.write(&[request_as(&format!("t{n:02}"), n)]).unwrap();
        }
        // Sent again: its first copy's rows go.
        store.write(&[request_as("t29", 29)]).unwrap();
        let db = rusqlite::Connection::open(&path).unwrap();
        let ids = |sql: &str| -> Vec<String> {
            let mut statement = db.prepare(sql).unwrap();
            statement
                .query_map([], |row| row.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        };

        let kept: Vec<String> = (20..30).map(|n| format!("t{n}")).collect();
        assert_eq!(ids("SELECT id FROM traces ORDER BY id"), kept);
        for table in ["calls", "peers"] {
            assert_eq!(
                ids(&format!(
                    "SELECT DISTINCT trace_id FROM {table} ORDER BY trace_id"
                )),
                kept,
                "{table}"
            );
        }
        // Seven calls a trace (three cache gets, three Redis GETs, an INCR), the one sent twice included.
        assert_eq!(ids("SELECT COUNT(*) || '' FROM calls"), ["70"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotation_keeps_the_issues_whole_and_drops_links_to_traces_gone() {
        let dir = std::env::temp_dir().join(format!(
            "tracepanel-store-prune-issues-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        store.max_traces = 2;
        let issue = |fingerprint: &str| {
            serde_json::json!({"fingerprint": fingerprint, "fingerprint_version": 1, "kind": "error",
                               "title": fingerprint, "culprit": null, "hint": null})
        };
        let trace = |id: &str, start: i64, fingerprint: &str, sent_by: Option<&str>| {
            let links: Vec<Value> = sent_by
                .map(|sender| serde_json::json!({"kind": "sent_by", "trace_id": sender, "span_id": "S"}))
                .into_iter()
                .collect();
            let doc = serde_json::json!({
                "id": id, "kind": "task", "name": "BookEvents.onAnnounced", "start": start, "duration": 1,
                "status": "error", "attrs": {"service.name": "shop"}, "spans": [], "logs": [], "errors": [],
                "links": links, "issues": [issue(fingerprint)],
            });
            Received {
                trace: serde_json::from_value(doc.clone()).unwrap(),
                doc: doc.to_string(),
            }
        };
        // Each write rotates (a limit of 2): t0 and t1 go.
        for received in [
            trace("t0", 0, "G", None),
            trace("t1", 1, "F", None),
            trace("t2", 2, "F", Some("t0")),
            trace("t3", 3, "F", None),
        ] {
            store.write(&[received]).unwrap();
        }
        let db = rusqlite::Connection::open(&path).unwrap();
        let issues: Vec<(String, i64, i64, i64, String)> = db
            .prepare(
                "SELECT fingerprint, occurrences, first_seen, last_seen, last_trace_id FROM issues",
            )
            .unwrap()
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let links: i64 = db
            .query_row("SELECT count(*) FROM links", [], |row| row.get(0))
            .unwrap();

        // Every time it happened, rotated out or not: G keeps its one occurrence with no trace left, F its three.
        assert_eq!(
            issues,
            [
                ("G".to_owned(), 1, 0, 0, "t0".to_owned()),
                ("F".to_owned(), 3, 1, 3, "t3".to_owned())
            ]
        );
        assert_eq!(links, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_trace_is_found_by_any_of_its_spans_by_name() {
        let dir = std::env::temp_dir().join(format!(
            "tracepanel-store-span-search-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        let trace = |id: &str, block: &str| {
            let doc = serde_json::json!({
                "id": id, "kind": "http", "name": "GET /report", "start": 0, "duration": 10, "status": "ok",
                "attrs": {"service.name": "shop"}, "logs": [], "errors": [], "links": [], "issues": [],
                "spans": [
                    {"id": "R", "parent_id": null, "kind": "http", "name": "GET /report", "start": 0, "duration": 10,
                     "status": "ok", "attrs": {}},
                    {"id": "B", "parent_id": "R", "kind": "function", "name": block, "start": 1, "duration": 5,
                     "status": "ok", "attrs": {}},
                ],
            });
            Received {
                trace: serde_json::from_value(doc.clone()).unwrap(),
                doc: doc.to_string(),
            }
        };
        store
            .write(&[
                trace("A", "reports.build_pdf"),
                trace("B", "reports.send_mail"),
                request_as("C", 9),
            ])
            .unwrap();
        let reader = Reader::new(&path);
        let ids = |query: &str| -> Vec<String> {
            let mut found: Vec<String> = reader
                .search_traces(query, 50, None)
                .unwrap()
                .items
                .iter()
                .map(|trace| trace["id"].as_str().unwrap().to_owned())
                .collect();
            found.sort();
            found
        };

        assert_eq!(ids("span:reports.build_pdf"), ["A"]);
        assert_eq!(ids("span:reports.*"), ["A", "B"]);
        assert_eq!(ids("span!=reports.build_pdf"), ["B", "C"]);
        // A call by its name too, from calls: the spans table holds the other spans alone.
        assert_eq!(ids("span:INCR*"), ["C"]);
        let rows: i64 = rusqlite::Connection::open(&path)
            .unwrap()
            .query_row(
                "SELECT count(*) FROM spans WHERE trace_id = 'C'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(rows, 0);
        // The root is the trace itself, found by its name already.
        assert_eq!(ids("span:GET /report"), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stored_trace_says_when_the_agent_received_it() {
        let dir =
            std::env::temp_dir().join(format!("tracepanel-store-received-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        let before = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_micros() as i64;

        store.write(&[request_as("r1", 5)]).unwrap();
        let doc: Value =
            serde_json::from_str(&Reader::new(&path).get_trace("r1").unwrap().unwrap()).unwrap();

        // By the agent's clock, the app's own times left as sent.
        assert!(doc["received"].as_i64().unwrap() >= before);
        assert_eq!(doc["start"], 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_table_with_rows_per_trace_is_cleared_with_its_trace() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(SCHEMA).unwrap();
        let tables: Vec<String> = db
            .prepare(
                "SELECT m.name FROM sqlite_master m, pragma_table_info(m.name) c
                 WHERE m.type = 'table' AND c.name = 'trace_id' ORDER BY m.name",
            )
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let mut cleared: Vec<String> = write::PER_TRACE
            .iter()
            .chain(&write::AGENT_PER_TRACE)
            .map(|table| (*table).to_owned())
            .collect();
        cleared.sort();

        // A table missing here keeps its rows after rotation removes their trace.
        assert_eq!(tables, cleared);
    }

    /// A trace of `service` with W3C ids: called through `parent` (another trace's span), calling out through `out`.
    fn w3c_trace(
        id: &str,
        service: &str,
        start: i64,
        parent: Option<&str>,
        out: Option<&str>,
    ) -> Received {
        let mut attrs = serde_json::json!({
            "service.name": service, "service.role": "web", "w3c.trace_id": "4bf92f3577b34da6a3ce929d0e0e4736",
        });
        if let Some(parent) = parent {
            attrs["w3c.parent_span_id"] = parent.into();
        }
        let spans: Vec<Value> = out
            .map(|out| {
                serde_json::json!({
                    "id": format!("{id}-call"), "parent_id": null, "kind": "http.client", "name": "POST billing/charge",
                    "start": start + 1, "duration": 5, "status": "ok", "attrs": {
                        "http.method": "POST", "server.address": "billing", "server.port": 8000,
                        "url.full": "http://billing:8000/charge", "w3c.span_id": out,
                    },
                })
            })
            .into_iter()
            .collect();
        let doc = serde_json::json!({
            "id": id, "kind": "http", "name": "POST /charge", "start": start, "duration": 10,
            "status": if out.is_some() { "ok" } else { "error" }, "attrs": attrs, "spans": spans,
            "logs": [], "errors": [], "links": [], "issues": [],
        });
        Received {
            trace: serde_json::from_value(doc.clone()).unwrap(),
            doc: doc.to_string(),
        }
    }

    #[test]
    fn a_snapshot_holds_the_trace_and_its_whole_chain_without_what_stays_local() {
        let dir =
            std::env::temp_dir().join(format!("tracepanel-store-snapshot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        let mut shop: Value =
            serde_json::from_str(&w3c_trace("SHOP", "shop", 0, None, Some("00f067aa0ba902b7")).doc)
                .unwrap();
        shop["attrs"]["user.email"] = "ann@example.com".into();
        shop["spans"][0]["attrs"]["db.params"] = serde_json::json!([42]);
        let shop = Received {
            trace: serde_json::from_value(shop.clone()).unwrap(),
            doc: shop.to_string(),
        };
        // SHOP calls BILLING, which calls LEDGER, whose call another project's agent answered.
        store
            .write(&[
                shop,
                w3c_trace(
                    "BILLING",
                    "billing",
                    2,
                    Some("00f067aa0ba902b7"),
                    Some("00f067aa0ba902b8"),
                ),
                w3c_trace(
                    "LEDGER",
                    "ledger",
                    4,
                    Some("00f067aa0ba902b8"),
                    Some("00f067aa0ba902b9"),
                ),
            ])
            .unwrap();
        let reader = Reader::new(&path);
        let audit: Value =
            serde_json::from_str(&w3c_trace("AUDIT", "audit", 1_000, None, None).doc).unwrap();
        let row = serde_json::json!({"span_id": "LEDGER-call", "trace": {"id": "AUDIT"},
                                     "console": "http://127.0.0.1:7071/", "project": "audit"});
        let remote = |calls: Calls| -> ServedCalls {
            if !matches!(calls, Calls::Of("LEDGER")) {
                return Ok(Vec::new());
            }
            Ok(vec![Served {
                via: "LEDGER-call".to_owned(),
                doc: audit.clone(),
                project: "audit".to_owned(),
                row: row.clone(),
                calls: Vec::new(),
            }])
        };

        let shared = reader.snapshot("SHOP", false, &remote).unwrap().unwrap();
        let with_values = reader.snapshot("SHOP", true, &no_remote).unwrap().unwrap();

        assert_eq!(
            (&shared["root"], &shared["values"], &shared["format"]),
            (&Value::from("SHOP"), &Value::from(false), &Value::from(1))
        );
        let ids = |map: &Value| map.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        assert_eq!(
            ids(&shared["traces"]),
            ["AUDIT", "BILLING", "LEDGER", "SHOP"]
        );
        assert_eq!(ids(&shared["related"]), ["BILLING", "LEDGER", "SHOP"]);
        assert_eq!(shared["related"]["LEDGER"]["called_by"]["id"], "BILLING");
        assert_eq!(
            shared["related"]["LEDGER"]["remote_calls"],
            serde_json::json!([row])
        );
        // Each trace on its own clock, as stored: the chain says how far it moves.
        assert_eq!(shared["traces"]["LEDGER"]["start"], 4);
        assert_eq!(shared["traces"]["AUDIT"]["start"], 1_000);

        assert_eq!(
            shared["chain"],
            serde_json::json!({
                "traces": [
                    {"id": "SHOP", "app": "shop", "name": "POST /charge", "kind": "http", "parent": null,
                     "via": null, "level": 0, "shift": 0},
                    {"id": "BILLING", "app": "billing", "name": "POST /charge", "kind": "http", "parent": "SHOP",
                     "via": "SHOP-call", "level": 1, "shift": -1},
                    {"id": "LEDGER", "app": "ledger", "name": "POST /charge", "kind": "http",
                     "parent": "BILLING", "via": "BILLING-call", "level": 2, "shift": -2},
                    {"id": "AUDIT", "app": "audit", "name": "POST /charge", "kind": "http", "parent": "LEDGER",
                     "via": "LEDGER-call", "level": 3, "shift": -997},
                ],
                "issues": [],
                "capped": false,
            })
        );

        assert_eq!(shared["traces"]["SHOP"]["attrs"].get("user.email"), None);
        assert_eq!(
            shared["traces"]["SHOP"]["spans"][0]["attrs"].get("db.params"),
            None
        );
        assert_eq!(
            with_values["traces"]["SHOP"]["attrs"]["user.email"],
            "ann@example.com"
        );
        assert_eq!(
            with_values["traces"]["SHOP"]["spans"][0]["attrs"]["db.params"],
            serde_json::json!([42])
        );
        assert_eq!(ids(&with_values["traces"]), ["BILLING", "LEDGER", "SHOP"]);

        assert_eq!(reader.snapshot("NONE", false, &no_remote).unwrap(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_chain_cut_by_the_calls_limit_counts_what_it_left_out() {
        let dir = std::env::temp_dir().join(format!("tracepanel-store-cut-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        // BFF calls another project's app 60 times (an N+1 across apps): no trace here answers.
        let mut bff: Value =
            serde_json::from_str(&w3c_trace("BFF", "bff", 0, None, Some("00f067aa0ba90000")).doc)
                .unwrap();
        let call = bff["spans"][0].clone();
        bff["spans"] = (0..60)
            .map(|at| {
                let mut span = call.clone();
                span["id"] = format!("BFF-call-{at}").into();
                span["attrs"]["w3c.span_id"] = format!("00f067aa0ba9{at:04}").into();
                span
            })
            .collect();
        store
            .write(&[Received {
                trace: serde_json::from_value(bff.clone()).unwrap(),
                doc: bff.to_string(),
            }])
            .unwrap();
        let reader = Reader::new(&path);
        // The other project's agent answers each call it is asked about.
        let remote = |calls: Calls| -> ServedCalls {
            let Calls::Of(owner) = calls else {
                return Ok(Vec::new());
            };
            Ok(reader
                .unanswered_calls(owner)?
                .into_iter()
                .map(|(_, _, span)| {
                    let id = format!("API-{span}");
                    Served {
                        via: span,
                        doc: serde_json::from_str(&w3c_trace(&id, "api", 2, None, None).doc)
                            .unwrap(),
                        project: "api".to_owned(),
                        row: serde_json::json!({"trace": {"id": id}}),
                        calls: Vec::new(),
                    }
                })
                .collect())
        };

        let chain = reader.chain("BFF", true, &remote).unwrap().unwrap();
        let alone = reader.chain("BFF", true, &no_remote).unwrap().unwrap();

        assert_eq!(
            (
                reader.unanswered_calls("BFF").unwrap().len(),
                reader.unanswered_total("BFF").unwrap()
            ),
            (CALL_TRACES, 60)
        );
        assert_eq!(
            (chain.members.len(), chain.left_out, chain.capped),
            (1 + CALL_TRACES, 60 - CALL_TRACES, true)
        );
        assert_eq!(chain.members[1].id(), "API-BFF-call-0");
        // No other agent asked: nothing was cut, the calls aren't followed.
        assert_eq!(
            (alone.members.len(), alone.left_out, alone.capped),
            (1, 0, false)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_drivers_folded_requests_still_link_the_traces_they_reached() {
        let dir =
            std::env::temp_dir().join(format!("tracepanel-store-w3c-db-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        // The query's driver sent two requests to services that record traces; they left the trace, their ids stay.
        let mut shop: Value =
            serde_json::from_str(&w3c_trace("SHOP", "shop", 0, None, None).doc).unwrap();
        shop["status"] = "ok".into();
        shop["spans"] = serde_json::json!([{
            "id": "SHOP-query", "parent_id": null, "kind": "sql", "name": "SELECT orders", "start": 1,
            "duration": 5, "status": "ok", "attrs": {
                "db.system": "clickhouse", "server.address": "warehouse", "server.port": 8123,
                "db.http_calls": 2, "db.http_w3c_span_ids": ["00f067aa0ba902c1", "00f067aa0ba902c2"],
            },
        }]);
        let shop = Received {
            trace: serde_json::from_value(shop.clone()).unwrap(),
            doc: shop.to_string(),
        };
        store
            .write(&[
                shop,
                w3c_trace("WAREHOUSE", "warehouse", 2, Some("00f067aa0ba902c1"), None),
                w3c_trace("WAREHOUSE2", "warehouse", 3, Some("00f067aa0ba902c2"), None),
            ])
            .unwrap();
        let reader = Reader::new(&path);

        let called = reader.related("WAREHOUSE").unwrap();
        assert_eq!(called["called_by"]["id"], "SHOP");
        let from_shop = reader.related("SHOP").unwrap();
        let calls: Vec<&Value> = from_shop["calls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|call| &call["id"])
            .collect();
        assert_eq!(
            calls,
            [&Value::from("WAREHOUSE"), &Value::from("WAREHOUSE2")]
        );
        assert_eq!(
            from_shop["via"],
            serde_json::json!({"WAREHOUSE": "SHOP-query", "WAREHOUSE2": "SHOP-query"})
        );

        // Each called trace once, through the database span's server.
        let services = reader.list_services("").unwrap();
        assert_eq!(
            services["links"],
            serde_json::json!([{"service": "shop", "role": "web", "to_service": "warehouse", "to_role": "web",
                                "peer": "database:clickhouse/warehouse:8123", "traces": 2, "total": 20, "errors": 2,
                                "p50": 10, "p95": 10}])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_call_links_the_trace_it_reached_whichever_comes_first() {
        let dir = std::env::temp_dir().join(format!("tracepanel-store-w3c-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        let shop = || w3c_trace("SHOP", "shop", 0, None, Some("00f067aa0ba902b7"));
        let billing = || w3c_trace("BILLING", "billing", 2, Some("00f067aa0ba902b7"), None);
        // The called app's trace first (it ends first), then the caller's, then the callee's again (late spans).
        store.write(&[billing()]).unwrap();
        store.write(&[shop()]).unwrap();
        store.write(&[billing()]).unwrap();
        let reader = Reader::new(&path);

        let to_billing = reader.related("BILLING").unwrap();
        assert_eq!(to_billing["called_by"]["id"], "SHOP");
        let from_shop = reader.related("SHOP").unwrap();
        assert_eq!(
            (
                from_shop["calls"].as_array().unwrap().len(),
                &from_shop["calls"][0]["id"],
                &from_shop["via"]["BILLING"]
            ),
            (1, &Value::from("BILLING"), &Value::from("SHOP-call"))
        );

        let services = reader.list_services("").unwrap();
        assert_eq!(
            services["links"],
            serde_json::json!([{"service": "shop", "role": "web", "to_service": "billing", "to_role": "web",
                                "peer": "http:http/billing:8000", "traces": 1, "total": 10, "errors": 1,
                                "p50": 10, "p95": 10}])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_page_s_document_links_the_trace_that_served_it_whichever_comes_first() {
        let dir =
            std::env::temp_dir().join(format!("tracepanel-store-document-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        let received = |doc: Value| Received {
            trace: serde_json::from_value(doc.clone()).unwrap(),
            doc: doc.to_string(),
        };
        // The server's trace of the page, no W3C parent: the browser asked for it before any script ran.
        let page = received(serde_json::json!({
            "id": "PAGE", "kind": "http", "name": "GET /books/", "start": 1, "duration": 8, "status": "ok",
            "attrs": {"service.name": "shop", "service.role": "web"},
            "spans": [], "logs": [], "errors": [], "links": [], "issues": [],
        }));
        // The browser's view: its document request names the trace that served it.
        let view = received(serde_json::json!({
            "id": "VIEW", "kind": "page", "name": "/books/", "start": 0, "duration": 20, "status": "ok",
            "attrs": {"service.name": "browser", "service.role": "browser"},
            "spans": [{
                "id": "VIEW-document", "parent_id": null, "kind": "http.client", "name": "GET /books/",
                "start": 0, "duration": 10, "status": "ok",
                "attrs": {"http.request.method": "GET", "tracepanel.served_by": "PAGE"},
            }],
            "logs": [], "errors": [], "links": [], "issues": [],
        }));
        store.write(&[view]).unwrap();
        store.write(&[page]).unwrap();
        let reader = Reader::new(&path);

        let from_view = reader.related("VIEW").unwrap();
        assert_eq!(
            (
                from_view["calls"].as_array().unwrap().len(),
                &from_view["calls"][0]["id"],
                &from_view["via"]["PAGE"]
            ),
            (1, &Value::from("PAGE"), &Value::from("VIEW-document"))
        );

        assert_eq!(reader.related("PAGE").unwrap()["called_by"]["id"], "VIEW");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_upgraded_app_is_one_app_labelled_as_it_runs_now() {
        let dir =
            std::env::temp_dir().join(format!("tracepanel-store-upgrade-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        let run = |id: &str, start: i64, java: &str, spring: &str| {
            let doc = serde_json::json!({
                "id": id, "kind": "http", "name": "GET /", "start": start, "duration": 10, "status": "ok",
                "attrs": {"service.name": "shop", "service.role": "web", "telemetry.sdk.language": "java",
                          "process.runtime.version": java, "tracepanel.framework": spring},
                "spans": [], "logs": [], "errors": [], "links": [], "issues": [],
            });
            Received {
                trace: serde_json::from_value(doc.clone()).unwrap(),
                doc: doc.to_string(),
            }
        };
        // Before the upgrade, then after it: the largest strings would be Java 8.0 and Spring Boot 4.9.
        store
            .write(&[run("OLD", 1_000, "8.0.2", "Spring Boot 4.9.2")])
            .unwrap();
        store
            .write(&[run("NEW", 2_000, "21.0.9", "Spring Boot 4.10.0")])
            .unwrap();
        let services = Reader::new(&path).list_services("").unwrap();

        assert_eq!(
            services["apps"]
                .as_array()
                .unwrap()
                .iter()
                .map(|app| (
                    app["service"].clone(),
                    app["traces"].clone(),
                    app["runtime"].clone()
                ))
                .collect::<Vec<_>>(),
            [(
                Value::from("shop"),
                Value::from(2),
                Value::from("Java 21 · Spring Boot 4.10")
            )]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_app_says_its_latency_and_how_many_issues_its_traces_raised() {
        let dir =
            std::env::temp_dir().join(format!("tracepanel-store-app-p95-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        let run = |id: &str, kind: &str, role: Option<&str>, duration: i64, issues: &[&str]| {
            let mut attrs = serde_json::json!({"service.name": "shop"});
            if let Some(role) = role {
                attrs["service.role"] = role.into();
            }
            let issues: Vec<Value> = issues
                .iter()
                .map(|fingerprint| {
                    serde_json::json!({"fingerprint": fingerprint, "fingerprint_version": 1, "kind": "n+1",
                                       "title": fingerprint, "culprit": null, "hint": null})
                })
                .collect();
            let doc = serde_json::json!({
                "id": id, "kind": kind, "name": "run", "start": 1_000, "duration": duration, "status": "ok",
                "attrs": attrs, "spans": [], "logs": [], "errors": [], "links": [], "issues": issues,
            });
            Received {
                trace: serde_json::from_value(doc.clone()).unwrap(),
                doc: doc.to_string(),
            }
        };
        // Twenty requests, a role named and not: the slowest is the p95, one issue raised twice and another once.
        let requests: Vec<Received> = (1..=20)
            .map(|n| {
                let issues: &[&str] = match n {
                    1 => &["A", "B"],
                    2 => &["A"],
                    _ => &[],
                };
                run(
                    &format!("R{n}"),
                    "http",
                    (n % 2 == 0).then_some("web"),
                    n * 10,
                    issues,
                )
            })
            .collect();
        store.write(&requests).unwrap();
        store.write(&[run("T", "task", None, 7, &[])]).unwrap();
        let services = Reader::new(&path).list_services("").unwrap();

        assert_eq!(
            services["apps"]
                .as_array()
                .unwrap()
                .iter()
                .map(|app| (
                    app["role"].clone(),
                    app["traces"].clone(),
                    app["p50"].clone(),
                    app["p95"].clone(),
                    app["issues"].clone()
                ))
                .collect::<Vec<_>>(),
            [
                (
                    Value::from("web"),
                    Value::from(20),
                    Value::from(110),
                    Value::from(200),
                    Value::from(2)
                ),
                (
                    Value::from("worker"),
                    Value::from(1),
                    Value::from(7),
                    Value::from(7),
                    Value::from(0)
                ),
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_app_s_traces_with_no_role_are_its_roles_by_their_kind() {
        let dir =
            std::env::temp_dir().join(format!("tracepanel-store-roleless-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        let run = |id: &str, kind: &str, role: Option<&str>| {
            let mut attrs = serde_json::json!({"service.name": "shop"});
            if let Some(role) = role {
                attrs["service.role"] = role.into();
            }
            let doc = serde_json::json!({
                "id": id, "kind": kind, "name": "run", "start": 1_000, "duration": 10, "status": "ok",
                "attrs": attrs, "spans": [], "logs": [], "errors": [], "links": [], "issues": [],
            });
            Received {
                trace: serde_json::from_value(doc.clone()).unwrap(),
                doc: doc.to_string(),
            }
        };
        // A request whose SDK named its role, then a request, a task and a command whose SDK named none.
        store
            .write(&[
                run("WEB", "http", Some("web")),
                run("REQ", "http", None),
                run("TASK", "task", None),
                run("CMD", "command", None),
            ])
            .unwrap();
        // A request with no role that called Redis: its calls are its web's.
        store.write(&[cached_request()]).unwrap();
        let services = Reader::new(&path).list_services("").unwrap();

        assert_eq!(
            services["apps"]
                .as_array()
                .unwrap()
                .iter()
                .map(|app| (app["role"].clone(), app["traces"].clone()))
                .collect::<Vec<_>>(),
            [
                (Value::from("command"), Value::from(1)),
                (Value::from("web"), Value::from(3)),
                (Value::from("worker"), Value::from(1))
            ]
        );
        assert!(
            services["edges"]
                .as_array()
                .unwrap()
                .iter()
                .all(|edge| edge["role"] == "web")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_trace_received_twice_counts_once() {
        let dir =
            std::env::temp_dir().join(format!("tracepanel-store-twice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        store.write(&[cached_request()]).unwrap();
        // The same trace again, as an SDK sends it when spans came late.
        store.write(&[cached_request()]).unwrap();
        let reader = Reader::new(&path);
        let calls = |rows: Vec<Value>| {
            rows.iter()
                .map(|row| row["calls"].clone())
                .collect::<Vec<_>>()
        };

        assert_eq!(
            calls(reader.list_calls("system:redis", 50).unwrap()),
            [Value::from(3), Value::from(1)]
        );
        assert_eq!(
            calls(reader.list_calls("system:cache", 50).unwrap()),
            [Value::from(3)]
        );
        let services = reader.list_services("").unwrap();
        assert_eq!(
            services["services"]
                .as_array()
                .unwrap()
                .iter()
                .map(|node| (node["kind"].clone(), node["calls"].clone()))
                .collect::<Vec<_>>(),
            // The cache on Redis (3 gets) and Redis itself (3 GETs and an INCR), each once.
            [
                (Value::from("cache"), Value::from(3)),
                (Value::from("database"), Value::from(4))
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_systems_calls_at_a_glance() {
        let dir =
            std::env::temp_dir().join(format!("tracepanel-store-summary-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        Store::open(&path)
            .unwrap()
            .write(&[cached_request()])
            .unwrap();
        let reader = Reader::new(&path);

        assert_eq!(
            reader.calls_summary("system:redis").unwrap(),
            serde_json::json!({"calls": 4, "traces": 1, "most_per_trace": 4, "errors": 1, "total": 7, "p95": 2,
                               "hits": null, "misses": null, "tokens_in": null, "tokens_out": null,
                               "cost": null})
        );

        // A cache's hits and misses; the same filters as its list.
        assert_eq!(
            reader.calls_summary("system:cache").unwrap(),
            serde_json::json!({"calls": 3, "traces": 1, "most_per_trace": 3, "errors": 0, "total": 9, "p95": 3,
                               "hits": 1, "misses": 2, "tokens_in": null, "tokens_out": null, "cost": null})
        );
        assert_eq!(
            reader.calls_summary("system:redis failed:true").unwrap()["calls"],
            1
        );

        // No calls: zeros, and nothing to rank.
        assert_eq!(
            reader.calls_summary("system:mongodb").unwrap(),
            serde_json::json!({"calls": 0, "traces": 0, "most_per_trace": null, "errors": 0, "total": 0,
                               "p95": null, "hits": null, "misses": null, "tokens_in": null, "tokens_out": null,
                               "cost": null})
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cache_and_redis_calls_take_the_same_filters() {
        let dir =
            std::env::temp_dir().join(format!("tracepanel-store-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        Store::open(&path)
            .unwrap()
            .write(&[cached_request()])
            .unwrap();
        let reader = Reader::new(&path);
        let fields = |rows: Vec<Value>, names: &[&str]| -> Vec<Vec<Value>> {
            rows.into_iter()
                .map(|row| names.iter().map(|name| row[*name].clone()).collect())
                .collect()
        };

        assert_eq!(
            fields(
                reader
                    .list_calls("system:cache db:default op:GET", 50)
                    .unwrap(),
                &[
                    "op",
                    "template",
                    "vendor",
                    "calls",
                    "hits",
                    "misses",
                    "most_per_trace",
                    "errors"
                ]
            ),
            [
                serde_json::json!(["get", "user:{id}", "redis", 3, 1, 2, 3, 0])
                    .as_array()
                    .unwrap()
                    .clone()
            ]
        );

        assert_eq!(
            fields(
                reader.list_calls("system:redis", 50).unwrap(),
                &["op", "template", "via", "calls", "errors"]
            ),
            [
                serde_json::json!(["GET", ":{id}:user:{id}", "cache", 3, 0])
                    .as_array()
                    .unwrap()
                    .clone(),
                serde_json::json!(["INCR", "hits", "direct", 1, 1])
                    .as_array()
                    .unwrap()
                    .clone(),
            ]
        );
        assert_eq!(
            fields(
                reader
                    .list_calls("system:redis failed:true via:direct op:incr", 50)
                    .unwrap(),
                &["op"]
            ),
            [vec![Value::from("INCR")]]
        );
        assert!(
            reader
                .list_calls("system:redis via:task", 50)
                .unwrap()
                .is_empty()
        );
        assert!(
            reader
                .list_calls("system:cache failed:true", 50)
                .unwrap()
                .is_empty()
        );

        let known = reader.known_values("").unwrap();
        let counts = reader.counts(None).unwrap();
        assert_eq!(
            counts["sections"],
            serde_json::json!({"http": 1, "graphql": 0, "tasks": 0, "websockets": 0, "jobs": 0, "rpc": 0, "pages": 0,
                               "mails": 0, "aws": 0,
                               "systems": [{"system": "redis", "family": "redis", "label": "Redis"},
                                           {"system": "cache", "family": "cache", "label": "Cache"}]})
        );
        assert_eq!(
            known["targets"],
            serde_json::json!({"cache": ["default"], "redis": ["redis"]})
        );
        assert_eq!(
            known["ops"],
            serde_json::json!({"cache": ["get"], "redis": ["GET", "INCR"]})
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn records_are_counted_over_time_by_level() {
        let dir = std::env::temp_dir().join(format!(
            "tracepanel-store-log-series-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        let minute = 60_000_000_i64;
        let log = |time: i64, level: &str| {
            serde_json::json!({"span_id": null, "time": time, "level": level, "logger": "shop", "message": "m",
                               "exception": null, "attrs": {}})
        };
        let doc = serde_json::json!({
            "id": "S1", "kind": "http", "name": "GET /", "start": 0, "duration": 1000, "status": "ok",
            "attrs": {"service.name": "shop"}, "errors": [], "links": [], "issues": [],
            "spans": [{"id": "R", "parent_id": null, "kind": "http", "name": "GET /", "start": 0, "duration": 10,
                       "status": "ok", "attrs": {}}],
            "logs": [log(0, "info"), log(1, "error"), log(30 * minute, "info"), log(59 * minute, "warning")],
        });
        store
            .write(&[Received {
                trace: serde_json::from_value(doc.clone()).unwrap(),
                doc: doc.to_string(),
            }])
            .unwrap();
        let reader = Reader::new(&path);
        let series = reader.log_series("", 60).unwrap()["series"]
            .as_array()
            .unwrap()
            .clone();
        let total: i64 = series
            .iter()
            .map(|bucket| bucket["count"].as_i64().unwrap())
            .sum();

        assert_eq!(series.len(), 60);
        assert_eq!(total, 4);
        assert_eq!(
            series[0]["levels"],
            serde_json::json!({"info": 1, "error": 1})
        );
        assert_eq!(series[59]["levels"], serde_json::json!({"warning": 1}));
        // A search counts only what it finds.
        let errors = reader.log_series("level:error", 60).unwrap();
        let counted: i64 = errors["series"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["count"].as_i64().unwrap())
            .sum();
        assert_eq!(counted, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_record_is_found_by_the_spans_it_was_logged_in() {
        let dir = std::env::temp_dir().join(format!(
            "tracepanel-store-log-context-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        let span = |id: &str, parent: Option<&str>, kind: &str, name: &str, attrs: Value| {
            serde_json::json!({"id": id, "parent_id": parent, "kind": kind, "name": name, "start": 0, "duration": 10,
                               "status": "ok", "attrs": attrs})
        };
        let log = |span_id: Option<&str>, message: &str| {
            serde_json::json!({"span_id": span_id, "time": 10, "level": "info", "logger": "shop", "message": message,
                               "exception": null, "attrs": {}})
        };
        let mut order = log(Some("V"), "order for Book 5");
        order["attrs"] = serde_json::json!({"log.template": "order for {}"});
        let doc = serde_json::json!({
            "id": "C1", "kind": "http", "name": "POST /api/orders", "start": 0, "duration": 1000, "status": "ok",
            "attrs": {"service.name": "shop", "http.route": "/api/orders"}, "errors": [], "links": [], "issues": [],
            "spans": [
                span("R", None, "http", "POST /api/orders", serde_json::json!({})),
                span("V", Some("R"), "view", "shop.ShopController.order", serde_json::json!({})),
                span("K", Some("V"), "kafka", "publish orders",
                     serde_json::json!({"messaging.system": "kafka", "messaging.destination.name": "orders"})),
            ],
            "logs": [
                log(Some("K"), "initializing Kafka metrics"),
                order,
                log(Some("R"), "request in"),
                log(None, "outside"),
            ],
        });
        store
            .write(&[Received {
                trace: serde_json::from_value(doc.clone()).unwrap(),
                doc: doc.to_string(),
            }])
            .unwrap();
        let reader = Reader::new(&path);
        let messages = |query: &str| -> Vec<Value> {
            reader
                .search_logs(query, 50, None)
                .unwrap()
                .items
                .iter()
                .map(|log| log["message"].clone())
                .collect()
        };
        let kafka = reader.search_logs("in:kafka", 50, None).unwrap().items;

        assert_eq!(
            messages("in:kafka"),
            [Value::from("initializing Kafka metrics")]
        );
        // Logged in that span itself, by its id.
        assert_eq!(
            messages("span_id:K"),
            [Value::from("initializing Kafka metrics")]
        );
        assert_eq!(
            messages("span:shop.ShopController.*"),
            [
                Value::from("order for Book 5"),
                Value::from("initializing Kafka metrics")
            ]
        );
        assert_eq!(
            messages("in!=kafka"),
            [
                Value::from("outside"),
                Value::from("request in"),
                Value::from("order for Book 5")
            ]
        );

        assert_eq!(
            messages("template:\"order for {}\""),
            [Value::from("order for Book 5")]
        );

        assert_eq!(kafka[0]["span_id"], "K");
        assert_eq!(
            kafka[0]["spans"],
            serde_json::json!([
                {"kind": "kafka", "system": "kafka", "name": "publish orders"},
                {"kind": "view", "system": "view", "name": "shop.ShopController.order"},
            ])
        );

        let known = reader.known_values("").unwrap();
        assert_eq!(known["log_route"], serde_json::json!(["/api/orders"]));
        assert_eq!(known["in"], serde_json::json!(["kafka", "view"]));
        // Calls have their own keys: the hints name the other spans.
        assert_eq!(
            known["span"],
            serde_json::json!(["shop.ShopController.order"])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_tasks_or_a_jobs_records_are_found_by_its_name() {
        let dir = std::env::temp_dir().join(format!(
            "tracepanel-store-log-sources-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        let logged = |id: &str, kind: &str, name: &str, message: &str| {
            let doc = serde_json::json!({
                "id": id, "kind": kind, "name": name, "start": 0, "duration": 1000, "status": "ok",
                "attrs": {"service.name": "shop", "task.system": (kind == "task").then_some("rabbitmq")},
                "spans": [], "errors": [], "links": [], "issues": [],
                "logs": [{"span_id": null, "time": 10, "level": "info", "logger": "shop", "message": message,
                          "exception": null, "attrs": {}}],
            });
            Received {
                trace: serde_json::from_value(doc.clone()).unwrap(),
                doc: doc.to_string(),
            }
        };
        store
            .write(&[
                logged("L1", "task", "Orders.onOrder", "order for Book 5"),
                logged("L2", "command", "Notifier.refreshStats", "stats refreshed"),
                logged("L3", "http", "GET /books", "listed 30 books"),
            ])
            .unwrap();
        let reader = Reader::new(&path);
        let messages = |query: &str| -> Vec<Value> {
            reader
                .search_logs(query, 50, None)
                .unwrap()
                .items
                .iter()
                .map(|log| log["message"].clone())
                .collect()
        };

        assert_eq!(
            messages("task:Orders.onOrder"),
            [Value::from("order for Book 5")]
        );
        assert_eq!(messages("task:Orders.*"), [Value::from("order for Book 5")]);
        assert_eq!(
            messages("job:Notifier.refreshStats"),
            [Value::from("stats refreshed")]
        );
        assert_eq!(messages("kind:http"), [Value::from("listed 30 books")]);
        // A job of the same name is no task.
        assert_eq!(messages("task:Notifier.refreshStats"), Vec::<Value>::new());
        // What ran the tasks, for the Tasks page's System menu: only what this project has.
        assert_eq!(
            reader.known_values("").unwrap()["task_system"],
            serde_json::json!(["rabbitmq"])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dumps_are_found_by_has_dump() {
        let dir =
            std::env::temp_dir().join(format!("tracepanel-store-log-dumps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        let args = serde_json::json!([
            {"expr": "order", "repr": "Order(\n    id=7,\n)", "type": "Order", "len": null},
            {"expr": null, "repr": "[1, 2]", "type": "list", "len": 2},
        ]);
        let doc = serde_json::json!({
            "id": "D1", "kind": "http", "name": "GET /", "start": 0, "duration": 1000, "status": "ok",
            "attrs": {"service.name": "shop"}, "spans": [], "errors": [], "links": [], "issues": [],
            "logs": [
                {"span_id": null, "time": 10, "level": "debug", "logger": "devtools",
                 "message": "shop/views.py:12 checkout\n    order: Order(id=7) (Order)", "exception": null,
                 "attrs": {"log.kind": "dump", "dump.args": args, "code.origin": "shop/views.py:12 in checkout"}},
                {"span_id": null, "time": 20, "level": "debug", "logger": "shop", "message": "cart loaded",
                 "exception": null, "attrs": {}},
                {"span_id": null, "time": 30, "level": "info", "logger": "shop", "message": "order placed",
                 "exception": null, "attrs": {"log.kind": "record"}},
            ],
        });
        store
            .write(&[Received {
                trace: serde_json::from_value(doc.clone()).unwrap(),
                doc: doc.to_string(),
            }])
            .unwrap();
        let reader = Reader::new(&path);
        let messages = |query: &str| -> Vec<Value> {
            reader
                .search_logs(query, 50, None)
                .unwrap()
                .items
                .iter()
                .map(|log| log["message"].clone())
                .collect()
        };

        let dumps = reader.search_logs("has:dump", 50, None).unwrap().items;
        assert_eq!(dumps.len(), 1);
        // The arguments come back as they were sent: a list of objects, not text.
        assert_eq!(dumps[0]["attrs"]["dump.args"], args);
        assert_eq!(dumps[0]["logger"], "devtools");

        assert_eq!(
            messages("has!=dump"),
            [Value::from("order placed"), Value::from("cart loaded")]
        );
        // With the other filters, as any record.
        assert_eq!(messages("has:dump level:info"), Vec::<Value>::new());
        assert_eq!(messages("has:dump logger:devtools").len(), 1);

        assert!(reader.search_logs("has:mail", 50, None).is_err());
        assert!(reader.search_logs("has>dump", 50, None).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn records_are_found_by_the_app_that_wrote_them() {
        let dir =
            std::env::temp_dir().join(format!("tracepanel-store-log-apps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let mut store = Store::open(&path).unwrap();
        let trace = |id: &str, service: &str, route: Option<&str>, message: Option<&str>| {
            let logs: Vec<Value> = message
                .map(|message| {
                    serde_json::json!({"span_id": null, "time": 10, "level": "info", "logger": "app",
                                       "message": message, "exception": null, "attrs": {}})
                })
                .into_iter()
                .collect();
            let doc = serde_json::json!({
                "id": id, "kind": "http", "name": "GET /", "start": 0, "duration": 1000, "status": "ok",
                "attrs": {"service.name": service, "http.route": route}, "spans": [], "errors": [], "links": [],
                "issues": [], "logs": logs,
            });
            Received {
                trace: serde_json::from_value(doc.clone()).unwrap(),
                doc: doc.to_string(),
            }
        };
        store
            .write(&[
                trace("A1", "shop", Some("/orders"), Some("order placed")),
                trace("B1", "billing", Some("/invoices"), Some("invoice sent")),
                trace("C1", "quiet", None, None),
                aws_request(),
            ])
            .unwrap();
        let reader = Reader::new(&path);
        let messages = |query: &str| -> Vec<Value> {
            reader
                .search_logs(query, 50, None)
                .unwrap()
                .items
                .iter()
                .map(|log| log["message"].clone())
                .collect()
        };

        assert_eq!(messages("service:shop"), [Value::from("order placed")]);
        assert_eq!(
            messages("service:billing,shop"),
            [Value::from("invoice sent"), Value::from("order placed")]
        );

        // Each page's App menu offers the apps with rows there: the logs' leaves out the app that logged nothing.
        assert_eq!(
            reader.known_values("").unwrap()["apps"],
            serde_json::json!({
                "aws": ["shop"],
                "calls/aws-api": ["shop"],
                "calls/storage": ["shop"],
                "endpoints": ["billing", "shop"],
                "logs": ["billing", "shop"],
                "services": ["billing", "quiet", "shop"],
                "traces": ["billing", "quiet", "shop"],
            })
        );
        // The sidebar on one app: its own only, so no menu offers another.
        assert_eq!(
            reader.known_values("billing").unwrap()["apps"],
            serde_json::json!({
                "endpoints": ["billing"],
                "logs": ["billing"],
                "services": ["billing"],
                "traces": ["billing"],
            })
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A request that calls AWS: a Django storage on S3 (its PutObject inside it), two HeadObjects of S3's API (the
    /// second missing, after a retry), and a Lambda.
    fn aws_request() -> Received {
        let aws = |service: &str, method: &str, host: &str, extra: Value| {
            let mut attrs = serde_json::json!({
                "rpc.system": "aws-api", "rpc.service": service, "rpc.method": method, "cloud.region": "eu-west-1",
                "server.address": format!("{host}.eu-west-1.amazonaws.com"), "server.port": 443,
                "code.origin": "avatars/views.py:24 in upload",
            });
            attrs
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            attrs
        };
        let s3 = |path: &str| {
            serde_json::json!({"storage.system": "s3", "storage.op": "HeadObject", "storage.path": path,
                               "storage.backend": "botocore.client.S3"})
        };
        let doc = serde_json::json!({
            "id": "AWS1", "kind": "http", "name": "POST /api/avatars/", "start": 1000, "duration": 100, "status": "ok",
            "attrs": {"service.name": "shop"},
            "spans": [
                {"id": "R", "parent_id": null, "kind": "http", "name": "POST /api/avatars/", "start": 1000,
                 "duration": 100, "status": "ok", "attrs": {}},
                {"id": "SV", "parent_id": "R", "kind": "storage", "name": "storage save avatars/7.png", "start": 1001,
                 "duration": 30, "status": "ok",
                 "attrs": {"storage.alias": "default", "storage.system": "s3", "storage.op": "save",
                           "storage.path": "avatars/7.png", "code.origin": "avatars/views.py:21 in upload"}},
                {"id": "SVP", "parent_id": "SV", "kind": "function", "name": "S3 PutObject media/avatars/7.png",
                 "start": 1002, "duration": 28, "status": "ok", "attrs": aws("S3", "PutObject", "s3", serde_json::json!({}))},
                {"id": "H1", "parent_id": "R", "kind": "storage", "name": "S3 HeadObject media/a.png", "start": 1040,
                 "duration": 10, "status": "ok", "attrs": aws("S3", "HeadObject", "s3", s3("media/a.png"))},
                {"id": "H2", "parent_id": "R", "kind": "storage", "name": "S3 HeadObject media/b.png", "start": 1060,
                 "duration": 20, "status": "error",
                 "attrs": aws("S3", "HeadObject", "s3", {
                     let mut attrs = s3("media/b.png");
                     attrs["error.type"] = "NoSuchKey".into();
                     attrs["aws.retry_attempts"] = 1.into();
                     attrs
                 })},
                {"id": "L", "parent_id": "R", "kind": "rpc", "name": "Lambda Invoke", "start": 1080, "duration": 15,
                 "status": "ok", "attrs": aws("Lambda", "Invoke", "lambda", serde_json::json!({}))},
            ],
            "logs": [], "errors": [], "links": [], "issues": [],
        });
        Received {
            trace: serde_json::from_value(doc.clone()).unwrap(),
            doc: doc.to_string(),
        }
    }

    #[test]
    fn calls_to_aws_are_listed_by_service_and_operation() {
        let dir = std::env::temp_dir().join(format!("tracepanel-store-aws-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        Store::open(&path).unwrap().write(&[aws_request()]).unwrap();
        let reader = Reader::new(&path);
        let head_key = reader.list_aws_calls("aws:S3 op:headobject", 50).unwrap();

        assert_eq!(
            reader.list_aws("", 50).unwrap(),
            [
                serde_json::json!({
                    "aws_service": "S3", "name": "Amazon S3", "operation": "HeadObject", "regions": ["eu-west-1"],
                    "system": "storage", "calls": 2, "traces": 1, "errors": 1,
                    "error_codes": [{"code": "NoSuchKey", "calls": 1}], "retries": 1, "retried": 1, "p95": 20,
                    "total": 30, "slowest": 20, "last_seen": 1060,
                    "called_from": [{"service": "shop", "origin": "avatars/views.py:24 in upload", "calls": 2}],
                    "sample_trace": "AWS1",
                }),
                // The storage's own call: no row on a system's page, it is the storage's.
                serde_json::json!({
                    "aws_service": "S3", "name": "Amazon S3", "operation": "PutObject", "regions": ["eu-west-1"],
                    "system": null, "calls": 1, "traces": 1, "errors": 0, "error_codes": [], "retries": 0,
                    "retried": 0, "p95": 28, "total": 28, "slowest": 28, "last_seen": 1002,
                    "called_from": [{"service": "shop", "origin": "avatars/views.py:24 in upload", "calls": 1}],
                    "sample_trace": "AWS1",
                }),
                serde_json::json!({
                    "aws_service": "Lambda", "name": "AWS Lambda", "operation": "Invoke", "regions": ["eu-west-1"],
                    "system": "aws-api", "calls": 1, "traces": 1, "errors": 0, "error_codes": [], "retries": 0,
                    "retried": 0, "p95": 15, "total": 15, "slowest": 15, "last_seen": 1080,
                    "called_from": [{"service": "shop", "origin": "avatars/views.py:24 in upload", "calls": 1}],
                    "sample_trace": "AWS1",
                }),
            ]
        );

        assert_eq!(
            head_key,
            [
                serde_json::json!({
                    "trace_id": "AWS1", "span_id": "H2", "service": "shop", "aws_service": "S3",
                    "operation": "HeadObject", "region": "eu-west-1", "name": "S3 HeadObject media/b.png",
                    "failed": true, "error_type": "NoSuchKey", "retries": 1,
                    "origin": "avatars/views.py:24 in upload", "start": 1060, "duration": 20,
                }),
                serde_json::json!({
                    "trace_id": "AWS1", "span_id": "H1", "service": "shop", "aws_service": "S3",
                    "operation": "HeadObject", "region": "eu-west-1", "name": "S3 HeadObject media/a.png",
                    "failed": false, "error_type": null, "retries": 0,
                    "origin": "avatars/views.py:24 in upload", "start": 1040, "duration": 10,
                }),
            ]
        );
        assert_eq!(
            reader.list_aws_calls("error:NoSuchKey", 50).unwrap().len(),
            1
        );

        assert_eq!(reader.counts(None).unwrap()["sections"]["aws"], 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_aws_service_is_a_node_in_its_region_and_a_storage_on_s3_is_s3() {
        let dir =
            std::env::temp_dir().join(format!("tracepanel-store-aws-map-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        Store::open(&path).unwrap().write(&[aws_request()]).unwrap();
        let services = Reader::new(&path).list_services("").unwrap();

        assert_eq!(
            services["services"]
                .as_array()
                .unwrap()
                .iter()
                .map(|node| (
                    node["id"].clone(),
                    node["calls"].clone(),
                    node["cloud"].clone()
                ))
                .collect::<Vec<_>>(),
            [
                (
                    Value::from("http:aws-api/lambda.eu-west-1.amazonaws.com:443/Lambda"),
                    Value::from(1),
                    serde_json::json!({"provider": "aws", "service": "Lambda", "name": "AWS Lambda",
                                       "region": "eu-west-1"})
                ),
                // The Django storage, which made one PutObject, and S3's API called directly: both S3.
                (
                    Value::from("storage:s3/default"),
                    Value::from(1),
                    serde_json::json!({"provider": "aws", "service": "S3", "name": "Amazon S3",
                                       "region": "eu-west-1"})
                ),
                (
                    Value::from("storage:s3/s3.eu-west-1.amazonaws.com:443/S3"),
                    Value::from(2),
                    serde_json::json!({"provider": "aws", "service": "S3", "name": "Amazon S3",
                                       "region": "eu-west-1"})
                ),
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_store_from_before_gets_the_covering_index_of_a_traces_issues_when_it_opens() {
        let dir =
            std::env::temp_dir().join(format!("tracepanel-store-index-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        drop(Store::open(&path).unwrap());
        // The index as a store made by an earlier agent of this format has it.
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(
                "DROP INDEX issue_traces_trace_fingerprint;
                 CREATE INDEX issue_traces_trace ON issue_traces (trace_id);",
            )
            .unwrap();

        drop(Store::open(&path).unwrap());
        let db = rusqlite::Connection::open(&path).unwrap();
        let indexes: Vec<String> = db
            .prepare(
                "SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = 'issue_traces' \
                 AND sql IS NOT NULL",
            )
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let plan: String = db
            .query_row(
                "EXPLAIN QUERY PLAN SELECT fingerprint FROM issue_traces WHERE trace_id = 't1'",
                [],
                |row| row.get(3),
            )
            .unwrap();

        assert_eq!(indexes, ["issue_traces_trace_fingerprint"]);

        // A trace's issues read from the index alone: the Services page looks them up per app.
        assert!(
            plan.contains("COVERING INDEX issue_traces_trace_fingerprint"),
            "{plan}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
