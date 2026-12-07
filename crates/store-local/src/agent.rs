//! What AI coding agents did through the MCP server, kept for the console's Agent page: a session per connection,
//! each of its tool calls with a line that sums it up, the traces its calls made or read, and the notes it left on
//! traces. The MCP server writes these (it runs beside the agent that writes the traces); nothing here comes from a
//! trace, so a trace sent again keeps its notes, and rotation drops only the notes and marks of the traces it removes.

use super::*;
use rusqlite::OptionalExtension;

/// Sessions kept: the oldest go, with their calls, once there are more.
pub const MAX_SESSIONS: i64 = 100;
/// A note's text, at most (characters): a line or two, not a document.
pub const NOTE_CHARS: usize = 500;

/// A session: the client that opened it, over which transport, on which project.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentSession {
    pub id: String,
    /// The client's name and version, as its `clientInfo` says (`claude-code`, `2.1.3`).
    pub client: String,
    pub client_version: String,
    /// `stdio` or `http`.
    pub transport: String,
    /// The project's directory name: the store's directory's parent.
    pub project: String,
}

/// One tool call, as the session's timeline shows it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentCall {
    pub tool: String,
    /// The arguments as shown: no values unless the server shows them.
    pub args: Value,
    /// False when the tool refused (a bad search, no such trace).
    pub ok: bool,
    /// `check`'s PASS or FAIL.
    pub verdict: Option<String>,
    /// One line: the request's status and numbers, the rules a check broke, a report's summary.
    pub summary: String,
    /// What the console draws of it: a check's endpoints, a report's numbers and files, a request's status.
    pub detail: Value,
    /// Traces the call made (`request`) and those it read, in the order it named them.
    pub made: Vec<String>,
    pub read: Vec<String>,
    /// When it was called and how long it took (µs).
    pub time: i64,
    pub duration: i64,
}

/// The notes on a trace, oldest first.
pub(crate) fn notes(db: &Connection, trace_id: &str) -> rusqlite::Result<Vec<Value>> {
    let mut statement = db.prepare_cached(
        "SELECT n.id, n.time, n.source, n.text, n.session_id, s.client FROM notes n \
         LEFT JOIN agent_sessions s ON s.id = n.session_id WHERE n.trace_id = ?1 ORDER BY n.time, n.id",
    )?;
    let rows = statement.query_map([trace_id], |row| {
        Ok(serde_json::json!({
            "id": row.get::<_, i64>(0)?,
            "time": row.get::<_, i64>(1)?,
            "source": row.get::<_, String>(2)?,
            "text": row.get::<_, String>(3)?,
            "session_id": row.get::<_, Option<String>>(4)?,
            "client": row.get::<_, Option<String>>(5)?,
        }))
    })?;
    rows.collect()
}

/// A JSON column read back: what was written, or null.
fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or(Value::Null)
}

/// What a session's list row adds up: its calls, the requests it made, its checks by verdict, its reports and notes
/// (`annotate`'s, and the one each report leaves on its after trace), the calls refused.
const COUNTS: &str = "SELECT count(*), \
     coalesce(sum(tool IN ('request', 'request_write') AND ok), 0), \
     coalesce(sum(tool = 'check' AND verdict = 'PASS'), 0), \
     coalesce(sum(tool = 'check' AND verdict = 'FAIL'), 0), \
     coalesce(sum(tool = 'report' AND ok), 0), \
     coalesce(sum(tool IN ('annotate', 'report') AND ok), 0), \
     coalesce(sum(NOT ok), 0), \
     max(time) \
     FROM agent_calls WHERE session_id = ?1";

fn session_row(db: &Connection, row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    let id: String = row.get(0)?;
    let counted = db.prepare_cached(COUNTS)?.query_row([&id], |counts| {
        Ok(serde_json::json!({
            "calls": counts.get::<_, i64>(0)?,
            "requests": counts.get::<_, i64>(1)?,
            "checks_passed": counts.get::<_, i64>(2)?,
            "checks_failed": counts.get::<_, i64>(3)?,
            "reports": counts.get::<_, i64>(4)?,
            "notes": counts.get::<_, i64>(5)?,
            "refused": counts.get::<_, i64>(6)?,
        }))
    })?;
    Ok(serde_json::json!({
        "id": id,
        "client": row.get::<_, String>(1)?,
        "client_version": row.get::<_, String>(2)?,
        "transport": row.get::<_, String>(3)?,
        "project": row.get::<_, String>(4)?,
        "started": row.get::<_, i64>(5)?,
        "last_seen": row.get::<_, i64>(6)?,
        "counts": counted,
    }))
}

const SESSION_COLUMNS: &str = "id, client, client_version, transport, project, started, last_seen";

impl Reader {
    /// Records a tool call of `session`, the session first when it is new (the oldest past MAX_SESSIONS go then).
    /// The call's id.
    pub fn record_call(&self, session: &AgentSession, call: &AgentCall) -> rusqlite::Result<i64> {
        let mut db = self.connect()?;
        let tx = db.transaction()?;
        let new = tx.execute(
            "INSERT INTO agent_sessions (id, client, client_version, transport, project, started, last_seen) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6) \
             ON CONFLICT (id) DO UPDATE SET last_seen = max(last_seen, excluded.last_seen), \
               client = CASE WHEN excluded.client != '' THEN excluded.client ELSE client END, \
               client_version = CASE WHEN excluded.client != '' THEN excluded.client_version ELSE client_version END",
            params![
                session.id,
                session.client,
                session.client_version,
                session.transport,
                session.project,
                call.time,
            ],
        )?;
        let traces: Vec<&String> = call.made.iter().chain(&call.read).collect();
        tx.execute(
            "INSERT INTO agent_calls (session_id, time, duration, tool, args, ok, verdict, summary, detail, traces) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                session.id,
                call.time,
                call.duration,
                call.tool,
                call.args.to_string(),
                call.ok,
                call.verdict,
                call.summary,
                call.detail.to_string(),
                serde_json::to_string(&traces).unwrap_or_else(|_| "[]".into()),
            ],
        )?;
        let id = tx.last_insert_rowid();
        for (ids, role) in [(&call.made, "made"), (&call.read, "read")] {
            for trace in ids {
                tx.execute(
                    "INSERT INTO agent_traces (trace_id, session_id, role) SELECT ?1, ?2, ?3 \
                     WHERE NOT EXISTS (SELECT 1 FROM agent_traces WHERE trace_id = ?1 AND session_id = ?2 AND role = ?3)",
                    params![trace, session.id, role],
                )?;
            }
        }
        if new > 0 {
            prune_sessions(&tx)?;
        }
        tx.commit()?;
        Ok(id)
    }

    /// A note on a trace, from a session (`annotate`) or its report (`report`): the note, or None when the trace
    /// isn't stored.
    pub fn annotate(
        &self,
        trace_id: &str,
        session: Option<&str>,
        source: &str,
        text: &str,
        time: i64,
    ) -> rusqlite::Result<Option<Value>> {
        let db = self.connect()?;
        let stored: bool = db.query_row(
            "SELECT count(*) FROM traces WHERE id = ?1",
            [trace_id],
            |row| row.get(0),
        )?;
        if !stored {
            return Ok(None);
        }
        let text: String = text.trim().chars().take(NOTE_CHARS).collect();
        db.execute(
            "INSERT INTO notes (trace_id, session_id, time, source, text) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![trace_id, session, time, source, text],
        )?;
        let id = db.last_insert_rowid();
        Ok(notes(&db, trace_id)?
            .into_iter()
            .find(|note| note["id"] == id))
    }

    /// The sessions, the latest active first, each with what it adds up to.
    pub fn agent_sessions(&self, limit: i64) -> rusqlite::Result<Vec<Value>> {
        let db = self.connect()?;
        let mut statement = db.prepare(&format!(
            "SELECT {SESSION_COLUMNS} FROM agent_sessions ORDER BY last_seen DESC, started DESC LIMIT ?1"
        ))?;
        let rows = statement.query_map([limit], |row| session_row(&db, row))?;
        rows.collect()
    }

    /// One session: what it adds up to, its calls oldest first, and the traces they named that are still stored
    /// (as lists show them), by id. None when there is no such session.
    pub fn agent_session(&self, id: &str) -> rusqlite::Result<Option<Value>> {
        let db = self.connect()?;
        let Some(mut session) = db
            .query_row(
                &format!("SELECT {SESSION_COLUMNS} FROM agent_sessions WHERE id = ?1"),
                [id],
                |row| session_row(&db, row),
            )
            .optional()?
        else {
            return Ok(None);
        };
        let mut statement = db.prepare(
            "SELECT id, time, duration, tool, args, ok, verdict, summary, detail, traces FROM agent_calls \
             WHERE session_id = ?1 ORDER BY time, id",
        )?;
        let calls: Vec<Value> = statement
            .query_map([id], |row| {
                Ok(serde_json::json!({
                    "id": row.get::<_, i64>(0)?,
                    "time": row.get::<_, i64>(1)?,
                    "duration": row.get::<_, i64>(2)?,
                    "tool": row.get::<_, String>(3)?,
                    "args": parsed(&row.get::<_, String>(4)?),
                    "ok": row.get::<_, bool>(5)?,
                    "verdict": row.get::<_, Option<String>>(6)?,
                    "summary": row.get::<_, String>(7)?,
                    "detail": parsed(&row.get::<_, String>(8)?),
                    "traces": parsed(&row.get::<_, String>(9)?),
                }))
            })?
            .collect::<Result<_, _>>()?;
        let mut named: Vec<String> = Vec::new();
        for call in &calls {
            for trace in call["traces"].as_array().into_iter().flatten() {
                if let Some(trace) = trace.as_str()
                    && !named.iter().any(|each| each == trace)
                {
                    named.push(trace.to_owned());
                }
            }
        }
        let mut traces = serde_json::Map::new();
        // In chunks: SQLite takes so many parameters at once.
        for chunk in named.chunks(500) {
            for row in self.list_traces(chunk, chunk.len() as i64)? {
                if let Some(trace) = row["id"].as_str() {
                    traces.insert(trace.to_owned(), row);
                }
            }
        }
        session["calls"] = Value::Array(calls);
        session["traces"] = Value::Object(traces);
        Ok(Some(session))
    }

    /// The latest session of this client over `transport` seen within `within_us` of `now`: a client that sends each
    /// request on its own (the stateless era, no `initialize`) goes on in it.
    pub fn recent_session(
        &self,
        client: &str,
        client_version: &str,
        transport: &str,
        now: i64,
        within_us: i64,
    ) -> rusqlite::Result<Option<String>> {
        let db = self.connect()?;
        db.query_row(
            "SELECT id FROM agent_sessions WHERE client = ?1 AND client_version = ?2 AND transport = ?3 \
             AND last_seen >= ?4 ORDER BY last_seen DESC LIMIT 1",
            params![client, client_version, transport, now - within_us],
            |row| row.get(0),
        )
        .optional()
    }
}

/// The oldest sessions past MAX_SESSIONS, with their calls and marks; their notes stay on the traces.
fn prune_sessions(db: &Connection) -> rusqlite::Result<()> {
    let gone = "SELECT id FROM agent_sessions ORDER BY last_seen DESC LIMIT -1 OFFSET ?1";
    for table in ["agent_calls", "agent_traces"] {
        db.execute(
            &format!("DELETE FROM {table} WHERE session_id IN ({gone})"),
            [MAX_SESSIONS],
        )?;
    }
    db.execute(
        &format!("DELETE FROM agent_sessions WHERE id IN ({gone})"),
        [MAX_SESSIONS],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(id: &str, start: i64) -> Received {
        let doc = serde_json::json!({
            "id": id, "kind": "http", "name": "GET /api/products", "start": start, "duration": 182_000,
            "status": "ok", "attrs": {"service.name": "shop", "http.method": "GET", "http.route": "/api/products"},
            "spans": [], "logs": [], "errors": [], "links": [], "issues": [],
        });
        Received {
            trace: serde_json::from_value(doc.clone()).unwrap(),
            doc: doc.to_string(),
        }
    }

    fn fresh(name: &str) -> (PathBuf, Store, Reader) {
        let dir = std::env::temp_dir().join(format!(
            "tracepanel-store-agent-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let path = path_in(&dir);
        let store = Store::open(&path).unwrap();
        let reader = Reader::new(&path);
        (dir, store, reader)
    }

    fn session(id: &str) -> AgentSession {
        AgentSession {
            id: id.into(),
            client: "claude-code".into(),
            client_version: "2.1.3".into(),
            transport: "stdio".into(),
            project: "shop".into(),
        }
    }

    #[test]
    fn a_session_adds_up_its_calls_and_names_its_traces() {
        let (dir, mut store, reader) = fresh("session");
        store
            .write(&[request("T1", 1_000), request("T2", 2_000)])
            .unwrap();
        let calls = [
            AgentCall {
                tool: "request".into(),
                args: serde_json::json!({"path": "/api/products"}),
                ok: true,
                summary: "GET /api/products → 200 · 182 ms · 74 SQL".into(),
                detail: serde_json::json!({"method": "GET", "status": 200}),
                made: vec!["T1".into()],
                time: 10,
                duration: 200,
                ..AgentCall::default()
            },
            AgentCall {
                tool: "check".into(),
                args: serde_json::json!({"trace": "T1"}),
                ok: true,
                verdict: Some("FAIL".into()),
                summary: "sql 74 > 10 (budget)".into(),
                read: vec!["T1".into()],
                time: 20,
                duration: 5,
                ..AgentCall::default()
            },
            AgentCall {
                tool: "get_trace".into(),
                args: serde_json::json!({"id": "GONE"}),
                ok: false,
                summary: "No trace GONE".into(),
                time: 30,
                duration: 1,
                ..AgentCall::default()
            },
            AgentCall {
                tool: "check".into(),
                args: serde_json::json!({"trace": "T2"}),
                ok: true,
                verdict: Some("PASS".into()),
                summary: "GET /api/products".into(),
                read: vec!["T2".into(), "T1".into()],
                time: 40,
                duration: 5,
                ..AgentCall::default()
            },
            // A note of its own, and a report, which leaves one on its after trace.
            AgentCall {
                tool: "annotate".into(),
                args: serde_json::json!({"id": "T2", "note": "fixed the N+1"}),
                ok: true,
                time: 50,
                duration: 1,
                ..AgentCall::default()
            },
            AgentCall {
                tool: "report".into(),
                args: serde_json::json!({"before": "T1", "after": "T2"}),
                ok: true,
                time: 60,
                duration: 3,
                ..AgentCall::default()
            },
        ];
        for call in &calls {
            reader.record_call(&session("s1"), call).unwrap();
        }

        let listed = reader.agent_sessions(10).unwrap();
        let one = reader.agent_session("s1").unwrap().unwrap();
        let ids = |query: &str| -> Vec<Value> {
            reader
                .search_traces(query, 10, None)
                .unwrap()
                .items
                .iter()
                .map(|row| row["id"].clone())
                .collect()
        };

        assert_eq!(
            listed,
            [serde_json::json!({
                "id": "s1", "client": "claude-code", "client_version": "2.1.3", "transport": "stdio",
                "project": "shop", "started": 10, "last_seen": 60,
                "counts": {
                    "calls": 6, "requests": 1, "checks_passed": 1, "checks_failed": 1, "reports": 1, "notes": 2,
                    "refused": 1,
                },
            })]
        );

        assert_eq!(
            one["calls"][1],
            serde_json::json!({
                "id": 2, "time": 20, "duration": 5, "tool": "check", "args": {"trace": "T1"}, "ok": true,
                "verdict": "FAIL", "summary": "sql 74 > 10 (budget)", "detail": null, "traces": ["T1"],
            })
        );
        assert_eq!(one["calls"][3]["traces"], serde_json::json!(["T2", "T1"]));
        let mut stored: Vec<&String> = one["traces"].as_object().unwrap().keys().collect();
        stored.sort();
        assert_eq!(stored, ["T1", "T2"]);
        assert_eq!(one["traces"]["T1"]["agent"], true);
        assert_eq!(one["traces"]["T2"]["agent"], false);

        // Made: T1 (its request). Named: both.
        assert_eq!(ids("by:agent"), [Value::from("T1")]);
        assert_eq!(ids("session:s1"), [Value::from("T2"), Value::from("T1")]);
        assert_eq!(ids("session:other"), Vec::<Value>::new());
        assert!(matches!(
            reader.search_traces("by:human", 10, None),
            Err(ReadError::Search(message)) if message == "by expects: agent"
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_note_stays_with_its_trace_sent_again_and_goes_when_it_rotates_out() {
        let (dir, mut store, reader) = fresh("notes");
        store.max_traces = 2;
        store.write(&[request("T1", 1_000)]).unwrap();

        let note = reader
            .annotate(
                "T1",
                Some("s1"),
                "annotate",
                "  N+1 removed with select_related()  ",
                50,
            )
            .unwrap();
        let missing = reader
            .annotate("NOPE", Some("s1"), "annotate", "lost", 50)
            .unwrap();
        reader
            .record_call(
                &session("s1"),
                &AgentCall {
                    tool: "annotate".into(),
                    ok: true,
                    made: vec!["T1".into()],
                    time: 50,
                    ..AgentCall::default()
                },
            )
            .unwrap();
        // The SDK sends it again (spans that came late): its rows are written anew, its note stays.
        store.write(&[request("T1", 1_000)]).unwrap();

        assert_eq!(
            note,
            Some(serde_json::json!({
                "id": 1, "time": 50, "source": "annotate", "text": "N+1 removed with select_related()",
                "session_id": "s1", "client": null,
            }))
        );
        assert_eq!(missing, None);
        assert_eq!(
            reader.related("T1").unwrap()["notes"],
            serde_json::json!([{
                "id": 1, "time": 50, "source": "annotate", "text": "N+1 removed with select_related()",
                "session_id": "s1", "client": "claude-code",
            }])
        );

        // Two newer traces push T1 out: its note and its mark go, the session's call keeps its id.
        store
            .write(&[request("T2", 2_000), request("T3", 3_000)])
            .unwrap();
        let db = Connection::open(path_in(&dir)).unwrap();
        let count = |table: &str| -> i64 {
            db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
        };

        assert_eq!((count("notes"), count("agent_traces")), (0, 0));
        assert_eq!(
            reader.agent_session("s1").unwrap().unwrap()["calls"][0]["traces"],
            serde_json::json!(["T1"])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_oldest_sessions_go_past_the_limit_and_clearing_takes_them_all() {
        let (dir, mut store, reader) = fresh("prune");
        store.write(&[request("T1", 1_000)]).unwrap();
        for n in 0..=MAX_SESSIONS {
            let call = AgentCall {
                tool: "get_trace".into(),
                ok: true,
                read: vec!["T1".into()],
                time: n,
                ..AgentCall::default()
            };
            reader
                .record_call(&session(&format!("s{n}")), &call)
                .unwrap();
        }

        let listed = reader.agent_sessions(1000).unwrap();
        assert_eq!(listed.len() as i64, MAX_SESSIONS);
        assert_eq!(listed.last().unwrap()["id"], "s1");
        assert_eq!(reader.agent_session("s0").unwrap(), None);

        reader.clear().unwrap();
        assert_eq!(reader.agent_sessions(1000).unwrap(), Vec::<Value>::new());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_store_of_the_format_before_is_made_anew_with_the_agent_tables() {
        let (dir, store, _) = fresh("format");
        drop(store);
        let path = path_in(&dir);
        {
            let db = Connection::open(&path).unwrap();
            db.execute_batch(
                "UPDATE meta SET value = '24' WHERE key = 'version';
                 DROP TABLE agent_sessions; CREATE TABLE agent_sessions (id TEXT PRIMARY KEY);
                 INSERT INTO agent_sessions VALUES ('old');",
            )
            .unwrap();
        }

        Store::open(&path).unwrap();
        let reader = Reader::new(&path);

        assert_eq!(version(), "25");
        assert_eq!(reader.agent_sessions(10).unwrap(), Vec::<Value>::new());
        reader
            .record_call(&session("s1"), &AgentCall::default())
            .unwrap();
        assert_eq!(reader.agent_sessions(10).unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stateless_client_goes_on_in_its_latest_session() {
        let (dir, _store, reader) = fresh("stateless");
        let mut http = session("h1");
        http.transport = "http".into();
        reader
            .record_call(
                &http,
                &AgentCall {
                    time: 1_000,
                    ..AgentCall::default()
                },
            )
            .unwrap();

        let found = |now: i64, client: &str| {
            reader
                .recent_session(client, "2.1.3", "http", now, 500)
                .unwrap()
        };
        assert_eq!(found(1_400, "claude-code"), Some("h1".into()));
        assert_eq!(found(1_600, "claude-code"), None);
        assert_eq!(found(1_400, "cursor"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
