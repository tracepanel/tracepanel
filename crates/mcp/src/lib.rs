//! The MCP server: what the project's traces say, for an AI coding agent (Claude Code, Cursor, Codex…), over stdio
//! (`tracepanel-agent mcp`) and over Streamable HTTP at `/mcp` on the console's port (`http`). It reads the store
//! directly; `request` calls the app on this machine, `baseline_save` writes a baseline next to the store for `check`,
//! and `report` writes its snapshot files next to it.
//!
//! The protocol is rmcp's, the official SDK: both its eras (stateless requests naming their version in `_meta`, and
//! the earlier `initialize` handshake), discovery, caching hints. What is tracepanel's: the tools (`tools`) and how
//! their answers read (`compact`), and with `--apps`, the trace viewer a chat host shows (`apps`).

mod apps;
pub mod budgets;
pub mod check;
mod compact;
pub mod http;
mod links;
mod profile;
mod report;
mod request;
mod session;
mod shares;
mod split;
mod tools;
mod waits;

pub use apps::{SnapshotData, ViewerPage};
pub use request::app_url;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ListResourcesResult, ListToolsResult, PaginatedRequestParams, ReadResourceRequestMethod,
    ReadResourceRequestParams, ReadResourceResponse, ReadResourceResult, ServerCapabilities,
    ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncWrite};
use tracepanel_store_local::{Calls, Chain, Neighbours, Reader, Remote, ServedCalls};

const INSTRUCTIONS: &str = "Tracepanel records what the app does on each request, task and command: SQL, errors, \
    logs, timings; and finds issues in it (N+1 and duplicate queries, slow queries, long transactions, exceptions) \
    with where in the code and how to fix them. To check a change: find_traces or wait_for_trace for the request, \
    get_trace for what it did, fix, make the request again, compare_traces. To find what is slow or uses memory in \
    code: make the request with an `X-Tracepanel-Profile: 1` header (`memory` for its memory too), wait_for_trace, \
    get_profile (the trace's profile, then those of the services its calls reached), fix, profile it again, \
    compare_traces. request makes a GET to the app on this machine and returns the trace it left (profile: cpu or \
    memory profiles it); request_write sends POST, PUT, PATCH or DELETE, after the user agrees. check gives a \
    verdict, PASS or FAIL with a line per rule: the project's budgets ([budgets] in tracepanel.toml), the baseline \
    baseline_save keeps (save it before a change), else no errors and no new issues since the endpoint's previous \
    trace; check after each fix. Once a change is verified, call report with the traces before and after and show \
    its Markdown to the user (for the PR or the chat): what changed, where in the code, console links and snapshot \
    files to attach. annotate leaves a short note on a trace for the user (what changed and why); the user sees \
    each call of this session in the console's Agent page. Answers end with a console link to what they name. \
    Answers and snapshots leave out SQL parameters and variables' values unless the server was started with \
    --values (over HTTP, its URL with ?values=1).";

pub struct Server {
    reader: Reader,
    store: PathBuf,
    dir: PathBuf,
    /// Whether answers show values (SQL parameters, local variables).
    values: bool,
    /// How often `wait_for_trace` looks.
    poll: Duration,
    /// Where the app listens (`--app-url`), for `request`; else the store's newest request says.
    app_url: Option<String>,
    /// Writes a snapshot as one HTML file, as the console's Share does, for `report`.
    snapshot_file: Option<SnapshotFile>,
    /// MCP Apps (`--apps`): the trace viewer, for clients that render it.
    apps: Option<apps::Apps>,
    /// The agents of the other projects on this machine, asked as the console asks them: a chain of calls goes on
    /// into their stores.
    neighbours: Option<Arc<dyn Neighbours>>,
}

/// A trace shared as one HTML file, as the console's Share makes it:
/// `tracepanel_server::snapshot_file`, given by the binary (the console's UI is the server's): the store, the trace,
/// with values, the query plans, the other projects' traces down its calls. None when the trace isn't stored.
pub type SnapshotFile =
    fn(&Reader, &str, bool, Option<&Value>, Remote) -> Result<Option<String>, String>;

impl Server {
    /// The server for the store in `dir` (`.tracepanel`).
    pub fn new(dir: PathBuf, values: bool) -> Self {
        let store = tracepanel_store_local::path_in(&dir);
        Self {
            reader: Reader::new(&store),
            store,
            dir,
            values,
            poll: Duration::from_millis(200),
            app_url: None,
            snapshot_file: None,
            apps: None,
            neighbours: None,
        }
    }

    /// The other projects' agents on this machine (`tracepanel_server::neighbors::Asking`, given by the binary): the
    /// traces down a chain of calls that their stores hold come into the answers, as in the console.
    pub fn with_neighbours(mut self, neighbours: Arc<dyn Neighbours>) -> Self {
        self.neighbours = Some(neighbours);
        self
    }

    /// Other projects' traces for the calls of a trace no trace here answered, or of another project's trace: their
    /// agents asked.
    pub(crate) fn served(&self, calls: Calls) -> ServedCalls {
        match &self.neighbours {
            Some(neighbours) => neighbours.served(&self.reader, calls),
            None => Ok(Vec::new()),
        }
    }

    /// A trace's chain of calls (the trace alone without `whole`), into the other projects' stores too.
    pub(crate) fn chain(
        &self,
        id: &str,
        whole: bool,
    ) -> Result<Option<Chain>, tracepanel_store_local::Error> {
        self.reader.chain(id, whole, &|calls| self.served(calls))
    }

    /// The other projects' agents asked since `since` that didn't answer in time: (project, console).
    pub(crate) fn silent_since(&self, since: std::time::Instant) -> Vec<(String, String)> {
        self.neighbours
            .as_ref()
            .map(|neighbours| neighbours.silent_since(since))
            .unwrap_or_default()
    }

    /// MCP Apps on (`--apps`): `get_trace`, `compare_traces` and `report` show the trace in the chat of a client that
    /// renders them, with the viewer `viewer` and the snapshots `snapshot` makes.
    pub fn with_apps(mut self, snapshot: SnapshotData, viewer: ViewerPage) -> Self {
        self.apps = Some(apps::Apps::new(snapshot, viewer));
        self
    }

    /// How `report` writes its snapshot files.
    pub fn with_snapshot_file(mut self, write: SnapshotFile) -> Self {
        self.snapshot_file = Some(write);
        self
    }

    /// The app's address, for `request`: checked by `app_url` first.
    pub fn with_app_url(mut self, url: Option<String>) -> Self {
        self.app_url = url;
        self
    }

    /// The console of the agent serving this store, if one does: answers end with a link a person can open.
    fn console(&self) -> links::Console {
        let url = std::fs::read_to_string(self.dir.join("console.addr")).unwrap_or_default();
        let url = url.trim();
        links::Console((!url.is_empty()).then(|| url.to_owned()))
    }

    /// Answers on `input` and `output` (stdin and stdout) until the client goes away.
    pub async fn serve(
        self,
        input: impl AsyncRead + Send + Unpin + 'static,
        output: impl AsyncWrite + Send + Unpin + 'static,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let running = Handler::new(Arc::new(self), "stdio")
            .serve((input, output))
            .await?;
        running.waiting().await?;
        Ok(())
    }
}

impl Clone for Server {
    fn clone(&self) -> Self {
        let mut server =
            Self::new(self.dir.clone(), self.values).with_app_url(self.app_url.clone());
        server.snapshot_file = self.snapshot_file;
        server.apps = self.apps.clone();
        server.neighbours = self.neighbours.clone();
        server
    }
}

/// The server, shared with the threads its reads run on; one per connection, with its session and its transport
/// (`stdio`, `http`).
struct Handler(Arc<Server>, Arc<session::Slot>, &'static str);

impl Handler {
    fn new(server: Arc<Server>, transport: &'static str) -> Self {
        Self(server, Arc::default(), transport)
    }
}

impl ServerHandler for Handler {
    fn get_info(&self) -> ServerConfig {
        let capabilities = if self.0.apps.is_some() {
            ServerCapabilities::builder()
                .enable_extensions_with(apps::capability())
                .enable_resources()
                .enable_tools()
                .build()
        } else {
            ServerCapabilities::builder().enable_tools().build()
        };
        ServerConfig::new(capabilities)
            .with_server_info(
                Implementation::new("tracepanel", env!("CARGO_PKG_VERSION"))
                    .with_title("Tracepanel"),
            )
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let mut tools = tools::list();
        if self.apps(&context).is_some() {
            tools = apps::tools(tools);
        }
        let tools: Vec<Tool> = serde_json::from_value(tools)
            .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let server = self.0.clone();
        let name = request.name.to_string();
        let args = Value::Object(request.arguments.unwrap_or_default());
        let apps = self.apps(&context).is_some();
        let client = context
            .client_info()
            .map(|info| (info.name, info.version))
            .unwrap_or_default();
        let stateless = context.peer.peer_info().is_none();
        let (slot, transport) = (self.1.clone(), self.2);
        // SQLite reads (and wait_for_trace's waiting) block: off the async runtime.
        let answer = tokio::task::spawn_blocking(move || {
            let started = (tracepanel_store_local::search::now_us(), Instant::now());
            // The session's id first: annotate's note names it.
            let session = server.store.exists().then(|| {
                session::session_of(&server, &slot, client, transport, stateless, started.0)
            });
            let answer = match (&server.apps, name.as_str()) {
                (Some(on), apps::SNAPSHOT_TOOL) if apps => {
                    Some(apps::snapshot_part(&server, on, &args))
                }
                _ => tools::call(
                    &server,
                    &name,
                    &args,
                    session.as_ref().map(|s| s.id.as_str()),
                ),
            };
            // What the agent did, for the console: the viewer's own calls are no step of it.
            if let (Some(session), Some(answer)) = (&session, &answer)
                && name != apps::SNAPSHOT_TOOL
            {
                let took = started.1.elapsed().as_micros() as i64;
                session::record(&server, session, &name, &args, answer, (started.0, took));
            }
            let answer = match answer {
                Some(Ok(answer)) if apps => Some(Ok(apps::shown(&name, &args, answer))),
                answer => answer,
            };
            answer.ok_or(name)
        })
        .await
        .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
        match answer {
            Ok(Ok(answer)) => {
                let mut result = CallToolResult::success(vec![ContentBlock::text(answer.text)]);
                result.structured_content = answer.structured;
                Ok(result.into())
            }
            Ok(Err(tools::Refusal(text))) => {
                Ok(CallToolResult::error(vec![ContentBlock::text(text)]).into())
            }
            Err(name) => Err(ErrorData::invalid_params(
                format!("unknown tool: {name}"),
                None,
            )),
        }
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        if self.0.apps.is_none() {
            return Ok(ListResourcesResult::default());
        }
        let listed = serde_json::json!({"resources": [apps::resource()]});
        serde_json::from_value(listed)
            .map_err(|error| ErrorData::internal_error(error.to_string(), None))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let Some(on) = self.0.apps.as_ref() else {
            return Err(ErrorData::method_not_found::<ReadResourceRequestMethod>());
        };
        if request.uri != apps::VIEWER {
            return Err(ErrorData::resource_not_found(
                format!("no resource {}", request.uri),
                None,
            ));
        }
        let read = apps::read(on).map_err(|error| ErrorData::internal_error(error, None))?;
        let read: ReadResourceResult = serde_json::from_value(read)
            .map_err(|error| ErrorData::internal_error(error.to_string(), None))?;
        Ok(read.into())
    }
}

impl Handler {
    /// MCP Apps, when the server runs with them and the client of this request renders them.
    fn apps(&self, context: &RequestContext<RoleServer>) -> Option<&apps::Apps> {
        let apps = self.0.apps.as_ref()?;
        apps::rendered(context.client_capabilities().as_ref()).then_some(apps)
    }
}
