//! The MCP server as a client sees it: JSON-RPC lines in, lines out, on a store of the traces in `schema/examples`.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tracepanel_mcp::Server;
use tracepanel_protocol::{Batch, Thresholds};
use tracepanel_store_local::Store;

const N_PLUS_ONE: &str = "01M4GPC1BHG83SW8X460V23TM0";
const FIXED: &str = "01M4GPC1ESW50X1ZHJJ3ZNP7VM";
const ERROR: &str = "01M4GPC3BF07PDY3T2QJEPN5YZ";
const VERSIONS: [&str; 5] = [
    "2024-11-05",
    "2025-03-26",
    "2025-06-18",
    "2025-11-25",
    "2026-07-28",
];
const TOOLS: [&str; 16] = [
    "find_traces",
    "get_trace",
    "get_profile",
    "wait_for_trace",
    "compare_traces",
    "list_issues",
    "get_issue",
    "list_endpoints",
    "list_calls",
    "search_logs",
    "request",
    "request_write",
    "check",
    "baseline_save",
    "report",
    "annotate",
];

fn example(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/examples")
        .join(name);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// A store with `docs` in it, as the agent writes them: analyzed with the default limits.
fn store(name: &str, docs: &[Value]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tracepanel-mcp-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    write(&dir, docs);
    dir
}

fn write(dir: &Path, docs: &[Value]) {
    let mut store = Store::open(&tracepanel_store_local::path_in(dir)).unwrap();
    let batch = Batch {
        frame: serde_json::to_vec(docs).unwrap(),
        max_traces: Some(1000),
        thresholds: Thresholds::default(),
    };
    let mut traces = batch.decode().unwrap();
    for trace in &mut traces {
        tracepanel_analysis::apply(trace, &batch.thresholds);
    }
    store.write(&traces).unwrap();
}

fn examples() -> Vec<Value> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schema/examples");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name != "expected.json")
        .collect();
    names.sort();
    names.iter().map(|name| example(name)).collect()
}

/// A client on the server's stdin and stdout.
struct Client {
    input: tokio::io::DuplexStream,
    output: tokio::io::Lines<BufReader<tokio::io::DuplexStream>>,
}

impl Client {
    fn start(server: Server) -> Self {
        let (input, server_input) = tokio::io::duplex(1 << 20);
        let (server_output, output) = tokio::io::duplex(1 << 20);
        tokio::spawn(server.serve(server_input, server_output));
        Self {
            input,
            output: BufReader::new(output).lines(),
        }
    }

    async fn send(&mut self, line: &str) {
        self.input
            .write_all(format!("{line}\n").as_bytes())
            .await
            .unwrap();
    }

    async fn reply(&mut self) -> Value {
        let line = self
            .output
            .next_line()
            .await
            .unwrap()
            .expect("the server hung up");
        serde_json::from_str(&line).unwrap()
    }
}

/// The server's replies to `messages`: a request waits for its reply, a notification for none.
async fn exchange(server: &Server, messages: &[Value]) -> Vec<Value> {
    exchange_lines(server, messages)
        .await
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The replies to `messages` as the server wrote them, a line each.
async fn exchange_lines(server: &Server, messages: &[Value]) -> Vec<String> {
    let mut client = Client::start(server.clone());
    let mut replies = Vec::new();
    for message in messages {
        client.send(&message.to_string()).await;
        if message.get("id").is_some() {
            replies.push(
                client
                    .output
                    .next_line()
                    .await
                    .unwrap()
                    .expect("the server hung up"),
            );
        }
    }
    replies
}

fn modern(id: i64, method: &str, params: Value) -> Value {
    let mut params = params;
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

/// A tool's text, and whether it is an error.
async fn tool(server: &Server, name: &str, arguments: Value) -> (String, bool) {
    let replies = exchange(
        server,
        &[modern(
            1,
            "tools/call",
            json!({"name": name, "arguments": arguments}),
        )],
    )
    .await;
    let result = &replies[0]["result"];
    let text = result["content"][0]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("{}", replies[0]));
    // The console's line every answer ends with: `every_answer_ends_with_a_console_link` reads it.
    let text = text
        .strip_suffix(NOT_RUNNING)
        .map_or(text, |text| text.trim_end_matches('\n'));
    // Times relative to now: the same in every run once named.
    (named_ago(text), result["isError"].as_bool().unwrap())
}

/// What an answer ends with when no agent serves the console.
const NOT_RUNNING: &str = "console: not running; the agent the app starts serves it, or \
    `tracepanel-agent --serve 127.0.0.1:8765` in the project";

/// `12s ago`, `3d ago` → `<ago>`.
fn named_ago(text: &str) -> String {
    let ago = regex::Regex::new(r"\b\d+[smhd] ago\b").unwrap();
    ago.replace_all(text, "<ago>").into_owned()
}

fn names(tools: &Value) -> Vec<&str> {
    tools
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn an_earlier_client_opens_with_initialize() {
    let server = Server::new(store("initialize", &[]), false);
    let replies = exchange(
        &server,
        &[
            json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "claude-code", "version": "2.1"},
            }}),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "ping"}),
        ],
    )
    .await;

    assert_eq!(replies.len(), 3, "a notification gets no answer");
    let instructions = replies[0]["result"]["instructions"].clone();
    assert!(instructions.as_str().unwrap().contains("compare_traces"));
    assert_eq!(
        replies[0],
        json!({"jsonrpc": "2.0", "id": 0, "result": {
            "protocolVersion": "2025-06-18",
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "tracepanel", "title": "Tracepanel", "version": env!("CARGO_PKG_VERSION")},
            "instructions": instructions,
        }})
    );

    assert_eq!(names(&replies[1]["result"]["tools"]), TOOLS);
    assert_eq!(replies[1]["result"].get("resultType"), None);

    assert_eq!(replies[2], json!({"jsonrpc": "2.0", "id": 2, "result": {}}));
}

#[tokio::test]
async fn an_unknown_earlier_version_gets_the_newest_earlier_one() {
    let server = Server::new(store("initialize-old", &[]), false);
    let replies = exchange(
        &server,
        &[
            json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
                "protocolVersion": "2024-01-01",
                "capabilities": {},
                "clientInfo": {"name": "old", "version": "1"},
            }}),
        ],
    )
    .await;

    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-11-25");
}

#[tokio::test]
async fn a_stateless_request_names_its_version() {
    let server = Server::new(store("stateless", &[]), false);
    let replies = exchange(
        &server,
        &[
            modern(1, "server/discover", json!({})),
            modern(2, "tools/list", json!({})),
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list", "params": {"_meta": {
                "io.modelcontextprotocol/protocolVersion": "1900-01-01",
            }}}),
            json!({"jsonrpc": "2.0", "id": 4, "method": "tools/list"}),
            modern(5, "store/clear", json!({})),
            modern(
                6,
                "tools/call",
                json!({"name": "drop_tables", "arguments": {}}),
            ),
        ],
    )
    .await;
    let server_info = json!({"io.modelcontextprotocol/serverInfo": {
        "name": "tracepanel", "title": "Tracepanel", "version": env!("CARGO_PKG_VERSION"),
    }});

    let instructions = replies[0]["result"]["instructions"].clone();
    assert_eq!(
        replies[0],
        json!({"jsonrpc": "2.0", "id": 1, "result": {
            "resultType": "complete",
            "supportedVersions": VERSIONS,
            "capabilities": {"tools": {}},
            "instructions": instructions,
            "_meta": server_info,
            "ttlMs": 0,
            "cacheScope": "private",
        }})
    );

    // Fresh for no time, this client's: a list can't be cached past the server's lifetime.
    assert_eq!(
        (
            &replies[1]["result"]["resultType"],
            &replies[1]["result"]["ttlMs"],
            &replies[1]["result"]["cacheScope"]
        ),
        (&json!("complete"), &json!(0), &json!("private"))
    );
    assert_eq!(names(&replies[1]["result"]["tools"]), TOOLS);

    assert_eq!(
        replies[2],
        json!({"jsonrpc": "2.0", "id": 3, "error": {
            "code": -32022,
            "message": "Unsupported protocol version",
            "data": {
                "supported": VERSIONS,
                "requested": "1900-01-01",
            },
        }})
    );
    assert_eq!(
        replies[3],
        json!({"jsonrpc": "2.0", "id": 4, "error": {
            "code": -32602,
            "message": "request _meta is missing or has malformed required fields: \
                        io.modelcontextprotocol/protocolVersion, io.modelcontextprotocol/clientCapabilities",
        }})
    );
    assert_eq!(
        replies[4],
        json!({"jsonrpc": "2.0", "id": 5, "error": {"code": -32601, "message": "store/clear"}})
    );
    assert_eq!(
        replies[5],
        json!({"jsonrpc": "2.0", "id": 6, "error": {"code": -32602, "message": "unknown tool: drop_tables"}})
    );
}

#[tokio::test]
async fn a_line_that_is_not_json_is_skipped() {
    let mut client = Client::start(Server::new(store("parse", &[]), false));
    client.send("{nope").await;
    client
        .send(&modern(1, "tools/list", json!({})).to_string())
        .await;
    let reply = client.reply().await;

    assert_eq!(reply["id"], 1);
    assert_eq!(names(&reply["result"]["tools"]), TOOLS);
}

#[tokio::test]
async fn every_tool_says_what_it_changes_and_takes() {
    let server = Server::new(store("tools", &[]), false);
    let replies = exchange(&server, &[modern(1, "tools/list", json!({}))]).await;

    for tool in replies[0]["result"]["tools"].as_array().unwrap() {
        let annotations = match tool["name"].as_str().unwrap() {
            // The client asks its user before it sends what changes the app's data.
            "request_write" => json!({
                "readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": false,
            }),
            "baseline_save" => json!({
                "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false,
            }),
            // A new folder of files under .tracepanel/reports each time; a note in the store each time.
            "report" | "annotate" => json!({
                "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false,
            }),
            _ => json!({"readOnlyHint": true, "openWorldHint": false}),
        };
        assert_eq!(tool["annotations"], annotations, "{}", tool["name"]);
        assert_eq!(
            tool.get("outputSchema").is_some(),
            ["find_traces", "compare_traces", "check", "report"]
                .contains(&tool["name"].as_str().unwrap()),
            "{}",
            tool["name"]
        );
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        assert!(!tool["description"].as_str().unwrap().contains("  "));
    }
}

#[tokio::test]
async fn a_trace_with_n_plus_one_in_a_few_lines() {
    let server = Server::new(store("n-plus-one", &examples()), false);

    assert_eq!(
        tool(&server, "get_trace", json!({"id": N_PLUS_ONE})).await,
        (
            "01M4GPC1BHG83SW8X460V23TM0  GET / → 200 · 28 ms · 151 SQL (3 ms) · view blog.views.post_list

issues (3):
  n+1  N+1: 50 similar queries · SELECT auth_user
      at blog/post_list.html (rendered from blog/views.py:28 in post_list)
      fix: The template `blog/post_list.html` makes these queries as it renders, one per row it shows. Load the related object in the same query: add `select_related()` for this ForeignKey to the queryset that produced these rows.
      fingerprint 3e55c87ed325564b
  n+1  N+1: 50 similar queries · SELECT blog_category
      at blog/post_list.html (rendered from blog/views.py:28 in post_list)
      fix: The template `blog/post_list.html` makes these queries as it renders, one per row it shows. Load the related object in the same query: add `select_related()` for this ForeignKey to the queryset that produced these rows.
      fingerprint cc5aafe33232b857
  n+1  N+1: 50 similar queries · SELECT blog_tag
      at blog/post_list.html (rendered from blog/views.py:28 in post_list)
      fix: The template `blog/post_list.html` makes these queries as it renders, one per row it shows. Load the related rows in one extra query: add `prefetch_related()` for this reverse or many-to-many relation to the queryset that produced these rows.
      fingerprint c9bf81e59a003513

tree (issues, errors and the slow branches):
  http GET / · 27.6 ms
    view blog.views.post_list · 27.5 ms
      template blog/post_list.html · 24.4 ms
        sql SELECT auth_user ×50 · 0.7 ms  [n+1] — blog/views.py:28 in post_list
        sql SELECT blog_category ×50 · 0.6 ms  [n+1] — blog/views.py:28 in post_list
        sql SELECT blog_tag ×50 · 0.7 ms  [n+1] — blog/views.py:28 in post_list
  … 1 more span · 1.2 ms; focus=tree shows them"
                .to_owned(),
            false
        )
    );
}

#[tokio::test]
async fn the_whole_tree_on_request() {
    let server = Server::new(store("tree", &examples()), false);
    let (text, _) = tool(
        &server,
        "get_trace",
        json!({"id": N_PLUS_ONE, "focus": "tree"}),
    )
    .await;
    let tree = &text[text.find("tree:").unwrap()..];

    assert_eq!(
        tree,
        "tree:
  http GET / · 27.6 ms
    view blog.views.post_list · 27.5 ms
      sql SELECT blog_post · 1.2 ms — blog/views.py:26 in post_list
      template blog/post_list.html · 24.4 ms
        sql SELECT auth_user ×50 · 0.7 ms  [n+1] — blog/views.py:28 in post_list
        sql SELECT blog_category ×50 · 0.6 ms  [n+1] — blog/views.py:28 in post_list
        sql SELECT blog_tag ×50 · 0.7 ms  [n+1] — blog/views.py:28 in post_list"
    );
}

/// A view in the browser that called a GraphQL server twice for `query Authors` and once for `mutation Save`.
fn view_of_graphql_calls() -> Value {
    let call = |id: &str, start: i64, kind: &str, name: &str| {
        json!({"id": id, "parent_id": "ROOT", "kind": "http.client", "name": "POST 127.0.0.1:8051/graphql",
               "start": start, "duration": 2000, "status": "ok",
               "attrs": {"http.request.method": "POST", "url.full": "http://127.0.0.1:8051/graphql",
                         "graphql.operation.type": kind, "graphql.operation.name": name}})
    };
    json!({
        "id": "01M4GQ1C11E0000000000000V0", "kind": "page", "name": "/authors", "start": 1_000_000,
        "duration": 9000, "status": "ok", "attrs": {"service.name": "library-web"},
        "spans": [
            {"id": "ROOT", "parent_id": null, "kind": "page", "name": "/authors", "start": 1_000_000,
             "duration": 9000, "status": "ok", "attrs": {}},
            call("A", 1_001_000, "query", "Authors"),
            call("B", 1_003_000, "query", "Authors"),
            call("C", 1_005_000, "mutation", "Save"),
        ],
        "logs": [], "errors": [], "links": [], "issues": [],
    })
}

#[tokio::test]
async fn calls_to_a_graphql_server_by_their_operation() {
    let server = Server::new(store("graphql-calls", &[view_of_graphql_calls()]), false);

    let (trace, _) = tool(
        &server,
        "get_trace",
        json!({"id": "01M4GQ1C11E0000000000000V0", "focus": "tree"}),
    )
    .await;
    let (calls, _) = tool(
        &server,
        "list_calls",
        json!({"trace": "01M4GQ1C11E0000000000000V0", "system": "http"}),
    )
    .await;

    assert_eq!(
        &trace[trace.find("tree:").unwrap()..],
        "tree:
  page /authors · 9.0 ms
    http.client GraphQL query Authors ×2 · 4.0 ms
    http.client GraphQL mutation Save · 2.0 ms"
    );

    assert_eq!(
        calls.lines().skip(1).collect::<Vec<_>>(),
        [
            "×2 in 1 trace · 4.0 ms · library-web 127.0.0.1: POST GraphQL query Authors",
            "×1 in 1 trace · 2.0 ms · library-web 127.0.0.1: POST GraphQL mutation Save",
        ]
    );
}

#[tokio::test]
async fn sql_without_its_values_unless_asked() {
    let dir = store("sql", &examples());
    let (plain, _) = tool(
        &Server::new(dir.clone(), false),
        "get_trace",
        json!({"id": N_PLUS_ONE, "focus": "sql"}),
    )
    .await;
    let (values, _) = tool(
        &Server::new(dir, true),
        "get_trace",
        json!({"id": N_PLUS_ONE, "focus": "sql"}),
    )
    .await;

    assert!(plain.contains(
        "SQL: 151 queries, 4 statements, 3 ms\n  ×1 · 1.2 ms · blog/views.py:26 in post_list\n"
    ));
    assert!(!plain.contains("params"));
    assert!(values.contains(
        "\n  ×50 · 0.7 ms · blog/views.py:28 in post_list\n    SELECT \"auth_user\".\"id\", \"auth_user\".\"password\", \
         \"auth_user\".\"last_login\", \"auth_user\".\"is_superuser\", \"auth_user\".\"username\", \"auth_user\".\"first_name\", \
         \"auth_user\".\"last_name\", \"auth_user\".\"email\", \"auth_user\".\"is_staff\", \"auth_user\".\"is_active\", \
         \"auth_user\".\"date_joined\" FROM \"auth_user\" WHERE \"auth_user\".\"id\" = %s LIMIT 21\n    params: [21]\n"
    ));
}

#[tokio::test]
async fn an_error_with_its_line_and_secrets_masked() {
    let mut error = example("python-django-error.json");
    error["errors"][0]["frames"][3]["locals"]["api_token"] = json!("'abc'");
    let dir = store("error", &[error]);
    let (plain, _) = tool(
        &Server::new(dir.clone(), false),
        "get_trace",
        json!({"id": ERROR}),
    )
    .await;
    let (values, _) = tool(&Server::new(dir, true), "get_trace", json!({"id": ERROR})).await;

    assert_eq!(
        plain,
        "01M4GPC3BF07PDY3T2QJEPN5YZ  GET /error/ → 500 · 29 ms · 1 SQL (54 µs) · view blog.views.error

issues (1):
  error  ZeroDivisionError: division by zero
      at blog/views.py:79 in error
      fingerprint d119e52c4da5791b

error (unhandled): builtins.ZeroDivisionError: division by zero
    blog/views.py:79 in error
      > return JsonResponse({\"ratio\": posts / 0})

tree (issues, errors and the slow branches):
  http GET /error/ · 29.2 ms  [error]
    view blog.views.error · 1.6 ms  [error]
    template <string template> · 8.9 ms
  … 1 more span · 0.1 ms; focus=tree shows them

logs from warning (1):
  error django.request: Internal Server Error: /error/ (.venv/lib/python3.11/site-packages/django/utils/log.py:253)"
    );

    assert!(values.contains(
        "      > return JsonResponse({\"ratio\": posts / 0})\n      locals: api_token=***, posts=200, \
         request=<WSGIRequest: GET '/error/'>\n"
    ));
}

#[tokio::test]
async fn a_dump_comes_with_its_values() {
    let mut fixed = example("python-django-fixed.json");
    let time = fixed["logs"][0]["time"].as_i64().unwrap() + 100;
    fixed["logs"].as_array_mut().unwrap().push(json!({
        "span_id": "01M4GPC1ESMAS8WD6BCPFAJCD5", "time": time, "level": "debug", "logger": "devtools",
        "message": "blog/views.py:35 post_list_fixed\n    posts: [<Post: 1>, <Post: 2>] (list) len=2",
        "exception": null,
        "attrs": {
            "log.kind": "dump",
            "code.origin": "blog/views.py:35 in post_list_fixed",
            "dump.args": [
                {"expr": "posts", "repr": "[\n    <Post: 1>,\n    <Post: 2>,\n]", "type": "list", "len": 2},
                {"expr": null, "repr": "'ready'", "type": "str", "len": 5},
            ],
        },
    }));
    let server = Server::new(store("dump", &[fixed]), false);

    let (trace, _) = tool(&server, "get_trace", json!({"id": FIXED})).await;
    // A dump shows by default, as warnings do; the info record doesn't.
    assert!(trace.ends_with(
        "logs from warning, and dumps (1):
  dump at blog/views.py:35 in post_list_fixed:
    posts = [ <Post: 1>, <Post: 2>, ] (list, len 2)
    'ready' (str, len 5)"
    ));

    assert_eq!(
        tool(&server, "search_logs", json!({"query": "has:dump"})).await.0,
        "logs (1, newest first):
<ago> debug devtools: dump at blog/views.py:35 in post_list_fixed: posts = [ <Post: 1>, <Post: 2>, ] (list, len 2); \
         'ready' (str, len 5) · GET /fixed/ (01M4GPC1ESW50X1ZHJJ3ZNP7VM)"
    );
}

#[tokio::test]
async fn before_and_after_a_fix() {
    let server = Server::new(store("compare", &examples()), false);

    assert_eq!(
        tool(&server, "compare_traces", json!({"before": N_PLUS_ONE, "after": FIXED})).await.0,
        "before  01M4GPC1BHG83SW8X460V23TM0  GET / → 200 · 28 ms · 151 SQL (3 ms) · view blog.views.post_list
after   01M4GPC1ESW50X1ZHJJ3ZNP7VM  GET /fixed/ → 200 · 6 ms · 2 SQL (0.4 ms) · view blog.views.post_list_fixed

time: 28 ms → 6 ms (-78%)
SQL: 151 → 2 queries (-99%), 3 ms → 0.4 ms
issues: 3 → 0 (3 fixed, 0 new, 0 still there)
  fixed  n+1  N+1: 50 similar queries · SELECT auth_user — blog/post_list.html (rendered from blog/views.py:28 in post_list)
  fixed  n+1  N+1: 50 similar queries · SELECT blog_category — blog/post_list.html (rendered from blog/views.py:28 in post_list)
  fixed  n+1  N+1: 50 similar queries · SELECT blog_tag — blog/post_list.html (rendered from blog/views.py:28 in post_list)
statements that changed (6):
  ×50 → ×0  SELECT \"auth_user\".\"id\", \"auth_user\".\"password\", \"auth_user\".\"last_login\", \"auth_user\".\"is_superuser\", \"auth_user\".\"username\", \"auth_user\".\"first_name\", \"auth_user\".\"last_name\", \"auth_user\".\"email\", \"…
  ×50 → ×0  SELECT \"blog_category\".\"id\", \"blog_category\".\"name\" FROM \"blog_category\" WHERE \"blog_category\".\"id\" = %s LIMIT 21
  ×50 → ×0  SELECT \"blog_tag\".\"id\", \"blog_tag\".\"name\" FROM \"blog_tag\" INNER JOIN \"blog_post_tags\" ON (\"blog_tag\".\"id\" = \"blog_post_tags\".\"tag_id\") WHERE \"blog_post_tags\".\"post_id\" = %s
  ×1 → ×0  SELECT \"blog_post\".\"id\", \"blog_post\".\"author_id\", \"blog_post\".\"category_id\", \"blog_post\".\"title\", \"blog_post\".\"body\", \"blog_post\".\"likes\", \"blog_post\".\"created\" FROM \"blog_post\" ORDER BY \"blog_post\".\"…
  ×0 → ×1  SELECT \"blog_post\".\"id\", \"blog_post\".\"author_id\", \"blog_post\".\"category_id\", \"blog_post\".\"title\", \"blog_post\".\"body\", \"blog_post\".\"likes\", \"blog_post\".\"created\", \"auth_user\".\"id\", \"auth_user\".\"passwor…
  ×0 → ×1  SELECT (\"blog_post_tags\".\"post_id\") AS \"_prefetch_related_val_post_id\", \"blog_tag\".\"id\", \"blog_tag\".\"name\" FROM \"blog_tag\" INNER JOIN \"blog_post_tags\" ON (\"blog_tag\".\"id\" = \"blog_post_tags\".\"tag_id\") …"
    );
}

#[tokio::test]
async fn lists_one_line_each() {
    let server = Server::new(store("lists", &examples()), false);

    assert_eq!(
        tool(&server, "find_traces", json!({"query": "has:n+1"}))
            .await
            .0,
        "traces (7, newest first):
01M4R1ER9RWER0QHV07BJDSZ7B  GET /api/feed → 200 · 13 ms · issues: n+1 · <ago>
01M5GCHAT0K3VJ6TN8C2XWB4FR  POST /summaries/ → 200 · 500 ms · issues: n+1 · <ago>
01M5GSTRG0K3VJ6TN8C2XWB4FR  GET /gallery/ → 200 · 48 ms · issues: duplicates, n+1 · <ago>
01M4GPCSNDHYSFJGJK7FY7NGH5  GET /books → 200 · 2 ms · 21 SQL (0.9 ms) · issues: n+1 · <ago>
01M4GPC5X4GTP7C29QTSE6VRAM  GET /async/ → 200 · 38 ms · 61 SQL (2 ms) · issues: n+1 · <ago>
01M4GPC1BHG83SW8X460V23TM0  GET / → 200 · 28 ms · 151 SQL (3 ms) · issues: n+1 · <ago>
01M4GPAPP2WXJQE2FXJ7PSQBG5  GET /api/posts → 200 · 5 ms · 14 SQL (0.3 ms) · issues: n+1 · <ago>"
    );

    assert_eq!(
        tool(
            &server,
            "list_issues",
            json!({"query": "kind:slow-sql", "limit": 1})
        )
        .await
        .0,
        "issues (1, most recent first):
slow-sql  Slow query: 376 ms · SELECT n (WITH)
    at app.go:130 in (*App).slowReport
    fix: Check the query plan (`EXPLAIN`) and add an index or narrow the query.
    1× · last <ago> · on GET /reports/slow · fingerprint d21ce3db4a532371"
    );

    assert_eq!(
        tool(
            &server,
            "get_issue",
            json!({"fingerprint": "d119e52c4da5791b"})
        )
        .await
        .0,
        "error  ZeroDivisionError: division by zero
    at blog/views.py:79 in error
    1× · last <ago> · on GET /error/ · fingerprint d119e52c4da5791b
first seen <ago>

latest traces:
  01M4GPC3BF07PDY3T2QJEPN5YZ  GET /error/ → 500 · 29 ms · 1 SQL (54 µs) · issues: error · <ago>"
    );

    assert_eq!(
        tool(&server, "list_endpoints", json!({"limit": 2})).await.0,
        "endpoints (2, busiest first):
GET /slow-transaction/ · 1 call · p50 611 ms · p95 611 ms · 2.0 SQL avg · 1 with issues · last <ago>
GET /api/checkout · 1 call · p50 609 ms · p95 609 ms · 1 with issues · last <ago>"
    );

    assert_eq!(
        tool(&server, "list_calls", json!({"query": "system:sql", "limit": 1})).await.0,
        "calls (1, heaviest first):
sql app.sqlite3 · ×1 in 1 trace · up to 1 per trace · total 599 ms · slowest 599 ms · app/api.py:56 in report
    WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 2000000) SELECT count(*) FROM c
    e.g. trace 01M4GPB3578QTR3FS1P9G47DTX · call:070b2f637f88284a"
    );

    assert_eq!(
        tool(&server, "search_logs", json!({"query": "level>=warning"})).await.0,
        "logs (3, newest first):
<ago> error django.dispatch: Error calling notify_warehouse in Signal.send_robust() (warehouse offline) · POST /checkout/ (01M4GPD7Q0K3VJ6TN8C2XWB4FR)
<ago> error django.request: Internal Server Error: /error/ · GET /error/ (01M4GPC3BF07PDY3T2QJEPN5YZ)
<ago> warning app.api: report scanned 2000000 rows · GET /api/report (01M4GPB3578QTR3FS1P9G47DTX)"
    );
}

#[tokio::test]
async fn wait_for_trace_returns_the_request_made_meanwhile() {
    let dir = store("wait", &examples());
    let server = Server::new(dir.clone(), false);
    let mut next = example("go-fixed.json");
    next["id"] = json!("01M4GPCSS3KSESQME6H6J7M999");
    let writer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        next["start"] = json!(tracepanel_store_local::search::now_us());
        write(&dir, &[next]);
    });

    let (text, failed) = tool(
        &server,
        "wait_for_trace",
        json!({"query": "route:/books/fixed", "timeout_s": 10}),
    )
    .await;
    writer.join().unwrap();

    assert!(!failed);
    assert!(
        text.starts_with(
            "01M4GPCSS3KSESQME6H6J7M999  GET /books/fixed → 200 · 0.4 ms · 1 SQL (0.1 ms)"
        ),
        "{text}"
    );
}

#[tokio::test]
async fn wait_for_trace_says_when_nothing_came() {
    let server = Server::new(store("wait-nothing", &examples()), false);

    assert_eq!(
        tool(&server, "wait_for_trace", json!({"query": "route:/nowhere", "timeout_s": 1})).await,
        (
            "No new trace matching `route:/nowhere` in 1 s. Is the app running with Tracepanel, and did the request \
             reach it? find_traces shows what was recorded."
                .to_owned(),
            true
        )
    );
}

#[tokio::test]
async fn mistakes_come_back_for_the_model_to_correct() {
    let server = Server::new(store("mistakes", &examples()), false);

    assert_eq!(
        tool(&server, "find_traces", json!({"query": "colour:red"})).await,
        (
            "Unknown filter 'colour'. Use one of: by, cache, call, call_duration, db, duration, group, has, kind, method, \
             name, operation, path, peer, queries, queue, route, service, session, since, span, state, status, system, \
             task, trace, until, user, view"
                .to_owned(),
            true
        )
    );
    assert_eq!(
        tool(
            &server,
            "get_trace",
            json!({"id": "01M4GPC1BHG83SW8X460V23TZZ"})
        )
        .await,
        (
            "No trace 01M4GPC1BHG83SW8X460V23TZZ: find_traces lists the recent ones.".to_owned(),
            true
        )
    );
    assert_eq!(
        tool(&server, "get_trace", json!({})).await,
        ("id is required".to_owned(), true)
    );
    assert_eq!(
        tool(
            &server,
            "get_trace",
            json!({"id": N_PLUS_ONE, "focus": "everything"})
        )
        .await,
        (
            "focus is one of issues, tree, sql, logs; not everything".to_owned(),
            true
        )
    );
    assert_eq!(
        tool(&server, "get_issue", json!({"fingerprint": "0000"})).await,
        ("No issue 0000: list_issues lists them.".to_owned(), true)
    );
}

#[tokio::test]
async fn without_a_store_it_says_how_to_get_one() {
    let dir = std::env::temp_dir().join(format!("tracepanel-mcp-{}-none", std::process::id()));
    let server = Server::new(dir.clone(), false);

    assert_eq!(
        tool(&server, "find_traces", json!({})).await,
        (
            format!(
                "No traces yet: {} has no store. Run the app with Tracepanel and make a request.",
                dir.display()
            ),
            true
        )
    );
    assert!(!dir.exists(), "reading never creates the store");
}

/// The store of an older format only (an agent before this one wrote it): said, and the older agent that still runs
/// on it, with its version.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_older_agents_store_is_said() {
    let dir = std::env::temp_dir().join(format!("tracepanel-mcp-{}-older", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ours: u32 = tracepanel_store_local::version().parse().unwrap();
    let file = format!("traces.v{}.sqlite3", ours - 1);
    std::fs::write(dir.join(&file), "").unwrap();
    std::fs::write(dir.join(format!("traces.v{}.sqlite3", ours - 3)), "").unwrap();
    let server = Server::new(dir.clone(), false);

    let (stopped, _) = tool(&server, "find_traces", json!({})).await;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let console = format!("http://{}/", listener.local_addr().unwrap());
    let older = axum::Router::new().route(
        "/api/app",
        axum::routing::get(|| async { axum::Json(json!({"agent": "0.17.0", "settings": null})) }),
    );
    tokio::spawn(axum::serve(listener, older).into_future());
    std::fs::write(dir.join("console.addr"), format!("{console}\n")).unwrap();

    let (running, _) = tool(&server, "find_traces", json!({})).await;
    let (checked, _) = tool(&server, "check", json!({})).await;

    let ours = env!("CARGO_PKG_VERSION");
    assert_eq!(
        stopped,
        format!(
            "No traces yet in this version's store: {} has only {file}, an older Tracepanel agent's. Run the app \
             with this version ({ours}) and make a request.",
            dir.display()
        )
    );
    let said = format!(
        "No traces in this version's store: an older Tracepanel agent (0.17.0) runs on {}, writing {file}, which \
         this one ({ours}) doesn't read. Stop it (or the app that started it) and start the app with this version, \
         or give that app a store of its own.",
        dir.display()
    );
    assert_eq!(running, said);
    assert!(checked.contains(&said), "{checked}");
    assert!(!tracepanel_store_local::path_in(&dir).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The lines an answer ends with, from its last blank line on: its console link.
fn ending(text: &str) -> &str {
    text.rsplit_once("\n\n").map_or(text, |(_, end)| end)
}

#[tokio::test]
async fn answers_link_to_exactly_what_they_name_in_the_console() {
    let dir = store("console", &examples());
    std::fs::write(dir.join("console.addr"), "http://127.0.0.1:8765/\n").unwrap();
    let server = Server::new(dir, false);
    let calls = [
        ("get_trace", json!({"id": N_PLUS_ONE})),
        ("get_trace", json!({"id": FIXED})),
        ("get_trace", json!({"id": ERROR})),
        ("get_trace", json!({"id": N_PLUS_ONE, "focus": "sql"})),
        (
            "compare_traces",
            json!({"before": N_PLUS_ONE, "after": FIXED}),
        ),
        ("check", json!({"trace": N_PLUS_ONE})),
        ("find_traces", json!({"query": "has:n+1 status>=200"})),
        ("list_issues", json!({"query": "kind:n+1"})),
        ("get_issue", json!({"fingerprint": "d119e52c4da5791b"})),
        ("list_endpoints", json!({})),
        ("list_calls", json!({"query": "system:sql op:select"})),
        ("list_calls", json!({"trace": N_PLUS_ONE})),
        ("search_logs", json!({"query": "level>=warning"})),
        ("search_logs", json!({"trace": FIXED})),
    ];
    let mut endings = Vec::new();
    for (name, arguments) in calls {
        let (text, _) = tool(&server, name, arguments).await;
        endings.push(format!("{name}: {}", ending(&text)));
    }

    assert_eq!(
        endings.join("\n"),
        "get_trace: console: http://127.0.0.1:8765/#/t/01M4GPC1BHG83SW8X460V23TM0?tab=issues
  N+1: 50 similar queries · SELECT auth_user: http://127.0.0.1:8765/#/t/01M4GPC1BHG83SW8X460V23TM0?tab=tree&span=01M4GPC1BN9BSYX57N97NFW93B
  N+1: 50 similar queries · SELECT blog_category: http://127.0.0.1:8765/#/t/01M4GPC1BHG83SW8X460V23TM0?tab=tree&span=01M4GPC1BPXJWCFATDZFSHCCXZ
  N+1: 50 similar queries · SELECT blog_tag: http://127.0.0.1:8765/#/t/01M4GPC1BHG83SW8X460V23TM0?tab=tree&span=01M4GPC1BPF9VY56GM9G1TGJP9
get_trace: console: http://127.0.0.1:8765/#/t/01M4GPC1ESW50X1ZHJJ3ZNP7VM?tab=tree
get_trace: console: http://127.0.0.1:8765/#/t/01M4GPC3BF07PDY3T2QJEPN5YZ?tab=error
  ZeroDivisionError: division by zero: http://127.0.0.1:8765/#/t/01M4GPC3BF07PDY3T2QJEPN5YZ?tab=tree&span=01M4GPC3BF87PJ8PEQ6YZ8XMJT
get_trace: console: http://127.0.0.1:8765/#/t/01M4GPC1BHG83SW8X460V23TM0?tab=sql
compare_traces: console before: http://127.0.0.1:8765/#/t/01M4GPC1BHG83SW8X460V23TM0?tab=issues
console after:  http://127.0.0.1:8765/#/t/01M4GPC1ESW50X1ZHJJ3ZNP7VM?tab=tree
check: console: http://127.0.0.1:8765/#/t/01M4GPC1BHG83SW8X460V23TM0?tab=issues
find_traces: console: http://127.0.0.1:8765/#/traces?q=has%3An%2B1+status%3E%3D200
list_issues: console: http://127.0.0.1:8765/#/issues?q=kind%3An%2B1
get_issue: console: http://127.0.0.1:8765/#/issue/d119e52c4da5791b?in=errors
list_endpoints: console: http://127.0.0.1:8765/#/endpoints
list_calls: console: http://127.0.0.1:8765/#/calls/sql?q=op%3Aselect
list_calls: console: http://127.0.0.1:8765/#/t/01M4GPC1BHG83SW8X460V23TM0?tab=sql
search_logs: console: http://127.0.0.1:8765/#/logs?q=level%3E%3Dwarning
search_logs: console: http://127.0.0.1:8765/#/t/01M4GPC1ESW50X1ZHJJ3ZNP7VM?tab=logs"
    );

    // In the JSON too, for clients that show the model that, not the text.
    let checked = tool_result(&server, "check", json!({"trace": N_PLUS_ONE})).await;
    let link = "http://127.0.0.1:8765/#/t/01M4GPC1BHG83SW8X460V23TM0?tab=issues";
    assert_eq!(
        (
            &checked["structuredContent"]["console"],
            &checked["structuredContent"]["endpoints"][0]["console_url"]
        ),
        (&json!(link), &json!(link))
    );
}

#[tokio::test]
async fn without_a_console_answers_say_how_to_start_one() {
    let server = Server::new(store("no-console", &examples()), false);

    for (name, arguments) in [
        ("get_trace", json!({"id": N_PLUS_ONE})),
        ("get_profile", json!({"id": N_PLUS_ONE})),
        (
            "compare_traces",
            json!({"before": N_PLUS_ONE, "after": FIXED}),
        ),
        ("check", json!({"trace": N_PLUS_ONE})),
        ("find_traces", json!({})),
        ("list_issues", json!({})),
        ("get_issue", json!({"fingerprint": "d119e52c4da5791b"})),
        ("list_endpoints", json!({})),
        ("list_calls", json!({})),
        ("list_calls", json!({"trace": N_PLUS_ONE})),
        ("search_logs", json!({})),
        ("search_logs", json!({"trace": FIXED})),
    ] {
        let result = tool_result(&server, name, arguments).await;
        let text = result["content"][0]["text"].as_str().unwrap();

        if result["isError"] == true {
            // Without a profile, it says how to get one, and nothing is named.
            assert_eq!(name, "get_profile", "{text}");
            continue;
        }
        assert!(
            text.ends_with(&format!("\n\n{NOT_RUNNING}")),
            "{name}: {text}"
        );
    }
}

#[tokio::test]
async fn a_big_trace_is_cut_to_the_budget() {
    let mut doc = example("go-fixed.json");
    let root = doc["spans"][0]["id"].clone();
    let spans = doc["spans"].as_array_mut().unwrap();
    for n in 0..600 {
        spans.push(json!({
            "id": format!("01M4GPCSS3KSESQME6H{n:07}"),
            "parent_id": root,
            "kind": "sql",
            "name": format!("SELECT table_{n}"),
            "start": 1791561721635900_i64 + n,
            "duration": 100,
            "status": "ok",
            "attrs": {"db.fingerprint": format!("SELECT * FROM table_{n} WHERE id = ?")},
        }));
    }
    let server = Server::new(store("big", &[doc]), false);
    let (text, failed) = tool(
        &server,
        "get_trace",
        json!({"id": "01M4GPCSS3KSESQME6H6J7M540", "focus": "sql"}),
    )
    .await;

    assert!(!failed);
    assert!(text.len() < 16_200, "{}", text.len());
    let last = text.lines().last().unwrap();
    assert!(
        last.starts_with("… cut: ")
            && last.ends_with(" more characters (a narrower query or focus shows the rest)"),
        "{last}"
    );
}

/// A task run, `0…0<letter>`, with these attributes.
fn task_run(letter: char, start: i64, attrs: Value) -> Value {
    let mut all = json!({"service.name": "shop", "task.system": "rq", "task.state": "SUCCESS"});
    all.as_object_mut()
        .unwrap()
        .extend(attrs.as_object().unwrap().clone());
    json!({
        "id": format!("01M4W0RKF10W00000000000{letter}00"), "kind": "task", "name": format!("shop.jobs.{letter}"),
        "start": start, "duration": 2000, "status": "ok", "attrs": all,
        "spans": [{"id": "ROOT", "parent_id": null, "kind": "task.run", "name": format!("shop.jobs.{letter}"),
                   "start": start, "duration": 2000, "status": "ok", "attrs": {}}],
        "logs": [], "errors": [], "links": [], "issues": [],
    })
}

#[tokio::test]
async fn a_task_run_says_its_workflow() {
    // C waited for A and B (RQ's depends_on), and runs in a group with D.
    let docs = [
        task_run('A', 1_000_000, json!({"task.id": "a"})),
        task_run('B', 2_000_000, json!({"task.id": "b"})),
        task_run(
            'C',
            3_000_000,
            json!({"task.id": "c", "task.parent_id": "a", "task.root_id": "a", "task.depends_on": ["a", "b"],
                   "task.group_id": "g"}),
        ),
        task_run(
            'D',
            4_000_000,
            json!({"task.id": "d", "task.group_id": "g"}),
        ),
    ];
    let server = Server::new(store("workflow", &docs), false);

    let (text, error) = tool(
        &server,
        "get_trace",
        json!({"id": "01M4W0RKF10W00000000000C00"}),
    )
    .await;

    assert!(!error);
    assert_eq!(
        text.split_once("\n\nfollows:").map(|(_, rest)| rest),
        Some(
            "
  01M4W0RKF10W00000000000A00  task shop.jobs.A (success) · 2 ms · <ago>
  01M4W0RKF10W00000000000B00  task shop.jobs.B (success) · 2 ms · <ago>
group g (2 tasks):
  01M4W0RKF10W00000000000D00  task shop.jobs.D (success) · 2 ms · <ago>"
        )
    );
}

const SLOW: &str = "01M4PR0F11E0000000000000S0";
const QUICK: &str = "01M4PR0F11E0000000000000Q0";
const JS: &str = "01M4PR0F11E0000000000000J0";

/// A request to `/reports/sales` of `id`, `duration` long, with `profile` as the SDK sent it.
fn profiled(id: &str, duration: i64, profile: Value) -> Value {
    json!({
        "id": id, "kind": "http", "name": "GET /reports/sales", "start": 1_791_561_721_000_000_i64,
        "duration": duration, "status": "ok",
        "attrs": {"service.name": "shop", "http.method": "GET", "http.path": "/reports/sales", "http.route": "/reports/sales",
                  "http.status_code": 200},
        "spans": [{"id": format!("{id}R"), "parent_id": null, "kind": "http", "name": "GET /reports/sales",
                   "start": 1_791_561_721_000_000_i64, "duration": duration, "status": "ok", "attrs": {}}],
        "logs": [], "errors": [], "links": [], "issues": [], "profile": profile,
    })
}

/// The frames of a Django view on ASGI as the Python SDK names them: the view awaits a sleep, builds cards with
/// json.dumps, runs a query; the last is the line in build_cards that allocated.
fn python_frames() -> Value {
    let frame = |function: &str, module: &str, file: &str, line: i64, in_app: bool| json!({"function": function, "module": module, "file": file, "line": line, "in_app": in_app});
    let mut view = frame("sales", "reports.views", "reports/views.py", 18, true);
    view["at_line"] = json!(24);
    let mut sleep = frame("sleep", "asyncio.tasks", "asyncio/tasks.py", 640, false);
    sleep["waiting"] = json!(true);
    let mut allocating = frame("build_cards", "reports.cards", "reports/cards.py", 40, true);
    allocating["at_line"] = json!(44);
    json!([
        frame(
            "ASGIHandler.handle",
            "django.core.handlers.asgi",
            "django/core/handlers/asgi.py",
            160,
            false
        ),
        view,
        frame("build_cards", "reports.cards", "reports/cards.py", 40, true),
        frame("dumps", "json", "json/__init__.py", 231, false),
        frame(
            "SQLCompiler.execute_sql",
            "django.db.models.sql.compiler",
            "django/db/models/sql/compiler.py",
            1574,
            false
        ),
        sleep,
        allocating,
    ])
}

/// `count` samples of a stack, one bucket of ten each from `first` on.
fn timed_stack(frames: Value, first: i64, count: i64) -> Value {
    let at: Vec<Value> = (0..count / 10).map(|n| json!([first + n, 10])).collect();
    json!({"frames": frames, "count": count, "at": at})
}

/// 200 ms: json.dumps in build_cards for half of it, then build_cards, a query and a sleep; 10 ms not sampled at
/// the end. 48 MB at the peak, most of it json.dumps's.
fn slow_profile() -> Value {
    json!({
        "interval_us": 1000, "samples": 190, "dropped": 10, "bucket_us": 10_000,
        "frames": python_frames(),
        "stacks": [
            timed_stack(json!([0, 1, 2, 3]), 0, 100),
            timed_stack(json!([0, 1, 2]), 10, 20),
            timed_stack(json!([0, 1, 4]), 12, 30),
            timed_stack(json!([0, 1, 5]), 15, 40),
        ],
        "memory": {
            "peak": 50_331_648, "net": 1_258_291, "allocated": 94_371_840, "sites_at": "peak", "shared": false,
            "sites": [
                {"frames": [0, 1, 6, 3], "bytes": 31_457_280, "count": 1200},
                {"frames": [0, 1, 2], "bytes": 8_388_608, "count": 64},
                {"frames": [0, 1, 4], "bytes": 2_097_152, "count": 300},
            ],
        },
        "gc": {"collections": 2, "pause_us": 3000, "pauses": [[50_000, 1000, 0], [120_000, 2000, 2]]},
    })
}

/// 20 ms after the fix, untimed: build_cards and the query. 6 MB at the peak, the sites at the end.
fn quick_profile() -> Value {
    json!({
        "interval_us": 1000, "samples": 20,
        "frames": python_frames(),
        "stacks": [{"frames": [0, 1, 2], "count": 8}, {"frames": [0, 1, 4], "count": 12}],
        "memory": {
            "peak": 6_291_456, "net": 10_240, "sites_at": "end", "shared": true,
            "sites": [{"frames": [0, 1, 6], "bytes": 4_194_304, "count": 10}],
        },
    })
}

fn profiles_store(name: &str) -> PathBuf {
    let mut cpu_only = profiled(JS, 20_000, quick_profile());
    cpu_only["profile"]
        .as_object_mut()
        .unwrap()
        .remove("memory");
    // Profiled because the panel's cookie asked, as the SDK says on its root span.
    cpu_only["spans"][0]["attrs"]["profile.reason"] = json!("cookie");
    store(
        name,
        &[
            example("python-django-fixed.json"),
            profiled(SLOW, 200_000, slow_profile()),
            profiled(QUICK, 20_000, quick_profile()),
            cpu_only,
        ],
    )
}

#[tokio::test]
async fn a_cpu_profile_by_function_and_path() {
    let server = Server::new(profiles_store("profile-cpu"), false);

    assert_eq!(
        tool(&server, "get_profile", json!({"id": SLOW, "top": 3})).await,
        (
            "01M4PR0F11E0000000000000S0  GET /reports/sales → 200 · 200 ms
CPU profile: 200 ms profiled of the trace's 200 ms · 190 samples, one every 1 ms
time by share (as the time strip says it): Your code 147 ms (74%) · GC 3 ms (1%) · Waiting 50 ms (25%)
waiting (a sleep, a socket, a lock, the event loop: not computing): 50 ms (25%), most in asyncio.sleep in sales at reports/views.py:24
not sampled: 10 ms (other traces ran on the same thread), filled in from the samples around it
GC: 2 collections, 3.0 ms paused
note: a sample every 1 ms: a function that ran for less may be missed or miscounted. Its memory was counted too, which slows the code down: these times are higher than without it.

functions by self time (your code: library calls counted to the function of yours that made them):
  119 ms  60%  build_cards (yours) — reports/cards.py:40 · total 120 ms
  50 ms  25%  waiting · sleep · total 50 ms
  28 ms  14%  sales (yours) — reports/views.py:24 · total 200 ms

functions by total time:
  200 ms  100%  sales (yours) — reports/views.py:24 · self 28 ms
  120 ms  60%  build_cards (yours) — reports/cards.py:40 · self 119 ms
  50 ms  25%  waiting · sleep · self 50 ms

hottest paths (outermost first):
  119 ms  60%  sales (reports/views.py:24) → build_cards (reports/cards.py:40)
  50 ms  25%  sales (reports/views.py:24) → waiting · sleep
  28 ms  14%  sales (reports/views.py:24)
  2 ms  1%  sales (reports/views.py:24) → GC
  1 ms  <1%  sales (reports/views.py:24) → build_cards (reports/cards.py:40) → GC"
                .to_owned(),
            false
        )
    );
}

#[tokio::test]
async fn a_memory_profile_by_site() {
    let server = Server::new(profiles_store("profile-memory"), false);

    assert_eq!(
        tool(&server, "get_profile", json!({"id": SLOW, "kind": "memory"})).await,
        (
            "01M4PR0F11E0000000000000S0  GET /reports/sales → 200 · 200 ms
memory profile: peak 48 MB above where it started · net +1.2 MB · 90 MB allocated in all
GC: 2 collections, 3.0 ms paused
note: counting memory slows the code down (Python's tracemalloc, a short request several times over; Node's heap sampler less, and a full GC after the response): compare times on traces profiled without it.

allocation sites at the peak (3 of 3, 40 MB in all, largest first; ×: allocations counted):
  30 MB  75%  ×1200  build_cards (yours) — reports/cards.py:44 · allocated in dumps — json/__init__.py:231
  8.0 MB  20%  ×64  build_cards (yours) — reports/cards.py:40
  2.0 MB  5%  ×300  sales (yours) — reports/views.py:24 · allocated in SQLCompiler.execute_sql — django/db/models/sql/compiler.py:1574"
                .to_owned(),
            false
        )
    );

    assert_eq!(
        tool(&server, "get_profile", json!({"id": QUICK, "kind": "memory"})).await.0,
        "01M4PR0F11E0000000000000Q0  GET /reports/sales → 200 · 20 ms
memory profile: peak 6.0 MB above where it started · net +10 KB
note: the sites are where the memory was at the trace's end, not at its peak.
note: other traces ran in the process meanwhile: these numbers include what they allocated.
note: counting memory slows the code down (Python's tracemalloc, a short request several times over; Node's heap sampler less, and a full GC after the response): compare times on traces profiled without it.

allocation sites at the end (1 of 1, 4.0 MB in all, largest first; ×: allocations counted):
  4.0 MB  100%  ×10  build_cards (yours) — reports/cards.py:44"
    );
}

#[tokio::test]
async fn a_node_memory_profile_reads_the_same() {
    // As the JavaScript SDK sends it: no modules, frames where functions are defined, V8's sampled sites at the end.
    let frame = |function: &str, file: &str, line: i64, in_app: bool| json!({"function": function, "module": null, "file": file, "line": line, "in_app": in_app});
    let profile = json!({
        "interval_us": 1000, "samples": 12,
        "frames": [
            frame("handle", "node_modules/express/lib/router/layer.js", 86, false),
            frame("sales", "src/reports.ts", 12, true),
            frame("buildCards", "src/cards.ts", 30, true),
            frame("stringify", "", 0, false),
        ],
        "stacks": [{"frames": [0, 1, 2, 3], "count": 9}, {"frames": [0, 1, 2], "count": 3}],
        "memory": {
            "peak": 25_165_824, "net": 3_145_728, "sites_at": "end", "shared": false,
            "sites": [{"frames": [0, 1, 2, 3], "bytes": 3_145_728, "count": 96}],
        },
        "gc": {"collections": 1, "pause_us": 1500, "pauses": [[4000, 1500, 0]]},
    });
    let server = Server::new(
        store("profile-node", &[profiled(JS, 14_000, profile)]),
        false,
    );

    assert_eq!(
        tool(&server, "get_profile", json!({"id": JS, "kind": "memory"})).await.0,
        "01M4PR0F11E0000000000000J0  GET /reports/sales → 200 · 14 ms
memory profile: peak 24 MB above where it started · net +3.0 MB
GC: 1 collection, 1.5 ms paused
note: the sites are where the memory was at the trace's end, not at its peak.
note: counting memory slows the code down (Python's tracemalloc, a short request several times over; Node's heap sampler less, and a full GC after the response): compare times on traces profiled without it.

allocation sites at the end (1 of 1, 3.0 MB in all, largest first; ×: allocations counted):
  3.0 MB  100%  ×96  buildCards (yours) — src/cards.ts:30 · allocated in stringify"
    );
    assert_eq!(
        tool(&server, "get_profile", json!({"id": JS})).await.0,
        "01M4PR0F11E0000000000000J0  GET /reports/sales → 200 · 14 ms
CPU profile: 14 ms profiled of the trace's 14 ms · 12 samples, one every 1 ms
time by share (as the time strip says it): Your code 13 ms (89%) · GC 1 ms (11%)
GC: 1 collection, 1.5 ms paused
note: a sample every 1 ms: a function that ran for less may be missed or miscounted. Its memory was counted too, which slows the code down: these times are higher than without it.

functions by self time (your code: library calls counted to the function of yours that made them):
  12 ms  100%  buildCards (yours) — src/cards.ts:30 · total 12 ms

functions by total time:
  12 ms  100%  sales (yours) — src/reports.ts:12 · self 0 µs
  12 ms  100%  buildCards (yours) — src/cards.ts:30 · self 12 ms

hottest paths (outermost first):
  12 ms  100%  sales (src/reports.ts:12) → buildCards (src/cards.ts:30)"
    );
}

#[tokio::test]
async fn a_trace_says_it_was_profiled() {
    let server = Server::new(profiles_store("profile-trace"), false);
    let (slow, _) = tool(&server, "get_trace", json!({"id": SLOW})).await;
    let (cpu_only, _) = tool(&server, "get_trace", json!({"id": JS})).await;
    let (none, _) = tool(&server, "get_trace", json!({"id": FIXED})).await;

    assert!(
        slow.starts_with(
            "01M4PR0F11E0000000000000S0  GET /reports/sales → 200 · 200 ms\nprofiled: cpu, memory → get_profile\n\nissues: none"
        ),
        "{slow}"
    );

    assert!(
        cpu_only.starts_with("01M4PR0F11E0000000000000J0  GET /reports/sales → 200 · 20 ms\nprofiled: cpu (by the panel's cookie) → get_profile\n\n"),
        "{cpu_only}"
    );

    assert!(!none.contains("profiled"), "{none}");
}

#[tokio::test]
async fn without_a_profile_it_says_how_to_get_one() {
    let server = Server::new(profiles_store("profile-none"), false);

    assert_eq!(
        tool(&server, "get_profile", json!({"id": FIXED})).await,
        (
            "Trace 01M4GPC1ESW50X1ZHJJ3ZNP7VM has no profile. Make the request again with an `X-Tracepanel-Profile: 1` \
             header (`memory` to count its memory too) or a `tracepanel_profile=1` cookie, or turn on the `profile` \
             setting to profile every trace; then wait_for_trace and get_profile."
                .to_owned(),
            true
        )
    );

    assert_eq!(
        tool(&server, "get_profile", json!({"id": JS, "kind": "memory"})).await,
        (
            "Trace 01M4PR0F11E0000000000000J0 has a CPU profile but its memory wasn't counted. Make the request \
             again with an `X-Tracepanel-Profile: memory` header or a `tracepanel_profile=memory` cookie (the \
             `profile_memory` setting counts every profiled trace's); then wait_for_trace and get_profile."
                .to_owned(),
            true
        )
    );

    assert_eq!(
        tool(&server, "get_profile", json!({"id": SLOW, "kind": "heap"})).await,
        ("kind is cpu or memory; not heap".to_owned(), true)
    );
}

#[tokio::test]
async fn before_and_after_a_fix_with_profiles() {
    let server = Server::new(profiles_store("profile-compare"), false);

    assert_eq!(
        tool(&server, "compare_traces", json!({"before": SLOW, "after": QUICK})).await.0,
        "before  01M4PR0F11E0000000000000S0  GET /reports/sales → 200 · 200 ms
after   01M4PR0F11E0000000000000Q0  GET /reports/sales → 200 · 20 ms

time: 200 ms → 20 ms (-90%)
SQL: 0 → 0 queries, 0 µs → 0 µs
issues: 0 → 0 (0 fixed, 0 new, 0 still there)
profile: 200 ms → 20.0 ms profiled, of which waiting 50.0 ms → 0.0 ms
functions whose self time changed most:
  build_cards (reports/cards.py:40): 119 ms → 8.0 ms
  waiting · sleep: 50.0 ms → 0.0 ms
  sales (reports/views.py:18): 28.0 ms → 12.0 ms
  GC: 3.0 ms → 0.0 ms
memory: peak 48 MB → 6.0 MB, net +1.2 MB → +10 KB
allocation sites that changed most:
  build_cards (yours) — reports/cards.py:44 · allocated in dumps — json/__init__.py:231: 30 MB → 0 B
  build_cards (yours) — reports/cards.py:40: 8.0 MB → 0 B
  build_cards (yours) — reports/cards.py:44: 0 B → 4.0 MB
  sales (yours) — reports/views.py:24 · allocated in SQLCompiler.execute_sql — django/db/models/sql/compiler.py:1574: 2.0 MB → 0 B"
    );

    let (one, _) = tool(
        &server,
        "compare_traces",
        json!({"before": FIXED, "after": QUICK}),
    )
    .await;
    assert!(
        one.ends_with(
            "\nprofile: only the after trace was profiled; profile the before one too to compare (an \
             `X-Tracepanel-Profile: 1` header)."
        ),
        "{one}"
    );
}

#[tokio::test]
async fn a_profile_too_short_for_a_sample() {
    let profile = json!({"interval_us": 1000, "samples": 0, "dropped": 0, "bucket_us": 10_000, "frames": [], "stacks": []});
    let server = Server::new(
        store("profile-empty", &[profiled(QUICK, 2_900, profile)]),
        false,
    );

    assert_eq!(
        tool(&server, "get_profile", json!({"id": QUICK})).await,
        (
            "01M4PR0F11E0000000000000Q0  GET /reports/sales → 200 · 3 ms
CPU profile: 0 ms profiled of the trace's 3 ms · 0 samples, one every 1 ms
time by share (as the time strip says it): Not profiled 3 ms (100%)
note: a sample every 1 ms: a function that ran for less may be missed or miscounted.

No samples: the trace was over before the profiler saw its code (one sample every 1 ms); its time by share is its spans'."
                .to_owned(),
            false
        )
    );
}

/// A ULID of the chain test's own: `n` padded.
fn chain_id(n: u32) -> String {
    format!("01M4C4A1N5{n:0>16}")
}

/// A BFF's request whose step calls a service twice; the service logs in its query, one of them an error.
fn chain_docs(start: i64) -> Vec<Value> {
    let span = |n: u32, parent: Option<u32>, kind: &str, name: &str, at: i64, w3c: Option<&str>| {
        let mut attrs = json!({});
        if let Some(w3c) = w3c {
            attrs["w3c.span_id"] = json!(w3c);
        }
        if kind == "http.client" {
            attrs["url.full"] = json!(format!("http://library-api{}", &name[4..]));
        }
        json!({"id": chain_id(n), "parent_id": parent.map(chain_id), "kind": kind, "name": name, "start": start + at,
               "duration": 100, "status": "ok", "attrs": attrs})
    };
    let log = |n: u32, at: i64, level: &str, logger: &str, message: &str| {
        json!({"span_id": chain_id(n), "time": start + at, "level": level, "logger": logger, "message": message,
               "exception": null, "attrs": {}})
    };
    let doc = |n: u32,
               app: &str,
               name: &str,
               at: i64,
               parent: Option<&str>,
               spans: Vec<Value>,
               logs: Vec<Value>| {
        let mut attrs =
            json!({"service.name": app, "w3c.trace_id": "4bf92f3577b34da6a3ce929d0e0e47c2"});
        if let Some(parent) = parent {
            attrs["w3c.parent_span_id"] = json!(parent);
        }
        json!({"id": chain_id(n), "kind": "http", "name": name, "start": start + at, "duration": 1000, "status": "ok",
               "attrs": attrs, "spans": spans, "logs": logs, "errors": [], "links": [], "issues": []})
    };
    let mut bff_root = span(101, None, "http", "POST /graphql", 0, None);
    bff_root["duration"] = json!(1000);
    let mut step = span(102, Some(101), "function", "Book.author", 100, None);
    step["duration"] = json!(600);
    vec![
        doc(
            1,
            "library-bff",
            "POST /graphql",
            0,
            None,
            vec![
                bff_root,
                step,
                span(
                    103,
                    Some(102),
                    "http.client",
                    "GET /authors/1",
                    200,
                    Some("c000000000000001"),
                ),
                span(
                    104,
                    Some(102),
                    "http.client",
                    "GET /authors/2",
                    500,
                    Some("c000000000000002"),
                ),
            ],
            vec![
                log(101, 10, "info", "yoga", "query Books"),
                log(102, 150, "warning", "resolvers", "slow author"),
            ],
        ),
        doc(
            2,
            "library-api",
            "GET /authors/1",
            200,
            Some("c000000000000001"),
            vec![
                span(201, None, "http", "GET /authors/1", 200, None),
                span(202, Some(201), "sql", "SELECT author", 210, None),
            ],
            vec![log(201, 220, "error", "app.db", "no author 1")],
        ),
        doc(
            3,
            "library-api",
            "GET /authors/2",
            500,
            Some("c000000000000002"),
            vec![
                span(301, None, "http", "GET /authors/2", 500, None),
                span(302, Some(301), "sql", "SELECT author", 510, None),
            ],
            vec![log(301, 520, "info", "app.db", "author 2")],
        ),
    ]
}

#[tokio::test]
async fn a_traces_logs_come_with_its_chains_and_get_trace_says_the_chain() {
    let start = tracepanel_store_local::search::now_us() - 5_000_000;
    let dir = store("chain", &chain_docs(start));
    let server = Server::new(dir, false);
    let bff = chain_id(1);

    let (whole, _) = tool(&server, "search_logs", json!({"trace": bff})).await;
    let (under, _) = tool(
        &server,
        "search_logs",
        json!({"trace": bff, "span": chain_id(102), "only": true}),
    )
    .await;
    let (alone, _) = tool(
        &server,
        "search_logs",
        json!({"trace": bff, "chain": false}),
    )
    .await;
    let (missing, failed) = tool(&server, "search_logs", json!({"trace": chain_id(9)})).await;
    let (trace, _) = tool(&server, "get_trace", json!({"id": bff})).await;

    assert_eq!(
        whole,
        format!(
            "logs of {bff} and its chain (4 records in 3 traces):
error 1 · warning 1 · info 2 · by app: library-api 2 · library-bff 2
first error: +0.2 ms error library-api app.db: no author 1
+0.0 ms info library-bff yoga: query Books
+0.1 ms warning library-bff resolvers: slow author
+0.2 ms error library-api app.db: no author 1
+0.5 ms info library-api app.db: author 2"
        )
    );

    assert_eq!(
        under,
        format!(
            "logs of {bff} and its chain under {} (1 record in 3 traces):
warning 1 · by app: library-bff 1
+0.1 ms warning library-bff resolvers: slow author",
            chain_id(102)
        )
    );

    assert_eq!(
        alone,
        format!(
            "logs of {bff} (2 records in 1 trace):
warning 1 · info 1 · by app: library-bff 2
+0.0 ms info library-bff yoga: query Books
+0.1 ms warning library-bff resolvers: slow author"
        )
    );

    assert!(failed);
    assert_eq!(
        missing,
        format!(
            "No trace {}: find_traces lists the recent ones.",
            chain_id(9)
        )
    );

    assert!(
        trace.contains(&format!(
            "chain: 2 traces down its calls (library-api); logs → search_logs trace:{bff}
their warnings and worse (1):
  +0.2 ms error library-api app.db: no author 1"
        )),
        "{trace}"
    );
}

#[tokio::test]
async fn a_traces_calls_come_with_its_chains() {
    let start = tracepanel_store_local::search::now_us() - 5_000_000;
    let dir = store("chain-calls", &chain_docs(start));
    let server = Server::new(dir, false);
    let bff = chain_id(1);

    let (sql, _) = tool(&server, "list_calls", json!({"trace": bff})).await;
    let (http, _) = tool(
        &server,
        "list_calls",
        json!({"trace": bff, "system": "http", "chain": false}),
    )
    .await;

    assert_eq!(
        sql,
        format!(
            "sql calls of {bff} and its chain: 2 calls · 0.2 ms · 0.2 ms on the clock · slowest 0.1 ms (library-api) · by app: library-api 2
×2 in 2 traces · 0.2 ms · library-api default: SELECT author"
        )
    );

    assert_eq!(
        http,
        format!(
            "http calls of {bff}: 2 calls · 0.2 ms · 0.2 ms on the clock · slowest 0.1 ms (library-bff) · by app: library-bff 2
×2 in 1 trace · 0.2 ms · library-bff library-api: GET /authors/{{id}}"
        )
    );
}

#[tokio::test]
async fn get_profile_reads_the_chains_profiles_each_apps_apart() {
    let start = tracepanel_store_local::search::now_us() - 5_000_000;
    let mut docs = chain_docs(start);
    // The service's two traces profiled, the first with its memory; the BFF not.
    docs[1]["profile"] = quick_profile();
    let mut cpu_only = quick_profile();
    cpu_only.as_object_mut().unwrap().remove("memory");
    docs[2]["profile"] = cpu_only;
    let dir = store("chain-profiles", &docs);
    let server = Server::new(dir, false);
    let bff = chain_id(1);

    let (cpu, _) = tool(&server, "get_profile", json!({"id": bff, "top": 2})).await;
    let (memory, _) = tool(
        &server,
        "get_profile",
        json!({"id": bff, "kind": "memory", "top": 2}),
    )
    .await;
    let (alone, failed) = tool(&server, "get_profile", json!({"id": bff, "chain": false})).await;
    let (trace, _) = tool(&server, "get_trace", json!({"id": bff})).await;
    let (compared, _) = tool(
        &server,
        "compare_traces",
        json!({"before": bff, "after": bff}),
    )
    .await;

    let (api1, api2) = (chain_id(2), chain_id(3));

    assert_eq!(
        cpu,
        format!(
            "{bff}  http POST /graphql · 1 ms
this trace: no cpu profile; those of its chain follow.

chain: cpu profiles of 2 traces down its calls, each app's apart (never one profile across apps):

library-api · 2 traces added up · {api1}, {api2}
CPU profile: 0.2 ms profiled of the traces' 0.2 ms · 40 samples, one every 1 ms
time by share (as the time strip says it): Database 0.2 ms (91%) · Your code 20 µs (9%)
note: a sample every 1 ms: a function that ran for less may be missed or miscounted. Its memory was counted too, which slows the code down: these times are higher than without it.

functions by self time (your code: library calls counted to the function of yours that made them):
  24 ms  60%  sales (yours) — reports/views.py:24 · total 40 ms
  16 ms  40%  build_cards (yours) — reports/cards.py:40 · total 16 ms

functions by total time:
  40 ms  100%  sales (yours) — reports/views.py:24 · self 24 ms
  16 ms  40%  build_cards (yours) — reports/cards.py:40 · self 16 ms

hottest paths (outermost first):
  24 ms  60%  sales (reports/views.py:24)
  16 ms  40%  sales (reports/views.py:24) → build_cards (reports/cards.py:40)"
        )
    );

    assert_eq!(
        memory,
        format!(
            "{bff}  http POST /graphql · 1 ms
this trace: no memory profile; those of its chain follow.

chain: memory profiles of 1 trace down its calls, each app's apart (never one profile across apps):

library-api · http GET /authors/1 · 1 ms · 1 SQL (0.1 ms) · {api1}
memory profile: peak 6.0 MB above where it started · net +10 KB
note: the sites are where the memory was at the trace's end, not at its peak.
note: other traces ran in the process meanwhile: these numbers include what they allocated.
note: counting memory slows the code down (Python's tracemalloc, a short request several times over; Node's heap sampler less, and a full GC after the response): compare times on traces profiled without it.

allocation sites at the end (1 of 1, 4.0 MB in all, largest first; ×: allocations counted):
  4.0 MB  100%  ×10  build_cards (yours) — reports/cards.py:44"
        )
    );

    assert!(failed);
    assert!(
        alone.starts_with(&format!("Trace {bff} has no profile.")),
        "{alone}"
    );

    assert!(
        trace.contains(&format!(
            "chain: 2 traces down its calls (library-api); logs → search_logs trace:{bff}
profiled down its calls: 2 traces (library-api) → get_profile id:{bff}"
        )),
        "{trace}"
    );

    assert!(
        compared.ends_with(&format!(
            "\nnote: the profiles compared are the traces' own; those down their chain of calls → get_profile id:{bff}"
        )),
        "{compared}"
    );
}

/// A router's request (`ago` µs before now): a call to a subgraph that sends its trace, and two to a host that sends
/// none.
fn router_docs(ago: i64, n: u32) -> Vec<Value> {
    let start = tracepanel_store_local::search::now_us() - ago;
    let id = |k: u32| format!("01M4R0VTER{n:0>3}{k:0>13}");
    let call = |k: u32, url: &str, at: i64, w3c: &str| {
        json!({"id": id(k), "parent_id": id(100), "kind": "http.client", "name": format!("POST {}", &url[url.find("//").unwrap_or(0) + 2..]),
               "start": start + at, "duration": 300, "status": "ok",
               "attrs": {"url.full": url, "w3c.span_id": w3c, "http.response.status_code": 200}})
    };
    let doc = |k: u32, app: &str, parent: Option<&str>, spans: Vec<Value>| {
        let mut attrs = json!({"service.name": app, "w3c.trace_id": format!("{n:0>32}")});
        if let Some(parent) = parent {
            attrs["w3c.parent_span_id"] = json!(parent);
        }
        let mut all = vec![
            json!({"id": id(100 + k), "parent_id": null, "kind": "http", "name": "POST /graphql",
                                  "start": start, "duration": 1000, "status": "ok", "attrs": {}}),
        ];
        all.extend(spans);
        json!({"id": id(k), "kind": "http", "name": "POST /graphql", "start": start, "duration": 1000, "status": "ok",
               "attrs": attrs, "spans": all, "logs": [], "errors": [], "links": [], "issues": []})
    };
    vec![
        doc(
            0,
            "router",
            None,
            vec![
                call(1, "http://127.0.0.1:4071/graphql", 10, "d000000000000001"),
                call(
                    2,
                    "https://reviews.example.test/graphql",
                    400,
                    "d000000000000002",
                ),
                call(
                    3,
                    "https://reviews.example.test/graphql",
                    700,
                    "d000000000000003",
                ),
            ],
        ),
        doc(1, "books", Some("d000000000000001"), vec![]),
    ]
}

#[tokio::test]
async fn get_trace_says_which_calls_went_to_hosts_that_send_no_traces() {
    let earlier = router_docs(3_600_000_000, 1);
    let now = router_docs(1_000_000, 2);
    let dir = store("untraced", &[earlier.clone(), now.clone()].concat());
    let server = Server::new(dir, false);

    let (old, _) = tool(&server, "get_trace", json!({"id": earlier[0]["id"]})).await;
    let (fresh, _) = tool(&server, "get_trace", json!({"id": now[0]["id"]})).await;

    assert!(
        old.contains(
            "not traced (these hosts send no traces to Tracepanel: what ran there isn't recorded):
  reviews.example.test: 2 calls, as POST reviews.example.test/graphql"
        ),
        "{old}"
    );
    assert!(!old.contains("127.0.0.1:4071:"), "{old}");

    // Ended a moment ago: its trace may still come.
    assert!(!fresh.contains("not traced"), "{fresh}");
}

/// A tool's whole result: its text, `isError` and `structuredContent`.
async fn tool_result(server: &Server, name: &str, arguments: Value) -> Value {
    let replies = exchange(
        server,
        &[modern(
            1,
            "tools/call",
            json!({"name": name, "arguments": arguments}),
        )],
    )
    .await;
    replies[0]["result"].clone()
}

#[tokio::test]
async fn compare_and_find_give_json_too() {
    let dir = store("structured", &examples());
    // The console's links go into the JSON too: a client may show the model that, not the text.
    std::fs::write(dir.join("console.addr"), "http://127.0.0.1:8765/\n").unwrap();
    let server = Server::new(dir, false);

    let compared = tool_result(
        &server,
        "compare_traces",
        json!({"before": N_PLUS_ONE, "after": FIXED}),
    )
    .await;
    let found = tool_result(
        &server,
        "find_traces",
        json!({"query": "trace:01M4GPC3BF07PDY3T2QJEPN5YZ"}),
    )
    .await;

    let structured = &compared["structuredContent"];
    assert_eq!(
        (&structured["before"], &structured["after"]),
        (
            &json!({"id": N_PLUS_ONE, "duration_us": 27637, "sql": 151, "status": "ok", "http_status": 200,
                    "issues": 3, "console_url": format!("http://127.0.0.1:8765/#/t/{N_PLUS_ONE}?tab=issues")}),
            &json!({"id": FIXED, "duration_us": 6032, "sql": 2, "status": "ok", "http_status": 200, "issues": 0,
                    "console_url": format!("http://127.0.0.1:8765/#/t/{FIXED}?tab=tree")}),
        )
    );
    assert_eq!(
        structured["console"],
        format!("http://127.0.0.1:8765/#/t/{FIXED}?tab=tree")
    );
    assert_eq!(
        structured["issues"]["fixed"][0],
        json!({
            "fingerprint": "3e55c87ed325564b",
            "kind": "n+1",
            "title": "N+1: 50 similar queries · SELECT auth_user",
            "culprit": "blog/post_list.html (rendered from blog/views.py:28 in post_list)",
        })
    );
    assert_eq!(
        (
            structured["issues"]["fixed"].as_array().unwrap().len(),
            &structured["issues"]["new"],
            &structured["issues"]["still"]
        ),
        (3, &json!([]), &json!([]))
    );
    assert_eq!(
        structured["statements"]
            .as_array()
            .unwrap()
            .iter()
            .map(|change| (
                change["before"].as_i64().unwrap(),
                change["after"].as_i64().unwrap()
            ))
            .collect::<Vec<_>>(),
        [(50, 0), (50, 0), (50, 0), (1, 0), (0, 1), (0, 1)]
    );
    assert!(
        compared["content"][0]["text"]
            .as_str()
            .unwrap()
            .starts_with("before  01M4GPC1BHG83SW8X460V23TM0")
    );

    let mut traces = found["structuredContent"]["traces"].clone();
    traces[0]["start_us"] = json!("<start>");
    assert_eq!(
        traces,
        json!([{
            "id": ERROR, "kind": "http", "name": "GET /error/", "method": "GET", "path": "/error/",
            "route": "/error/", "status": "error", "http_status": 500, "duration_us": 29153, "sql": 1,
            "issue_kinds": ["error"], "start_us": "<start>",
            "console_url": format!("http://127.0.0.1:8765/#/t/{ERROR}"),
        }])
    );
    assert_eq!(
        found["structuredContent"]["console"],
        "http://127.0.0.1:8765/#/traces?q=trace%3A01M4GPC3BF07PDY3T2QJEPN5YZ"
    );
}

/// The store of a project with these files in its root: `<root>/.tracepanel`.
fn project(name: &str, files: &[(&str, &str)], docs: &[Value]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("tracepanel-mcp-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join(".tracepanel");
    std::fs::create_dir_all(&dir).unwrap();
    for (file, text) in files {
        std::fs::write(root.join(file), text).unwrap();
    }
    write(&dir, docs);
    dir
}

/// The fixed list's trace, as if `GET /` were fixed: the same endpoint, later.
fn fixed_root(id: &str) -> Value {
    let mut fixed = example("python-django-fixed.json");
    let later = example("python-django-n-plus-one.json")["start"]
        .as_i64()
        .unwrap()
        + 1_000_000;
    let shift = later - fixed["start"].as_i64().unwrap();
    fixed["id"] = json!(id);
    fixed["start"] = json!(later);
    fixed["name"] = json!("GET /");
    fixed["attrs"]["http.path"] = json!("/");
    fixed["attrs"]["http.route"] = json!("/");
    for span in fixed["spans"].as_array_mut().unwrap() {
        span["start"] = json!(span["start"].as_i64().unwrap() + shift);
    }
    for log in fixed["logs"].as_array_mut().unwrap() {
        log["time"] = json!(log["time"].as_i64().unwrap() + shift);
    }
    fixed
}

#[tokio::test]
async fn check_says_pass_or_fail_with_a_line_per_rule() {
    let server = Server::new(store("check-rules", &examples()), false);

    let failed = tool_result(
        &server,
        "check",
        json!({"trace": N_PLUS_ONE, "rules": {"sql_max": 10, "time_max_ms": 100}}),
    )
    .await;

    assert_eq!(
        failed["content"][0]["text"],
        format!(
            "FAIL  GET /: 2 of 4 rules broken

01M4GPC1BHG83SW8X460V23TM0  GET / → 200 · 28 ms · 151 SQL (3 ms) · view blog.views.post_list
  ok   no errors
  FAIL new issue: N+1: 50 similar queries · SELECT auth_user at blog/post_list.html (rendered from blog/views.py:28 in post_list)
  FAIL new issue: N+1: 50 similar queries · SELECT blog_category at blog/post_list.html (rendered from blog/views.py:28 in post_list)
  FAIL new issue: N+1: 50 similar queries · SELECT blog_tag at blog/post_list.html (rendered from blog/views.py:28 in post_list)
  FAIL sql 151 > 10 (rules)
  ok   time 28 ms ≤ 100 ms (rules)

rules: the ones given; no errors and no new issues unless set false

{NOT_RUNNING}"
        )
    );
    assert_eq!(failed["isError"], false);
    assert_eq!(failed["structuredContent"]["verdict"], "FAIL");
    // No console running: no links.
    assert_eq!(
        (
            &failed["structuredContent"]["console"],
            &failed["structuredContent"]["endpoints"][0]["console_url"]
        ),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(
        failed["structuredContent"]["endpoints"][0]["results"][4],
        json!({"rule": "sql_max", "status": "fail", "text": "sql 151 > 10 (rules)", "trace": N_PLUS_ONE})
    );

    assert_eq!(
        tool(&server, "check", json!({"query": "route:/error/"})).await,
        (
            "FAIL  GET /error/: 2 of 2 rules broken

01M4GPC3BF07PDY3T2QJEPN5YZ  GET /error/ → 500 · 29 ms · 1 SQL (54 µs) · view blog.views.error
  FAIL error: 500 · ZeroDivisionError: division by zero at blog/views.py:79 in error
  FAIL new issue: ZeroDivisionError: division by zero at blog/views.py:79 in error

rules: no errors, no new issues; no budgets ([budgets] in tracepanel.toml); no baseline (baseline_save keeps one)"
                .to_owned(),
            false
        )
    );
}

#[tokio::test]
async fn check_against_the_budgets_and_the_baseline() {
    let budgets = "[budgets.\"GET /\"]\nsql_max = 10\ntime_max_ms = 100\n";
    let dir = project(
        "check-baseline",
        &[("tracepanel.toml", budgets)],
        &[example("python-django-n-plus-one.json")],
    );
    let server = Server::new(dir.clone(), false);
    let file = dir.parent().unwrap().join("tracepanel.toml");

    let (saved, _) = tool(&server, "baseline_save", json!({"query": "route:/"})).await;
    let (before, _) = tool(&server, "check", json!({"query": "route:/"})).await;
    write(&dir, &[fixed_root("01M4GPC1ESW50X1ZHJJ3ZNP7V1")]);
    let after = tool_result(&server, "check", json!({"query": "route:/"})).await;

    assert_eq!(
        saved,
        format!(
            "baseline saved to {}: 1 endpoint from 1 trace
GET / · 1 call · p50 28 ms · 151 SQL · 3 issues

check compares with it: slower than 2× its p50 (and by 50 ms, profiled requests left out), more SQL than its \
most, issues it doesn't list. Save it again to move it.",
            dir.join("baseline.json").display()
        )
    );
    assert_eq!(
        before,
        format!(
            "FAIL  GET /: 1 of 6 rules broken

01M4GPC1BHG83SW8X460V23TM0  GET / → 200 · 28 ms · 151 SQL (3 ms) · view blog.views.post_list
  ok   no errors
  ok   no new issues (0 fixed, 3 still there, vs the baseline)
  FAIL sql 151 > 10 (budget GET /)
  ok   time 28 ms ≤ 100 ms (budget GET /)
  ok   time 28 ms (baseline 28 ms, +0%)
  ok   sql 151 (baseline 151, +0%)

rules: no errors, no new issues; budgets {} [budgets]; baseline {}",
            file.display(),
            dir.join("baseline.json").display()
        )
    );
    assert_eq!(
        after["content"][0]["text"],
        format!(
            "PASS  GET /: 6 rules hold

01M4GPC1ESW50X1ZHJJ3ZNP7V1  GET / → 200 · 6 ms · 2 SQL (0.4 ms) · view blog.views.post_list_fixed
  ok   no errors
  ok   no new issues (3 fixed, 0 still there, vs the baseline)
  ok   sql 2 ≤ 10 (budget GET /)
  ok   time 6 ms ≤ 100 ms (budget GET /)
  ok   time 6 ms (baseline 28 ms, -78%)
  ok   sql 2 (baseline 151, -99%)

rules: no errors, no new issues; budgets {} [budgets]; baseline {}

{NOT_RUNNING}",
            file.display(),
            dir.join("baseline.json").display()
        )
    );
    assert_eq!(after["structuredContent"]["verdict"], "PASS");
}

#[tokio::test]
async fn a_baseline_takes_each_endpoints_latest_traces() {
    // GET / before its fix, then ten times after: the baseline is the code as it is now.
    let mut docs = vec![example("python-django-n-plus-one.json")];
    docs.extend((10..20).map(|at| fixed_root(&format!("01M4GPC1ESW50X1ZHJJ3ZNP7{at}"))));
    let dir = project("baseline-latest", &[], &docs);
    let server = Server::new(dir.clone(), false);

    let (saved, _) = tool(&server, "baseline_save", json!({"query": "route:/"})).await;

    assert_eq!(
        saved,
        format!(
            "baseline saved to {}: 1 endpoint from 10 traces (each endpoint's latest 10: older ones may be of code \
that has changed since)
GET / · the latest 10 of 11 calls · p50 6 ms · 2 SQL · 0 issues

check compares with it: slower than 2× its p50 (and by 50 ms, profiled requests left out), more SQL than its \
most, issues it doesn't list. Save it again to move it.",
            dir.join("baseline.json").display()
        )
    );
}

/// Saved, then checked with nothing changed: it passes. An error the baseline has is no new issue, an endpoint whose
/// SQL varies is held to the most it made, and a profiled request (slower for it) isn't held to the time: the newest
/// one that wasn't is.
#[tokio::test]
async fn a_baseline_checked_right_after_passes() {
    // GET / four times, its SQL 2, 2, 3, then 4 in a profiled request 50 times as slow.
    let request = |id: &str, after_s: i64, sql: usize, profiled: bool| {
        let mut doc = fixed_root(id);
        let shift = after_s * 1_000_000;
        doc["start"] = json!(doc["start"].as_i64().unwrap() + shift);
        let spans = doc["spans"].as_array_mut().unwrap();
        for span in spans.iter_mut() {
            span["start"] = json!(span["start"].as_i64().unwrap() + shift);
        }
        let query = spans
            .iter()
            .find(|span| span["kind"] == "sql")
            .unwrap()
            .clone();
        for more in 2..sql {
            let mut extra = query.clone();
            extra["id"] = json!(format!("{id}-sql{more}"));
            spans.push(extra);
        }
        for log in doc["logs"].as_array_mut().unwrap() {
            log["time"] = json!(log["time"].as_i64().unwrap() + shift);
        }
        if profiled {
            doc["duration"] = json!(doc["duration"].as_i64().unwrap() * 50);
            doc["spans"][0]["duration"] = doc["duration"].clone();
            doc["profile"] = quick_profile();
        }
        doc
    };
    let profiled = "01M4GPC1ESW50X1ZHJJ3ZNP7P4";
    let docs = [
        example("python-django-error.json"),
        request("01M4GPC1ESW50X1ZHJJ3ZNP7P1", 1, 2, false),
        request("01M4GPC1ESW50X1ZHJJ3ZNP7P2", 2, 2, false),
        request("01M4GPC1ESW50X1ZHJJ3ZNP7P3", 3, 3, false),
        request(profiled, 4, 4, true),
    ];
    let dir = project("baseline-right-after", &[], &docs);
    let server = Server::new(dir.clone(), false);

    let (saved, _) = tool(&server, "baseline_save", json!({})).await;
    let checked = tool_result(&server, "check", json!({})).await;
    let baseline: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("baseline.json")).unwrap()).unwrap();

    assert_eq!(
        saved,
        format!(
            "baseline saved to {}: 2 endpoints from 5 traces
GET / · 4 calls · p50 6 ms · 2–4 SQL · 1 issue
GET /error/ · 1 call · p50 29 ms · 1 SQL · 1 issue

check compares with it: slower than 2× its p50 (and by 50 ms, profiled requests left out), more SQL than its \
most, issues it doesn't list. Save it again to move it.",
            dir.join("baseline.json").display()
        )
    );
    assert_eq!(
        baseline["endpoints"]["GET /error/"]["issues"],
        json!([{"fingerprint": baseline["endpoints"]["GET /error/"]["issues"][0]["fingerprint"], "kind": "error",
                "title": "ZeroDivisionError: division by zero", "culprit": "blog/views.py:79 in error"}])
    );
    assert_eq!(
        (
            &baseline["endpoints"]["GET /"]["sql_min"],
            &baseline["endpoints"]["GET /"]["sql_max"]
        ),
        (&json!(2), &json!(4))
    );

    assert_eq!(
        checked["content"][0]["text"],
        format!(
            "PASS  2 endpoints

{profiled}  GET / → 200 · 302 ms · 4 SQL (0.4 ms · 1 ms added up) · view blog.views.post_list_fixed
  ok   no errors
  ok   no new issues (0 fixed, 1 still there, vs the baseline)
  ok   time 6 ms (baseline 6 ms, +0%) · of 01M4GPC1ESW50X1ZHJJ3ZNP7P3, the newest not profiled: profiling slows a \
request
  ok   sql 4 (baseline 2–4)

01M4GPC3BF07PDY3T2QJEPN5YZ  GET /error/ → 500 · 29 ms · 1 SQL (54 µs) · view blog.views.error
  info error: 500 · ZeroDivisionError: division by zero at blog/views.py:79 in error · the baseline has it too
  ok   no new issues (0 fixed, 1 still there, vs the baseline)
  ok   time 29 ms (baseline 29 ms, +0%)
  ok   sql 1 (baseline 1, +0%)

rules: no errors, no new issues; no budgets ([budgets] in tracepanel.toml); baseline {}

{NOT_RUNNING}",
            dir.join("baseline.json").display()
        )
    );
    assert_eq!(checked["structuredContent"]["verdict"], "PASS");
}

#[tokio::test]
async fn check_without_budgets_or_baseline_holds_to_the_previous_trace() {
    let server = Server::new(
        store(
            "check-previous",
            &[
                example("python-django-n-plus-one.json"),
                fixed_root("01M4GPC1ESW50X1ZHJJ3ZNP7V2"),
            ],
        ),
        false,
    );

    assert_eq!(
        tool(&server, "check", json!({"query": "route:/"})).await,
        (
            "PASS  GET /: 2 rules hold

01M4GPC1ESW50X1ZHJJ3ZNP7V2  GET / → 200 · 6 ms · 2 SQL (0.4 ms) · view blog.views.post_list_fixed
  ok   no errors
  ok   no new issues (3 fixed, 0 still there, vs the previous trace 01M4GPC1BHG83SW8X460V23TM0)
  info vs the previous trace 01M4GPC1BHG83SW8X460V23TM0: time 28 ms → 6 ms (-78%), sql 151 → 2

rules: no errors, no new issues; no budgets ([budgets] in tracepanel.toml); no baseline (baseline_save keeps one)"
                .to_owned(),
            false
        )
    );
}

#[tokio::test]
async fn a_bad_budgets_file_is_said_with_its_place() {
    let dir = project(
        "check-bad",
        &[("tracepanel.toml", "[budgets.\"GET /\"]\nsql_limit = 10\n")],
        &[example("python-django-n-plus-one.json")],
    );
    let file = dir.parent().unwrap().join("tracepanel.toml");

    assert_eq!(
        tool(&Server::new(dir, false), "check", json!({})).await,
        (
            format!(
                "{} [budgets.\"GET /\"]: unknown key sql_limit; a rule takes sql_max, time_max_ms, no_new_issues, \
                 no_errors",
                file.display()
            ),
            true
        )
    );
}

/// An app on this machine that records each request it answers into the store in `dir`, as an SDK would, and hands
/// each request it got to the test.
fn app(dir: PathBuf, record: bool) -> (u16, std::sync::mpsc::Receiver<String>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut got = Vec::new();
            let mut buffer = [0; 4096];
            loop {
                let read = stream.read(&mut buffer).unwrap();
                got.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&got).to_string();
                if let Some(at) = text.find("\r\n\r\n") {
                    let length = text
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .map(str::to_owned)
                        })
                        .map_or(0, |length| length.trim().parse::<usize>().unwrap());
                    if got.len() >= at + 4 + length {
                        break;
                    }
                }
                if read == 0 {
                    break;
                }
            }
            let request = String::from_utf8_lossy(&got).to_string();
            let line: Vec<&str> = request.lines().next().unwrap().split(' ').collect();
            let (method, path) = (
                line[0].to_owned(),
                line[1].split('?').next().unwrap().to_owned(),
            );
            if record {
                let mut doc = example("python-django-n-plus-one.json");
                let now = tracepanel_store_local::search::now_us();
                let shift = now - doc["start"].as_i64().unwrap();
                doc["id"] = json!(format!("01M4GPC1BHG83SW8X460V2{:04}", port % 10000));
                doc["start"] = json!(now);
                doc["name"] = json!(format!("{method} {path}"));
                doc["attrs"]["http.method"] = json!(method);
                doc["attrs"]["http.path"] = json!(path);
                doc["attrs"]["http.route"] = json!(path);
                for span in doc["spans"].as_array_mut().unwrap() {
                    span["start"] = json!(span["start"].as_i64().unwrap() + shift);
                }
                write(&dir, &[doc]);
            }
            tell.send(request).unwrap();
            let body = "{\"posts\": 50}";
            write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    (port, told)
}

/// The request's time, which changes from run to run: `<time>`.
fn named_time(text: &str) -> String {
    let time = regex::Regex::new(r"→ 200 · [\d.]+ (µs|ms|s) ·").unwrap();
    time.replace(text, "→ 200 · <time> ·").into_owned()
}

#[tokio::test]
async fn request_returns_the_response_and_its_trace() {
    let dir = store("request", &[]);
    let (port, told) = app(dir.clone(), true);
    let server = Server::new(dir, false).with_app_url(Some(format!("http://127.0.0.1:{port}")));

    let (text, failed) = tool(
        &server,
        "request",
        json!({"path": "/?page=2", "profile": "cpu", "headers": {"Accept-Language": "de"}}),
    )
    .await;
    let got = told.recv().unwrap();

    assert!(!failed, "{text}");
    let id = format!("01M4GPC1BHG83SW8X460V2{:04}", port % 10000);
    assert_eq!(
        named_time(&text),
        format!(
            "GET http://127.0.0.1:{port}/?page=2 → 200 · <time> · 13 B · application/json
body: {{\"posts\": 50}}

trace {id}  GET / → 200 · 28 ms · 151 SQL (3 ms) · view blog.views.post_list
issues (3):
  n+1  N+1: 50 similar queries · SELECT auth_user — blog/post_list.html (rendered from blog/views.py:28 in post_list)
  n+1  N+1: 50 similar queries · SELECT blog_category — blog/post_list.html (rendered from blog/views.py:28 in post_list)
  n+1  N+1: 50 similar queries · SELECT blog_tag — blog/post_list.html (rendered from blog/views.py:28 in post_list)

get_trace id:{id} for what it did; check trace:{id} for a verdict"
        )
    );
    assert!(got.starts_with("GET /?page=2 HTTP/1.1\r\n"), "{got}");
    assert!(
        got.to_ascii_lowercase()
            .contains("\r\nx-tracepanel-profile: 1\r\n"),
        "{got}"
    );
    assert!(
        got.to_ascii_lowercase()
            .contains("\r\naccept-language: de\r\n"),
        "{got}"
    );
}

#[tokio::test]
async fn request_write_sends_a_body_and_finds_the_app_by_its_recorded_host() {
    let dir = store("request-write", &[]);
    let (port, told) = app(dir.clone(), true);
    let mut earlier = example("python-django-fixed.json");
    earlier["attrs"]["http.request.header.host"] = json!(format!("127.0.0.1:{port}"));
    write(&dir, &[earlier]);
    let server = Server::new(dir, false);

    let (text, failed) = tool(
        &server,
        "request_write",
        json!({"method": "POST", "path": "/cart", "body": {"qty": 2}}),
    )
    .await;
    let got = told.recv().unwrap();

    assert!(!failed, "{text}");
    assert!(
        named_time(&text).starts_with(&format!(
            "POST http://127.0.0.1:{port}/cart → 200 · <time> · 13 B · application/json\nbody: {{\"posts\": 50}}\n\n\
             trace 01M4GPC1BHG83SW8X460V2{:04}  POST /cart → 200",
            port % 10000
        )),
        "{text}"
    );
    assert!(
        got.to_ascii_lowercase()
            .contains("\r\ncontent-type: application/json\r\n"),
        "{got}"
    );
    assert!(got.ends_with("\r\n\r\n{\"qty\":2}"), "{got}");
}

#[tokio::test]
async fn request_says_what_it_cant_do() {
    let dir = store("request-refusals", &examples());
    let server = Server::new(dir.clone(), false);
    let closed = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let (port, _told) = app(dir.clone(), false);

    assert_eq!(
        tool(&server, "request", json!({"method": "POST", "path": "/cart"})).await,
        (
            "request sends GET and HEAD; POST changes the app's data: request_write sends it (your client asks you \
             first)"
                .to_owned(),
            true
        )
    );
    assert_eq!(
        tool(&server, "request", json!({"path": "https://example.com/"})).await,
        (
            "path is the app's path, e.g. /api/orders?page=2; not \"https://example.com/\""
                .to_owned(),
            true
        )
    );
    assert_eq!(
        tool(&server, "request", json!({"path": "/"})).await,
        (
            "Where does the app listen? No recent request recorded a Host on this machine. Start the MCP server \
             with the app's address, e.g. `tracepanel-agent mcp --app-url http://127.0.0.1:8000` (in the client's \
             MCP config), or open the app once in a browser or with curl."
                .to_owned(),
            true
        )
    );

    let down = server
        .clone()
        .with_app_url(Some(format!("http://127.0.0.1:{closed}")));
    let (text, failed) = tool(&down, "request", json!({"path": "/", "timeout_s": 2})).await;
    assert!(failed);
    assert!(
        text.starts_with(&format!("GET http://127.0.0.1:{closed}/: "))
            && text.ends_with(". Is the app running there? A different address goes in --app-url."),
        "{text}"
    );

    let untraced = server.with_app_url(Some(format!("http://127.0.0.1:{port}")));
    let (text, failed) = tool(&untraced, "request", json!({"path": "/", "timeout_s": 1})).await;
    assert_eq!(
        (named_time(&text), failed),
        (
            format!(
                "GET http://127.0.0.1:{port}/ → 200 · <time> · 13 B · application/json
body: {{\"posts\": 50}}

No trace of it came in 1 s: is the app running with Tracepanel, and is this path traced? find_traces shows what \
was recorded."
            ),
            true
        )
    );
}

/// A report's text as every run writes it: its folder's date, the store's place and the files' sizes named.
fn named_report(text: &str, dir: &Path) -> String {
    let date = regex::Regex::new(r"\d{4}-\d{2}-\d{2}-").unwrap();
    let size = regex::Regex::new(r"\(\d+\.\d MB\)").unwrap();
    let text = text.replace(&dir.display().to_string(), "<dir>");
    size.replace_all(&date.replace_all(&text, "<date>-"), "(<size>)")
        .into_owned()
}

/// A snapshot file's packed parts, unpacked: the snapshot, the stylesheet, the script.
fn unpacked(file: &str) -> (Value, String, String) {
    use std::io::Read;
    let start = file.find("id=\"tracepanel-snapshot\">").unwrap() + 25;
    let end = start + file[start..].find("</script>").unwrap();
    let parts: Value = serde_json::from_str(&file[start..end]).unwrap();
    let unpack = |key: &str| {
        let bytes = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            parts[key].as_str().unwrap(),
        )
        .unwrap();
        let mut out = String::new();
        flate2::read::GzDecoder::new(&bytes[..])
            .read_to_string(&mut out)
            .unwrap();
        out
    };
    (
        serde_json::from_str(&unpack("data")).unwrap(),
        unpack("css"),
        unpack("js"),
    )
}

#[tokio::test]
async fn report_after_an_n_plus_one_fixed() {
    let dir = store(
        "report",
        &[
            example("python-django-n-plus-one.json"),
            fixed_root("01M4GPC1ESW50X1ZHJJ3ZNP7V3"),
        ],
    );
    std::fs::write(dir.join("console.addr"), "http://127.0.0.1:8765/\n").unwrap();
    let server =
        Server::new(dir.clone(), false).with_snapshot_file(tracepanel_server::snapshot_file);

    let result = tool_result(
        &server,
        "report",
        json!({"before": N_PLUS_ONE, "after": "01M4GPC1ESW50X1ZHJJ3ZNP7V3", "title": "Fix N+1 in the post list"}),
    )
    .await;
    let text = result["content"][0]["text"].as_str().unwrap();

    // The one folder made: `<date>-<slug>`.
    let folder = std::fs::read_dir(dir.join("reports"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>()
        .pop()
        .unwrap();

    assert_eq!(
        named_report(text, &dir),
        "## Fix N+1 in the post list

GET /: 151 → 2 SQL, 28 ms → 6 ms, 3 N+1 fixed

| | Before | After | Change |
| --- | ---: | ---: | ---: |
| Time | 28 ms | 6 ms | -78% |
| SQL queries | 151 | 2 | -99% |
| SQL time | 3 ms | 0.4 ms | |
| Status | 200 | 200 | |
| Issues | 3 | 0 | 3 fixed |

### Issues

Fixed:

- N+1: 50 similar queries · SELECT auth_user — `blog/views.py:28`
- N+1: 50 similar queries · SELECT blog_category — `blog/views.py:28`
- N+1: 50 similar queries · SELECT blog_tag — `blog/views.py:28`

### Statements that changed (6)

| Before | After | Statement |
| ---: | ---: | --- |
| ×50 | ×0 | `SELECT \"auth_user\".\"id\", \"auth_user\".\"password\", \"auth_user\".\"last_login\", \"auth_user\".\"is…` |
| ×50 | ×0 | `SELECT \"blog_category\".\"id\", \"blog_category\".\"name\" FROM \"blog_category\" WHERE \"blog_categ…` |
| ×50 | ×0 | `SELECT \"blog_tag\".\"id\", \"blog_tag\".\"name\" FROM \"blog_tag\" INNER JOIN \"blog_post_tags\" ON (…` |
| ×1 | ×0 | `SELECT \"blog_post\".\"id\", \"blog_post\".\"author_id\", \"blog_post\".\"category_id\", \"blog_post\".\"…` |
| ×0 | ×1 | `SELECT \"blog_post\".\"id\", \"blog_post\".\"author_id\", \"blog_post\".\"category_id\", \"blog_post\".\"…` |
| ×0 | ×1 | `SELECT (\"blog_post_tags\".\"post_id\") AS \"_prefetch_related_val_post_id\", \"blog_tag\".\"id\", \"…` |

### Traces

- Before: `01M4GPC1BHG83SW8X460V23TM0` GET / → 200 · 28 ms · 151 SQL (3 ms) · view blog.views.post_list — [in the console](http://127.0.0.1:8765/#/t/01M4GPC1BHG83SW8X460V23TM0?tab=issues)
- After: `01M4GPC1ESW50X1ZHJJ3ZNP7V3` GET / → 200 · 6 ms · 2 SQL (0.4 ms) · view blog.views.post_list_fixed — [in the console](http://127.0.0.1:8765/#/t/01M4GPC1ESW50X1ZHJJ3ZNP7V3?tab=tree)

### Snapshots

Each trace as one HTML file: the console with the trace inside, which opens in any browser with no network. Attach them to the PR.

- After: `<dir>/reports/<date>-fix-n-plus-1-in-the-post-list/fix-n-plus-1-in-the-post-list-after.html` (<size>)
- Before: `<dir>/reports/<date>-fix-n-plus-1-in-the-post-list/fix-n-plus-1-in-the-post-list-before.html` (<size>)

Without values: no SQL parameters, local variables, email bodies or log fields (the MCP server runs without --values).

---
Show this to the user. Also in `<dir>/reports/<date>-fix-n-plus-1-in-the-post-list/report.md`."
    );

    let structured = &result["structuredContent"];
    assert_eq!(
        (
            &structured["summary"],
            &structured["before"],
            &structured["after"]
        ),
        (
            &json!("GET /: 151 → 2 SQL, 28 ms → 6 ms, 3 N+1 fixed"),
            &json!({
                "id": N_PLUS_ONE, "duration_us": 27637, "sql": 151, "status": "ok", "http_status": 200, "issues": 3,
                "console_url": "http://127.0.0.1:8765/#/t/01M4GPC1BHG83SW8X460V23TM0?tab=issues",
            }),
            &json!({
                "id": "01M4GPC1ESW50X1ZHJJ3ZNP7V3", "duration_us": 6032, "sql": 2, "status": "ok",
                "http_status": 200, "issues": 0,
                "console_url": "http://127.0.0.1:8765/#/t/01M4GPC1ESW50X1ZHJJ3ZNP7V3?tab=tree",
            }),
        )
    );
    assert_eq!(
        structured["issues"]["fixed"][0],
        json!({
            "fingerprint": "3e55c87ed325564b", "kind": "n+1", "title": "N+1: 50 similar queries · SELECT auth_user",
            "culprit": "blog/post_list.html (rendered from blog/views.py:28 in post_list)",
            "file": "blog/views.py", "line": 28,
        })
    );
    let after = folder.join("fix-n-plus-1-in-the-post-list-after.html");
    assert_eq!(
        structured["files"],
        json!({
            "folder": folder.display().to_string(),
            "report": folder.join("report.md").display().to_string(),
            "before": folder.join("fix-n-plus-1-in-the-post-list-before.html").display().to_string(),
            "after": after.display().to_string(),
        })
    );

    // report.md is the Markdown; the snapshot is the console's Share file of the trace, without values.
    assert_eq!(
        std::fs::read_to_string(folder.join("report.md")).unwrap(),
        format!("{}\n", structured["markdown"].as_str().unwrap())
    );
    let file = std::fs::read_to_string(&after).unwrap();
    let (snapshot, css, _) = unpacked(&file);
    assert!(file.contains("<title>GET / · Tracepanel snapshot</title>"));
    assert_eq!(
        (
            &snapshot["root"],
            &snapshot["values"],
            snapshot["traces"].as_object().unwrap().len()
        ),
        (&json!("01M4GPC1ESW50X1ZHJJ3ZNP7V3"), &json!(false), 1)
    );
    // Self-contained: nothing it loads comes from elsewhere.
    for loaded in ["src=\"", "href=\"", "url("] {
        for (at, _) in file.match_indices(loaded).chain(css.match_indices(loaded)) {
            let rest = if file[at..].starts_with(loaded) {
                &file[at..]
            } else {
                &css[at..]
            };
            assert!(rest[loaded.len()..].starts_with("data:"), "{}", &rest[..60]);
        }
    }
}

#[tokio::test]
async fn report_with_a_new_issue_and_no_console() {
    let dir = store(
        "report-new",
        &[
            example("python-django-n-plus-one.json"),
            fixed_root("01M4GPC1ESW50X1ZHJJ3ZNP7V4"),
        ],
    );
    let server =
        Server::new(dir.clone(), true).with_snapshot_file(tracepanel_server::snapshot_file);

    let result = tool_result(
        &server,
        "report",
        json!({"before": "01M4GPC1ESW50X1ZHJJ3ZNP7V4", "after": N_PLUS_ONE}),
    )
    .await;
    let text = result["content"][0]["text"].as_str().unwrap();
    let markdown = &text[..text.find("### Statements").unwrap()];
    let ending = &text[text.find("### Traces").unwrap()..];

    assert_eq!(
        markdown,
        "## GET /

GET /: 2 → 151 SQL, 6 ms → 28 ms, 3 N+1 new

| | Before | After | Change |
| --- | ---: | ---: | ---: |
| Time | 6 ms | 28 ms | +358% |
| SQL queries | 2 | 151 | +7450% |
| SQL time | 0.4 ms | 3 ms | |
| Status | 200 | 200 | |
| Issues | 0 | 3 | 3 new |

### Issues

New:

- N+1: 50 similar queries · SELECT auth_user — `blog/views.py:28`
- N+1: 50 similar queries · SELECT blog_category — `blog/views.py:28`
- N+1: 50 similar queries · SELECT blog_tag — `blog/views.py:28`

"
    );
    assert_eq!(
        named_report(ending, &dir),
        format!(
            "### Traces

- Before: `01M4GPC1ESW50X1ZHJJ3ZNP7V4` GET / → 200 · 6 ms · 2 SQL (0.4 ms) · view blog.views.post_list_fixed
- After: `01M4GPC1BHG83SW8X460V23TM0` GET / → 200 · 28 ms · 151 SQL (3 ms) · view blog.views.post_list

{NOT_RUNNING}

### Snapshots

Each trace as one HTML file: the console with the trace inside, which opens in any browser with no network. Attach them to the PR.

- After: `<dir>/reports/<date>-get/get-after.html` (<size>)
- Before: `<dir>/reports/<date>-get/get-before.html` (<size>)

With values (the MCP server runs with --values): SQL parameters, local variables, email bodies and log fields are in the files.

---
Show this to the user. Also in `<dir>/reports/<date>-get/report.md`."
        )
    );
    assert_eq!(
        (
            &result["structuredContent"]["summary"],
            &result["structuredContent"]["after"]["console_url"],
            result["structuredContent"]["issues"]["new"]
                .as_array()
                .unwrap()
                .len(),
        ),
        (
            &json!("GET /: 2 → 151 SQL, 6 ms → 28 ms, 3 N+1 new"),
            &Value::Null,
            3
        )
    );
    let after = result["structuredContent"]["files"]["after"]
        .as_str()
        .unwrap();
    let (snapshot, _, _) = unpacked(&std::fs::read_to_string(after).unwrap());
    assert_eq!(
        snapshot["values"], true,
        "with --values, as Share's Include values"
    );

    // A second report of the same: a folder of its own.
    let again = tool_result(
        &server,
        "report",
        json!({"before": "01M4GPC1ESW50X1ZHJJ3ZNP7V4", "after": N_PLUS_ONE}),
    )
    .await;
    let folder = again["structuredContent"]["files"]["folder"]
        .as_str()
        .unwrap();
    assert!(folder.ends_with("-get-2"), "{folder}");
}

#[tokio::test]
async fn report_says_when_it_writes_no_snapshot() {
    let server = Server::new(store("report-bare", &examples()), false);

    let (text, error) = tool(
        &server,
        "report",
        json!({"before": N_PLUS_ONE, "after": FIXED}),
    )
    .await;

    assert!(!error);
    assert!(
        text.starts_with("## GET / → GET /fixed/\n\nGET / → GET /fixed/: 151 → 2 SQL, 28 ms → 6 ms, 3 N+1 fixed\n"),
        "{text}"
    );
    assert!(
        text.ends_with(
            "### Snapshots\n\nNo snapshot files: this build of the MCP server writes no snapshot files."
        ),
        "{text}"
    );
    assert_eq!(
        tool(&server, "report", json!({"before": N_PLUS_ONE})).await,
        ("after is required".to_owned(), true)
    );
}

/// What a client that renders MCP Apps declares.
fn renders_apps() -> Value {
    json!({"extensions": {"io.modelcontextprotocol/ui": {"mimeTypes": ["text/html;profile=mcp-app"]}}})
}

/// A stateless request from a client with `capabilities`.
fn modern_from(id: i64, method: &str, params: Value, capabilities: Value) -> Value {
    let mut request = modern(id, method, params);
    request["params"]["_meta"]["io.modelcontextprotocol/clientCapabilities"] = capabilities;
    request
}

fn with_apps(server: Server) -> Server {
    server.with_apps(
        tracepanel_server::snapshot_data,
        tracepanel_server::viewer_page,
    )
}

/// The replies of a client that opens with `initialize`, declaring `capabilities`, then sends `requests`.
async fn initialized(server: &Server, capabilities: Value, requests: &[Value]) -> Vec<Value> {
    let mut messages = vec![
        json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
            "protocolVersion": "2025-11-25",
            "capabilities": capabilities,
            "clientInfo": {"name": "claude-ai", "version": "1"},
        }}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    ];
    messages.extend(requests.iter().cloned());
    exchange(server, &messages).await
}

fn get_trace_call(id: i64) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {
        "name": "get_trace", "arguments": {"id": N_PLUS_ONE},
    }})
}

#[tokio::test]
async fn without_apps_nothing_changes_for_a_client_that_renders_them() {
    let server = Server::new(store("apps-off", &examples()), false);
    let plain = initialized(
        &server,
        json!({}),
        &[
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
            get_trace_call(2),
        ],
    )
    .await;
    let replies = initialized(
        &server,
        renders_apps(),
        &[
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
            get_trace_call(2),
            json!({"jsonrpc": "2.0", "id": 3, "method": "resources/read", "params": {"uri": "ui://tracepanel/trace"}}),
            json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {
                "name": "ui_trace_snapshot", "arguments": {"id": N_PLUS_ONE},
            }}),
        ],
    )
    .await;

    assert_eq!(replies[0]["result"]["capabilities"], json!({"tools": {}}));
    assert_eq!(replies[..3], plain[..]);

    assert_eq!(
        replies[3],
        json!({"jsonrpc": "2.0", "id": 3, "error": {"code": -32601, "message": "resources/read"}})
    );
    assert_eq!(
        replies[4],
        json!({"jsonrpc": "2.0", "id": 4, "error": {"code": -32602, "message": "unknown tool: ui_trace_snapshot"}})
    );
}

#[tokio::test]
async fn with_apps_a_client_that_does_not_render_them_gets_the_same_answers() {
    let dir = store("apps-plain", &examples());
    let off = Server::new(dir.clone(), false);
    let on = with_apps(Server::new(dir, false));
    let requests = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        get_trace_call(2),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {
            "name": "compare_traces", "arguments": {"before": N_PLUS_ONE, "after": FIXED},
        }}),
    ];
    let plain = initialized(&off, json!({}), &requests).await;
    // A client that renders something else, or no MIME type the viewer is.
    let other = json!({"extensions": {"io.modelcontextprotocol/ui": {"mimeTypes": ["text/html"]}}});

    for capabilities in [json!({}), other] {
        let replies = initialized(&on, capabilities, &requests).await;

        assert_eq!(
            replies[0]["result"]["capabilities"],
            json!({
                "extensions": {"io.modelcontextprotocol/ui": {}},
                "resources": {},
                "tools": {},
            })
        );
        assert_eq!(replies[1..], plain[1..]);
    }
    let unknown = exchange(
        &on,
        &[modern(
            1,
            "tools/call",
            json!({"name": "ui_trace_snapshot", "arguments": {"id": N_PLUS_ONE}}),
        )],
    )
    .await;
    assert_eq!(
        unknown[0],
        json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32602, "message": "unknown tool: ui_trace_snapshot"}})
    );
}

#[tokio::test]
async fn with_apps_the_trace_shows_in_a_client_that_renders_them() {
    let dir = store("apps-on", &examples());
    let off = Server::new(dir.clone(), false);
    let on = with_apps(Server::new(dir.clone(), false));
    let calls = [
        ("get_trace", json!({"id": N_PLUS_ONE})),
        (
            "compare_traces",
            json!({"before": N_PLUS_ONE, "after": FIXED}),
        ),
    ];
    let mut requests = vec![modern_from(1, "tools/list", json!({}), renders_apps())];
    for (at, (name, arguments)) in calls.iter().enumerate() {
        requests.push(modern_from(
            2 + at as i64,
            "tools/call",
            json!({"name": name, "arguments": arguments}),
            renders_apps(),
        ));
    }
    let replies = exchange(&on, &requests).await;
    let plain = exchange(
        &off,
        &calls
            .iter()
            .map(|(name, arguments)| {
                modern(
                    2,
                    "tools/call",
                    json!({"name": name, "arguments": arguments}),
                )
            })
            .collect::<Vec<_>>(),
    )
    .await;

    let tools = replies[0]["result"]["tools"].as_array().unwrap();
    let mut listed: Vec<&str> = TOOLS.to_vec();
    listed.push("ui_trace_snapshot");
    assert_eq!(names(&replies[0]["result"]["tools"]), listed);
    let viewers: Vec<(&str, &Value)> = tools
        .iter()
        .filter_map(|tool| Some((tool["name"].as_str()?, tool.get("_meta")?)))
        .collect();
    assert_eq!(
        viewers,
        [
            (
                "get_trace",
                &json!({"ui": {"resourceUri": "ui://tracepanel/trace"}})
            ),
            (
                "compare_traces",
                &json!({"ui": {"resourceUri": "ui://tracepanel/trace"}})
            ),
            (
                "report",
                &json!({"ui": {"resourceUri": "ui://tracepanel/trace"}})
            ),
            ("ui_trace_snapshot", &json!({"ui": {"visibility": ["app"]}})),
        ]
    );
    // Only the app sees it: the host leaves it out of the model's tools.
    assert_eq!(
        tools.last().unwrap(),
        &json!({
            "name": "ui_trace_snapshot",
            "title": "A trace's snapshot, for the viewer",
            "description": "For Tracepanel's trace viewer only: one part of a trace's snapshot as JSON.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "The trace's id."},
                    "part": {"type": "integer", "minimum": 0, "default": 0, "description": "Which part, from 0."},
                },
                "required": ["id"],
                "additionalProperties": false,
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": false},
            "_meta": {"ui": {"visibility": ["app"]}},
        })
    );

    // The text is the same; the viewer finds the traces in structuredContent.
    let get_trace = &replies[1]["result"];
    assert_eq!(get_trace["content"], plain[0]["result"]["content"]);
    assert_eq!(get_trace["structuredContent"], json!({"id": N_PLUS_ONE}));
    assert_eq!(plain[0]["result"].get("structuredContent"), None);

    let compare = &replies[2]["result"];
    assert_eq!(compare["content"], plain[1]["result"]["content"]);
    assert_eq!(
        compare["structuredContent"],
        plain[1]["result"]["structuredContent"]
    );
    assert_eq!(
        (
            &compare["structuredContent"]["before"]["id"],
            &compare["structuredContent"]["after"]["id"]
        ),
        (&json!(N_PLUS_ONE), &json!(FIXED))
    );
}

#[tokio::test]
async fn the_viewer_and_the_snapshots_it_asks_for() {
    let dir = store("apps-viewer", &examples());
    let on = with_apps(Server::new(dir.clone(), false));
    let replies = initialized(
        &on,
        renders_apps(),
        &[
            json!({"jsonrpc": "2.0", "id": 1, "method": "resources/list"}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "resources/read", "params": {"uri": "ui://tracepanel/trace"}}),
            json!({"jsonrpc": "2.0", "id": 3, "method": "resources/read", "params": {"uri": "ui://tracepanel/other"}}),
            json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {
                "name": "ui_trace_snapshot", "arguments": {"id": N_PLUS_ONE},
            }}),
            json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {
                "name": "ui_trace_snapshot", "arguments": {"id": N_PLUS_ONE, "part": 1},
            }}),
            json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {
                "name": "ui_trace_snapshot", "arguments": {"id": "01M4GPC1BHG83SW8X460V23TM9"},
            }}),
        ],
    )
    .await;

    assert_eq!(
        replies[1],
        json!({"jsonrpc": "2.0", "id": 1, "result": {"resources": [{
            "uri": "ui://tracepanel/trace",
            "name": "trace-viewer",
            "title": "Tracepanel trace viewer",
            "description": "A trace as the console shows it: call tree, issues, SQL, logs; before and after for a compare.",
            "mimeType": "text/html;profile=mcp-app",
        }]}})
    );

    let page = tracepanel_server::viewer_page().unwrap();
    assert_eq!(
        replies[2],
        json!({"jsonrpc": "2.0", "id": 2, "result": {"contents": [{
            "uri": "ui://tracepanel/trace",
            "mimeType": "text/html;profile=mcp-app",
            "text": page,
            "_meta": {"ui": {"prefersBorder": true}},
        }]}})
    );
    assert!(page.starts_with("<!doctype html>"));

    assert_eq!(
        replies[3]["error"],
        json!({"code": -32002, "message": "no resource ui://tracepanel/other"})
    );

    // One part: the snapshot the console's Share makes, as JSON.
    let reader = tracepanel_store_local::Reader::new(&tracepanel_store_local::path_in(&dir));
    let mut snapshot = tracepanel_server::snapshot_data(
        &reader,
        N_PLUS_ONE,
        false,
        &tracepanel_store_local::no_remote,
    )
    .unwrap()
    .unwrap();
    let part = &replies[4]["result"];
    let mut sent: Value =
        serde_json::from_str(part["structuredContent"]["data"].as_str().unwrap()).unwrap();
    // Made a moment apart.
    assert!(sent["created"].as_i64().unwrap() <= snapshot["created"].as_i64().unwrap());
    sent["created"] = json!(0);
    snapshot["created"] = json!(0);
    assert_eq!(sent, snapshot);
    assert_eq!(
        part["content"],
        json!([{"type": "text", "text": format!("Part 1 of 1 of trace {N_PLUS_ONE}'s snapshot.")}])
    );
    assert_eq!(
        part["structuredContent"],
        json!({
            "id": N_PLUS_ONE,
            "part": 0,
            "parts": 1,
            "data": part["structuredContent"]["data"],
            "console": null,
        })
    );

    assert_eq!(
        replies[5]["result"],
        json!({"content": [{"type": "text", "text": "the snapshot has 1 parts, not 2"}], "isError": true})
    );
    assert_eq!(
        replies[6]["result"],
        json!({"content": [{"type": "text", "text": "trace 01M4GPC1BHG83SW8X460V23TM9 is not stored"}], "isError": true})
    );
}

#[tokio::test]
async fn annotate_leaves_a_note_on_the_trace() {
    let dir = store("annotate", &examples());
    let server = Server::new(dir.clone(), false);

    let noted = tool(
        &server,
        "annotate",
        json!({"trace": N_PLUS_ONE, "text": "N+1 removed with select_related(), commit abc123"}),
    )
    .await;
    let missing = tool(
        &server,
        "annotate",
        json!({"trace": "NOPE", "text": "lost"}),
    )
    .await;
    let long = tool(
        &server,
        "annotate",
        json!({"trace": N_PLUS_ONE, "text": "x".repeat(501)}),
    )
    .await;
    let mut notes = tracepanel_store_local::Reader::new(&tracepanel_store_local::path_in(&dir))
        .related(N_PLUS_ONE)
        .unwrap()["notes"]
        .clone();
    notes[0]["time"] = json!("<time>");
    notes[0]["session_id"] = json!("<session>");

    assert_eq!(
        noted,
        (
            "Noted on 01M4GPC1BHG83SW8X460V23TM0  GET / → 200 · 28 ms · 151 SQL (3 ms) · view blog.views.post_list:
  N+1 removed with select_related(), commit abc123
The console and the panel show it on the trace."
                .to_owned(),
            false
        )
    );
    assert_eq!(
        missing,
        (
            "No trace NOPE: find_traces lists the recent ones.".to_owned(),
            true
        )
    );
    assert_eq!(
        long,
        (
            "text is a short note: at most 500 characters, not 501".to_owned(),
            true
        )
    );
    assert_eq!(
        notes,
        json!([{
            "id": 1, "time": "<time>", "source": "annotate",
            "text": "N+1 removed with select_related(), commit abc123", "session_id": "<session>", "client": "",
        }])
    );
}

/// A session as the console reads it, its times and id named.
fn named_session(mut session: Value) -> Value {
    for key in ["id", "started", "last_seen"] {
        session[key] = json!(format!("<{key}>"));
    }
    for call in session["calls"].as_array_mut().into_iter().flatten() {
        call["time"] = json!("<time>");
        call["duration"] = json!("<duration>");
    }
    session
}

#[tokio::test]
async fn each_call_is_recorded_in_the_session_of_its_connection() {
    let dir = store(
        "session",
        &[
            example("python-django-n-plus-one.json"),
            fixed_root("01M4GPC1ESW50X1ZHJJ3ZNP7V3"),
        ],
    );
    let server = Server::new(dir.clone(), false);
    let call = |id: i64, name: &str, arguments: Value| json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": arguments}});
    let replies = exchange(
        &server,
        &[
            json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "claude-code", "version": "2.1.3"},
            }}),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            call(1, "get_trace", json!({"id": N_PLUS_ONE})),
            call(
                2,
                "check",
                json!({"trace": N_PLUS_ONE, "rules": {"sql_max": 10, "no_new_issues": false}}),
            ),
            call(
                3,
                "compare_traces",
                json!({"before": N_PLUS_ONE, "after": "01M4GPC1ESW50X1ZHJJ3ZNP7V3"}),
            ),
            call(
                4,
                "annotate",
                json!({"trace": "01M4GPC1ESW50X1ZHJJ3ZNP7V3", "text": "select_related() added"}),
            ),
            call(5, "get_trace", json!({"id": "01M4GPC1BHG83SW8X460V2ZZZZ"})),
            call(
                6,
                "find_traces",
                json!({"query": "route:/", "headers": {"X-Secret": "s3cret"}}),
            ),
        ],
    )
    .await;
    // Another connection: a session of its own.
    tool(&server, "list_issues", json!({})).await;
    let reader = tracepanel_store_local::Reader::new(&tracepanel_store_local::path_in(&dir));
    let sessions = reader.agent_sessions(10).unwrap();
    let first = sessions
        .iter()
        .find(|session| session["client"] == "claude-code")
        .unwrap();
    let mut session = reader
        .agent_session(first["id"].as_str().unwrap())
        .unwrap()
        .unwrap();
    let traces = session.as_object_mut().unwrap().remove("traces").unwrap();

    assert_eq!(replies.len(), 7);
    assert_eq!(sessions.len(), 2);
    let project = dir.file_name().unwrap().to_str().unwrap();
    assert_eq!(
        named_session(session),
        json!({
            "id": "<id>", "client": "claude-code", "client_version": "2.1.3", "transport": "stdio",
            "project": project, "started": "<started>", "last_seen": "<last_seen>",
            "counts": {
                "calls": 6, "requests": 0, "checks_passed": 0, "checks_failed": 1, "reports": 0, "notes": 1,
                "refused": 1,
            },
            "calls": [
                {
                    "id": 1, "time": "<time>", "duration": "<duration>", "tool": "get_trace",
                    "args": {"id": N_PLUS_ONE}, "ok": true, "verdict": null,
                    "summary": "GET / → 200 · 28 ms · 151 SQL (3 ms) · view blog.views.post_list", "detail": {},
                    "traces": [N_PLUS_ONE],
                },
                {
                    "id": 2, "time": "<time>", "duration": "<duration>", "tool": "check",
                    "args": {"trace": N_PLUS_ONE, "rules": {"sql_max": 10, "no_new_issues": false}}, "ok": true,
                    "verdict": "FAIL",
                    "summary": "sql 151 > 10 (rules)",
                    "detail": {"endpoints": [{
                        "endpoint": "GET /", "verdict": "FAIL", "traces": [N_PLUS_ONE], "console_url": null,
                        "results": [
                            {"rule": "no_errors", "status": "ok", "text": "no errors", "trace": null},
                            {"rule": "sql_max", "status": "fail", "text": "sql 151 > 10 (rules)", "trace": N_PLUS_ONE},
                        ],
                    }]},
                    "traces": [N_PLUS_ONE],
                },
                {
                    "id": 3, "time": "<time>", "duration": "<duration>", "tool": "compare_traces",
                    "args": {"before": N_PLUS_ONE, "after": "01M4GPC1ESW50X1ZHJJ3ZNP7V3"}, "ok": true,
                    "verdict": null, "summary": "151 → 2 SQL, 28 ms → 6 ms, 3 fixed",
                    "detail": {
                        "before": {
                            "id": N_PLUS_ONE, "duration_us": 27_637, "sql": 151, "status": "ok", "http_status": 200,
                            "issues": 3, "console_url": null,
                        },
                        "after": {
                            "id": "01M4GPC1ESW50X1ZHJJ3ZNP7V3", "duration_us": 6_032, "sql": 2, "status": "ok",
                            "http_status": 200, "issues": 0, "console_url": null,
                        },
                        "issues": {"fixed": 3, "new": 0, "still": 0},
                    },
                    "traces": [N_PLUS_ONE, "01M4GPC1ESW50X1ZHJJ3ZNP7V3"],
                },
                {
                    "id": 4, "time": "<time>", "duration": "<duration>", "tool": "annotate",
                    "args": {"trace": "01M4GPC1ESW50X1ZHJJ3ZNP7V3", "text": "select_related() added"}, "ok": true,
                    "verdict": null, "summary": "select_related() added", "detail": {},
                    "traces": ["01M4GPC1ESW50X1ZHJJ3ZNP7V3"],
                },
                {
                    "id": 5, "time": "<time>", "duration": "<duration>", "tool": "get_trace",
                    "args": {"id": "01M4GPC1BHG83SW8X460V2ZZZZ"}, "ok": false, "verdict": null,
                    "summary": "No trace 01M4GPC1BHG83SW8X460V2ZZZZ: find_traces lists the recent ones.",
                    "detail": {}, "traces": [],
                },
                {
                    "id": 6, "time": "<time>", "duration": "<duration>", "tool": "find_traces",
                    "args": {"query": "route:/", "headers": ["X-Secret"]}, "ok": true, "verdict": null,
                    "summary": "2 traces", "detail": {}, "traces": [],
                },
            ],
        })
    );
    let mut stored: Vec<&String> = traces.as_object().unwrap().keys().collect();
    stored.sort();
    assert_eq!(
        stored,
        ["01M4GPC1BHG83SW8X460V23TM0", "01M4GPC1ESW50X1ZHJJ3ZNP7V3"]
    );
    // Read, not made: no trace here is the agent's own.
    assert_eq!(traces[N_PLUS_ONE]["agent"], false);
}

#[tokio::test]
async fn a_report_notes_its_summary_on_the_after_trace() {
    let dir = store(
        "report-note",
        &[
            example("python-django-n-plus-one.json"),
            fixed_root("01M4GPC1ESW50X1ZHJJ3ZNP7V3"),
        ],
    );
    let server =
        Server::new(dir.clone(), false).with_snapshot_file(tracepanel_server::snapshot_file);

    tool_result(
        &server,
        "report",
        json!({"before": N_PLUS_ONE, "after": "01M4GPC1ESW50X1ZHJJ3ZNP7V3", "title": "Fix N+1 in the post list"}),
    )
    .await;
    let reader = tracepanel_store_local::Reader::new(&tracepanel_store_local::path_in(&dir));
    let mut notes = reader.related("01M4GPC1ESW50X1ZHJJ3ZNP7V3").unwrap()["notes"].clone();
    notes[0]["time"] = json!("<time>");
    notes[0]["session_id"] = json!("<session>");
    let session = reader.agent_sessions(1).unwrap()[0]["id"].clone();
    let mut call = reader
        .agent_session(session.as_str().unwrap())
        .unwrap()
        .unwrap()["calls"][0]
        .take();
    call["time"] = json!("<time>");
    call["duration"] = json!("<duration>");
    let folder = std::fs::read_dir(dir.join("reports"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .file_name()
        .into_string()
        .unwrap();

    assert_eq!(
        notes,
        json!([{
            "id": 1, "time": "<time>", "source": "report",
            "text": "Fix N+1 in the post list: GET /: 151 → 2 SQL, 28 ms → 6 ms, 3 N+1 fixed",
            "session_id": "<session>", "client": "",
        }])
    );
    assert_eq!(reader.related(N_PLUS_ONE).unwrap().get("notes"), None);

    assert_eq!(
        call,
        json!({
            "id": 1, "time": "<time>", "duration": "<duration>", "tool": "report",
            "args": {"before": N_PLUS_ONE, "after": "01M4GPC1ESW50X1ZHJJ3ZNP7V3", "title": "Fix N+1 in the post list"},
            "ok": true, "verdict": null, "summary": "GET /: 151 → 2 SQL, 28 ms → 6 ms, 3 N+1 fixed",
            "detail": {
                "title": "Fix N+1 in the post list", "endpoint": "GET /",
                "before": {
                    "id": N_PLUS_ONE, "duration_us": 27_637, "sql": 151, "status": "ok", "http_status": 200,
                    "issues": 3, "console_url": null,
                },
                "after": {
                    "id": "01M4GPC1ESW50X1ZHJJ3ZNP7V3", "duration_us": 6_032, "sql": 2, "status": "ok",
                    "http_status": 200, "issues": 0, "console_url": null,
                },
                "issues": {"fixed": 3, "new": 0, "still": 0},
                "files": {
                    "report": format!("reports/{folder}/report.md"),
                    "before": format!("reports/{folder}/fix-n-plus-1-in-the-post-list-before.html"),
                    "after": format!("reports/{folder}/fix-n-plus-1-in-the-post-list-after.html"),
                },
            },
            "traces": [N_PLUS_ONE, "01M4GPC1ESW50X1ZHJJ3ZNP7V3"],
        })
    );
}

#[tokio::test]
async fn a_request_the_agent_made_is_its_own() {
    let dir = store("request-made", &[]);
    let (port, _told) = app(dir.clone(), true);
    let server =
        Server::new(dir.clone(), false).with_app_url(Some(format!("http://127.0.0.1:{port}")));

    let (text, failed) = tool(
        &server,
        "request",
        json!({"path": "/?page=2", "headers": {"Authorization": "Bearer secret"}, "body": "x"}),
    )
    .await;
    let reader = tracepanel_store_local::Reader::new(&tracepanel_store_local::path_in(&dir));
    let made = reader.search_traces("by:agent", 10, None).unwrap().items;
    let session = reader.agent_sessions(1).unwrap()[0]["id"].clone();
    let call = reader
        .agent_session(session.as_str().unwrap())
        .unwrap()
        .unwrap()["calls"][0]
        .clone();

    assert!(!failed, "{text}");
    let id = format!("01M4GPC1BHG83SW8X460V2{:04}", port % 10000);
    assert_eq!(made.len(), 1);
    assert_eq!(made[0]["id"], json!(id));
    assert_eq!(made[0]["agent"], true);
    // No values: the query, the headers' values and the body stay out.
    assert_eq!(
        call["args"],
        json!({"path": "/?…", "headers": ["Authorization"], "body": "…"})
    );
    assert_eq!(
        call["summary"],
        "GET / → 200 · 28 ms · 151 SQL (3 ms) · view blog.views.post_list · 3 issues"
    );
    assert_eq!(call["detail"], json!({"method": "GET", "status": 200}));
    assert_eq!(call["traces"], json!([id]));
}

/// A project's store, as `<project>/.tracepanel` in a folder of the test's own: its agent's project is `project`.
fn project_store(base: &Path, project: &str, docs: &[Value]) -> PathBuf {
    let dir = base.join(project).join(".tracepanel");
    std::fs::create_dir_all(&dir).unwrap();
    write(&dir, docs);
    dir
}

/// Says in the registry that an agent serves `dir`'s console at `console`, answering with `token`.
fn register(registry: &Path, name: &str, dir: &Path, console: &str, token: &str) {
    std::fs::create_dir_all(registry).unwrap();
    std::fs::write(
        registry.join(format!("{name}.json")),
        json!({"pid": 1, "dir": dir, "console": console, "token": token}).to_string(),
    )
    .unwrap();
}

/// Per-repo mode: the BFF's project and the API's each have a store and an agent. The MCP server in the BFF's
/// project follows the chain into the API's store as the console does: asked through the registry, with the token, no
/// agent of its own needed; a neighbour gone is marked stopped in the registry and said where its store served the
/// chain's calls (by this MCP server and the next), one that doesn't answer is said and slows one answer only.
// Two threads: the snapshots below ask the neighbour, served on this runtime, from the test's own thread.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_chain_goes_on_into_another_projects_store_through_its_agent() {
    let base =
        std::env::temp_dir().join(format!("tracepanel-mcp-{}-neighbours", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let registry = base.join("cache").join("agents");
    // SAFETY: no other test of this binary reads the registry: their servers ask no neighbours.
    unsafe { std::env::set_var("TRACEPANEL_CACHE_DIR", base.join("cache")) };
    let token = tracepanel_server::neighbors::token();
    tracepanel_server::identify(token.clone(), "http://127.0.0.1:1/".to_owned());

    let start = tracepanel_store_local::search::now_us() - 5_000_000;
    let mut docs = chain_docs(start);
    docs[1]["spans"][1]["attrs"]["db.params"] = json!(["secret-author"]);
    docs[1]["profile"] = quick_profile();
    let bff = project_store(&base, "library-bff", &docs[..1]);
    let api = project_store(&base, "library-api", &docs[1..]);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let console = format!("http://{}/", listener.local_addr().unwrap());
    let agent = tracepanel_server::router(
        tracepanel_store_local::Reader::new(&tracepanel_store_local::path_in(&api)),
        tracepanel_protocol::Activity::default(),
    );
    tokio::spawn(axum::serve(listener, agent).into_future());
    register(&registry, "api", &api, &console, &token);
    let neighbours = std::sync::Arc::new(tracepanel_server::neighbors::Asking::except_store(&bff));
    let server = Server::new(bff.clone(), false).with_neighbours(neighbours);
    let id = chain_id(1);
    let (api1, api2) = (chain_id(2), chain_id(3));

    let (trace, _) = tool(&server, "get_trace", json!({"id": id})).await;
    let (logs, _) = tool(&server, "search_logs", json!({"trace": id})).await;
    let (calls, _) = tool(&server, "list_calls", json!({"trace": id})).await;
    let (profile, _) = tool(&server, "get_profile", json!({"id": id, "top": 1})).await;
    let (compared, _) = tool(
        &server,
        "compare_traces",
        json!({"before": id, "after": id}),
    )
    .await;
    let alone = Server::new(bff.clone(), false);
    let (unfollowed, _) = tool(&alone, "list_calls", json!({"trace": id})).await;
    let reader = tracepanel_store_local::Reader::new(&tracepanel_store_local::path_in(&bff));
    let asking = tracepanel_server::neighbors::Asking::except_store(&bff);
    let remote = |calls: tracepanel_store_local::Calls| {
        tracepanel_store_local::Neighbours::served(&asking, &reader, calls)
    };
    let shared = tracepanel_server::snapshot_data(&reader, &id, false, &remote)
        .unwrap()
        .unwrap();
    let kept = tracepanel_server::snapshot_data(&reader, &id, true, &remote)
        .unwrap()
        .unwrap();

    assert!(
        trace.contains(&format!(
            "chain: 2 traces down its calls (library-api); logs → search_logs trace:{id}
in project library-api, from its agent: 2 traces
  {api1}  http GET /authors/1 · 1 ms · 1 SQL (0.1 ms) → {console}#/t/{api1}
  {api2}  http GET /authors/2 · 1 ms · 1 SQL (0.1 ms) → {console}#/t/{api2}
profiled down its calls: 1 trace (library-api) → get_profile id:{id}
their warnings and worse (1):
  +0.2 ms error library-api app.db: no author 1"
        )),
        "{trace}"
    );
    assert!(!trace.contains("not traced"), "{trace}");
    assert!(!trace.contains("didn't answer"), "{trace}");

    assert!(
        profile.contains(&format!(
            "library-api · http GET /authors/1 · 1 ms · 1 SQL (0.1 ms) · {api1} · in its project's console: {console}#/t/{api1}?tab=profile\nCPU profile:"
        )),
        "{profile}"
    );
    assert!(
        compared.contains(&format!(
            "those down their chain of calls → get_profile id:{id}"
        )),
        "{compared}"
    );

    assert_eq!(
        logs,
        format!(
            "logs of {id} and its chain (4 records in 3 traces):
error 1 · warning 1 · info 2 · by app: library-api 2 · library-bff 2
first error: +0.2 ms error library-api app.db: no author 1
+0.0 ms info library-bff yoga: query Books
+0.1 ms warning library-bff resolvers: slow author
+0.2 ms error library-api app.db: no author 1
+0.5 ms info library-api app.db: author 2"
        )
    );

    assert_eq!(
        calls,
        format!(
            "sql calls of {id} and its chain: 2 calls · 0.2 ms · 0.2 ms on the clock · slowest 0.1 ms (library-api) · by app: library-api 2
×2 in 2 traces · 0.2 ms · library-api default: SELECT author"
        )
    );
    assert_eq!(unfollowed, format!("sql calls of {id}: none"));

    // Values as the MCP server's own rule says, for the other project's traces too.
    assert!(!shared.to_string().contains("secret-author"));
    assert!(kept.to_string().contains("secret-author"));
    assert_eq!(shared["traces"][&api1]["id"], api1.as_str());

    // A neighbour gone (its port closed, its entry left) is marked stopped, and so is one whose process is gone though
    // its port answers (another program has it by now: here the API's agent); the one whose store served the calls
    // (the API's) is said, the other not. One that takes the connection and says nothing is said, and left out of the
    // next answer without waiting again.
    let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let gone_console = format!("http://{}/", gone.local_addr().unwrap());
    drop(gone);
    let hung = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let hung_console = format!("http://{}/", hung.local_addr().unwrap());
    std::fs::remove_file(registry.join("api.json")).unwrap();
    register(
        &registry,
        "gone",
        &base.join("orders").join(".tracepanel"),
        &gone_console,
        &token,
    );
    register(
        &registry,
        "hung",
        &base.join("billing").join(".tracepanel"),
        &hung_console,
        &token,
    );
    let mut exited = std::process::Command::new("true").spawn().unwrap();
    exited.wait().unwrap();
    std::fs::write(
        registry.join("reused.json"),
        json!({"pid": exited.id(), "dir": api, "console": console, "token": token}).to_string(),
    )
    .unwrap();
    let neighbours = std::sync::Arc::new(tracepanel_server::neighbors::Asking::except_store(&bff));
    let server = Server::new(bff.clone(), false).with_neighbours(neighbours);

    let asked = std::time::Instant::now();
    let (first, _) = tool(&server, "get_trace", json!({"id": id})).await;
    let first_took = asked.elapsed();
    let asked = std::time::Instant::now();
    let (second, _) = tool(&server, "search_logs", json!({"trace": id})).await;
    let second_took = asked.elapsed();

    let note = format!(
        "note: the agent of library-api ({console}) didn't answer: it has stopped, and its traces down the chain are \
         left out until it runs again
note: the agent of billing ({hung_console}) didn't answer in time: its traces down the chain are left out"
    );
    assert!(first.ends_with(&format!("\n{note}")), "{first}");
    // An agent that didn't answer may have them: the calls aren't said untraced.
    assert!(!first.contains("not traced"), "{first}");
    assert!(!first.contains(&api1), "{first}");
    assert!(
        first_took < std::time::Duration::from_secs(2),
        "{first_took:?}"
    );
    assert_eq!(
        second,
        format!(
            "logs of {id} (2 records in 1 trace):
warning 1 · info 1 · by app: library-bff 2
+0.0 ms info library-bff yoga: query Books
+0.1 ms warning library-bff resolvers: slow author
{note}"
        )
    );
    assert!(
        second_took < std::time::Duration::from_millis(300),
        "{second_took:?}"
    );
    let stopped_at = |name: &str| {
        let entry: Value =
            serde_json::from_str(&std::fs::read_to_string(registry.join(name)).unwrap()).unwrap();
        entry["stopped_at"].is_u64()
    };
    assert_eq!(
        (
            stopped_at("gone.json"),
            stopped_at("reused.json"),
            stopped_at("hung.json")
        ),
        (true, true, false)
    );

    // The next MCP server finds the API's agent stopped in the registry, and says so again.
    drop(hung);
    std::fs::remove_file(registry.join("hung.json")).unwrap();
    let next = Server::new(bff.clone(), false).with_neighbours(std::sync::Arc::new(
        tracepanel_server::neighbors::Asking::except_store(&bff),
    ));
    let (again, _) = tool(&next, "get_trace", json!({"id": id})).await;

    assert!(
        again.ends_with(&format!(
            "\nnote: the agent of library-api ({console}) didn't answer: it has stopped, and its traces down the chain \
             are left out until it runs again"
        )),
        "{again}"
    );
    assert!(!again.contains("not traced"), "{again}");

    // The API's agent registered again: its stopped entry goes, the chain is whole, and the agent gone that served
    // none of it says nothing.
    register(&registry, "api", &api, &console, &token);
    let whole = Server::new(bff.clone(), false).with_neighbours(std::sync::Arc::new(
        tracepanel_server::neighbors::Asking::except_store(&bff),
    ));
    let (resolved, _) = tool(&whole, "get_trace", json!({"id": id})).await;

    assert!(
        resolved.contains("chain: 2 traces down its calls (library-api)"),
        "{resolved}"
    );
    assert!(!resolved.contains("note:"), "{resolved}");
    assert!(!registry.join("reused.json").exists());
    assert!(stopped_at("gone.json"));
    let _ = std::fs::remove_dir_all(&base);
}

/// `/mcp` served as the console serves it, on a free port of this machine: its URL.
async fn over_http(server: &Server, token: Option<&str>) -> String {
    let router = tracepanel_mcp::http::router(server.clone(), token.map(str::to_owned));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = router.into_make_service_with_connect_info::<std::net::SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}/mcp")
}

/// What came back over HTTP: the status, the headers and the body.
struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    /// The JSON-RPC messages in an SSE stream's `data:` lines, or the JSON body, as the server wrote them.
    fn messages(&self) -> Vec<String> {
        if self.header("content-type") == Some("application/json") {
            return vec![self.body.clone()];
        }
        self.body
            .lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .filter(|data| data.starts_with('{'))
            .map(str::to_owned)
            .collect()
    }
}

/// A POST of `message` to `url` with `headers`, as a Streamable HTTP client sends it.
async fn post(url: &str, message: &Value, headers: &[(&str, &str)]) -> Answer {
    let (url, body) = (url.to_owned(), message.to_string());
    let mut sent: Vec<(String, String)> = vec![
        ("content-type".into(), "application/json".into()),
        (
            "accept".into(),
            "application/json, text/event-stream".into(),
        ),
    ];
    sent.extend(
        headers
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into())),
    );
    tokio::task::spawn_blocking(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .proxy(None)
            .build()
            .into();
        let mut request = ureq::http::Request::builder().method("POST").uri(&url);
        for (name, value) in &sent {
            request = request.header(name, value);
        }
        let mut response = agent.run(request.body(body).unwrap()).unwrap();
        Answer {
            status: response.status().as_u16(),
            headers: response
                .headers()
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_str().unwrap().to_owned()))
                .collect(),
            body: response.body_mut().read_to_string().unwrap(),
        }
    })
    .await
    .unwrap()
}

/// The headers a client of the stateless era sends with `message`.
fn modern_headers(message: &Value) -> Vec<(&'static str, String)> {
    let method = message["method"].as_str().unwrap().to_owned();
    let mut headers = vec![
        ("mcp-protocol-version", "2026-07-28".to_owned()),
        ("mcp-method", method.clone()),
    ];
    if method == "tools/call" {
        headers.push((
            "mcp-name",
            message["params"]["name"].as_str().unwrap().to_owned(),
        ));
    }
    headers
}

/// The reply to one stateless request over HTTP, as the server wrote it.
async fn modern_over_http(url: &str, message: &Value) -> String {
    let headers = modern_headers(message);
    let headers: Vec<(&str, &str)> = headers
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let answer = post(url, message, &headers).await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    let mut messages = answer.messages();
    assert_eq!(messages.len(), 1, "{}", answer.body);
    messages.remove(0)
}

/// The same calls of both eras over stdio and over HTTP: the same replies, to the byte.
#[tokio::test]
async fn over_http_the_same_answers_as_over_stdio() {
    let dir = store("http-same", &examples());
    // Links to a console, as when the agent serves one: the same in both.
    std::fs::write(dir.join("console.addr"), "http://127.0.0.1:8765/\n").unwrap();
    let call = |id, name: &str, arguments: Value| {
        modern(
            id,
            "tools/call",
            json!({"name": name, "arguments": arguments}),
        )
    };
    let requests = [
        modern(1, "server/discover", json!({})),
        modern(2, "tools/list", json!({})),
        call(3, "find_traces", json!({})),
        call(4, "get_trace", json!({"id": N_PLUS_ONE, "focus": "sql"})),
        call(
            5,
            "compare_traces",
            json!({"before": N_PLUS_ONE, "after": FIXED}),
        ),
        call(6, "list_issues", json!({})),
        call(7, "check", json!({"trace": ERROR})),
        call(8, "get_trace", json!({"id": "nope"})),
        call(9, "drop_tables", json!({})),
    ];

    let mut sql = Vec::new();
    for values in [false, true] {
        let server =
            Server::new(dir.clone(), values).with_snapshot_file(tracepanel_server::snapshot_file);
        let url = over_http(
            &Server::new(dir.clone(), false).with_snapshot_file(tracepanel_server::snapshot_file),
            None,
        )
        .await;
        let url = if values {
            format!("{url}?values=1")
        } else {
            url
        };
        for request in &requests {
            let stdio = exchange_lines(&server, std::slice::from_ref(request))
                .await
                .remove(0);
            let http = modern_over_http(&url, request).await;
            assert_eq!(
                named_ago(&http),
                named_ago(&stdio),
                "{request} values={values}"
            );
            if request["id"] == 4 {
                sql.push(http);
            }
        }
    }
    assert_ne!(sql[0], sql[1], "?values=1 shows the SQL parameters");

    // The earlier era: initialize, a session, then its requests.
    let server = Server::new(dir.clone(), false);
    let url = over_http(&server, None).await;
    let initialize = json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18",
        "capabilities": {},
        "clientInfo": {"name": "claude-code", "version": "2.1"},
    }});
    let later = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
            "name": "get_trace", "arguments": {"id": N_PLUS_ONE},
        }}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "ping"}),
    ];
    let mut messages = vec![
        initialize.clone(),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    ];
    messages.extend(later.iter().cloned());
    let stdio = exchange_lines(&server, &messages).await;

    let opened = post(&url, &initialize, &[]).await;
    assert_eq!(opened.status, 200, "{}", opened.body);
    let session = opened
        .header("mcp-session-id")
        .expect("a session")
        .to_owned();
    let with_session = [
        ("mcp-session-id", session.as_str()),
        ("mcp-protocol-version", "2025-06-18"),
    ];
    let mut http = opened.messages();
    let initialized = post(&url, &messages[1], &with_session).await;
    assert_eq!(initialized.status, 202, "{}", initialized.body);
    for request in &later {
        http.extend(post(&url, request, &with_session).await.messages());
    }
    assert_eq!(http.len(), 4);
    for (http, stdio) in http.iter().zip(&stdio) {
        assert_eq!(named_ago(http), named_ago(stdio));
    }
    let tools: Value = serde_json::from_str(&http[1]).unwrap();
    assert_eq!(names(&tools["result"]["tools"]), TOOLS);
    let request_write = &tools["result"]["tools"].as_array().unwrap()[11];
    assert_eq!(
        (
            &request_write["name"],
            &request_write["annotations"]["destructiveHint"]
        ),
        (&json!("request_write"), &json!(true))
    );
}

#[tokio::test]
async fn over_http_apps_when_the_url_asks() {
    let dir = store("http-apps", &examples());
    let url = over_http(&with_apps(Server::new(dir.clone(), false)), None).await;
    let list = modern_from(1, "tools/list", json!({}), renders_apps());

    let plain = modern_over_http(&url, &list).await;
    let apps = modern_over_http(&format!("{url}?apps=1"), &list).await;

    let stdio_plain = exchange_lines(
        &Server::new(dir.clone(), false),
        std::slice::from_ref(&list),
    )
    .await;
    let stdio_apps = exchange_lines(
        &with_apps(Server::new(dir, false)),
        std::slice::from_ref(&list),
    )
    .await;
    assert_eq!(plain, stdio_plain[0]);
    assert_eq!(apps, stdio_apps[0]);
    assert_ne!(plain, apps);
}

#[tokio::test]
async fn over_http_other_sites_and_hosts_are_refused() {
    let url = over_http(&Server::new(store("http-origin", &[]), false), None).await;
    let list = modern(1, "tools/list", json!({}));
    let headers = modern_headers(&list);
    let mut headers: Vec<(&str, &str)> = headers
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();

    headers.push(("origin", "https://evil.example"));
    let page = post(&url, &list, &headers).await;
    assert_eq!(
        (page.status, page.body.as_str()),
        (
            403,
            "Forbidden: /mcp takes no calls from other sites' pages (Origin)"
        )
    );

    // A local page, as the MCP Inspector's.
    headers.pop();
    headers.push(("origin", "http://localhost:6274"));
    assert_eq!(post(&url, &list, &headers).await.status, 200);

    // DNS rebinding: a site's name pointed at this machine.
    headers.pop();
    headers.push(("host", "evil.example"));
    let rebound = post(&url, &list, &headers).await;
    assert_eq!(
        (rebound.status, rebound.body.as_str()),
        (
            403,
            "Forbidden: /mcp answers a Host of this machine: localhost, an IP address or a .internal name"
        )
    );

    headers.pop();
    let unknown = post(&format!("{url}?value=1"), &list, &headers).await;
    assert_eq!(
        (unknown.status, unknown.body.as_str()),
        (400, "unknown option value: /mcp takes values and apps")
    );
}

/// A call from another machine (10.0.0.5), with `authorization` if any.
async fn from_elsewhere(
    server: &Server,
    token: Option<&str>,
    authorization: Option<&str>,
) -> (u16, Option<String>, String) {
    use tower::ServiceExt;
    let router = tracepanel_mcp::http::router(server.clone(), token.map(str::to_owned));
    let list = modern(1, "tools/list", json!({}));
    let mut request = axum::http::Request::post("/mcp")
        .header("host", "dev.example:8765")
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream");
    for (name, value) in modern_headers(&list) {
        request = request.header(name, value);
    }
    if let Some(authorization) = authorization {
        request = request.header("authorization", authorization);
    }
    let mut request = request
        .body(axum::body::Body::from(list.to_string()))
        .unwrap();
    let peer: std::net::SocketAddr = "10.0.0.5:50000".parse().unwrap();
    request
        .extensions_mut()
        .insert(axum::extract::ConnectInfo(peer));
    let response = router.oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let challenge = response
        .headers()
        .get("www-authenticate")
        .map(|value| value.to_str().unwrap().to_owned());
    let body = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (status, challenge, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn over_http_other_machines_only_with_the_opt_in_and_its_token() {
    let server = Server::new(store("http-remote", &[]), false);

    assert_eq!(
        from_elsewhere(&server, None, None).await,
        (
            403,
            None,
            "Forbidden: /mcp answers this machine only; TRACEPANEL_MCP_REMOTE=1 on the agent opens it to others, \
             with a token"
                .to_owned()
        )
    );
    assert_eq!(
        from_elsewhere(&server, None, Some("Bearer guess")).await.0,
        403
    );

    let token = Some("0123456789abcdef0123456789abcdef");
    assert_eq!(
        from_elsewhere(&server, token, None).await,
        (
            401,
            Some("Bearer".to_owned()),
            "Unauthorized: from another machine, /mcp takes the agent's token, agent.token in the store \
             (Authorization: Bearer)"
                .to_owned()
        )
    );
    assert_eq!(
        from_elsewhere(&server, token, Some("Bearer guess")).await.0,
        401
    );

    let (status, _, body) = from_elsewhere(
        &server,
        token,
        Some("Bearer 0123456789abcdef0123456789abcdef"),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"find_traces\""), "{body}");
}
