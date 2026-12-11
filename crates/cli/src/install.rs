//! `tracepanel-agent mcp install` and `mcp uninstall`: the MCP server set up in a project for the coding agents it
//! uses, in each one's project config (`.mcp.json` for Claude Code and VS Code, `.cursor/mcp.json`,
//! `.codex/config.toml`), and a short block of instructions in `AGENTS.md` (and `CLAUDE.md`, when there is one: Claude
//! Code reads `AGENTS.md` only without it). Other servers, keys, comments and the text around the block stay as they
//! were; a second run changes nothing; a `tracepanel` server that runs something else stays unless `--force`.

use crate::{jsonc, project};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The server's name in every config.
const NAME: &str = "tracepanel";
const START: &str = "<!-- tracepanel:start -->";
const END: &str = "<!-- tracepanel:end -->";
/// VS Code's config before its Copilot read the project's `.mcp.json`: the Local harness's, which goes in February
/// 2027. An install for VS Code takes the server it wrote there out, so the two don't both run it.
const VSCODE_LEGACY: &str = ".vscode/mcp.json";

/// The instructions for the coding agent, between the markers.
const INSTRUCTIONS: &str = "## Tracepanel

This app records each request, task and command with Tracepanel: its SQL,
calls, errors, logs and timings, with issues such as N+1 queries found in
them. The `tracepanel` MCP server reads these traces. Use its tools when:

- an endpoint or task is slow, or runs many SQL queries (N+1);
- a request fails or a task errors, and you need where and why;
- you changed code a request runs, to check what it does now.

The loop:

1. Before a change, `baseline_save`: each endpoint's time, SQL and issues.
2. Reproduce: `request` (GET; `request_write` for POST and the like, which
   asks you first) calls the running app and returns the trace it left.
3. `get_trace`: the issues, their place in the code and the suggested fix.
4. Fix the code.
5. `request` again, then `check`: PASS or FAIL, a line per rule (the budgets
   in `tracepanel.toml`, the baseline, no errors, no new issues).
6. `compare_traces` before and after: time, SQL, issues fixed or new.
7. Once it passes, `report` with the traces before and after, and show its
   Markdown to the user: what changed at runtime, where in the code, console
   links, and snapshot files in `.tracepanel/reports/` to attach to the PR.
   Put it in the PR description when you open one.
8. `annotate` a trace with a short note on what you changed and why: the
   user sees it on the trace, and each call in the console's Agent page.

Budgets go in `tracepanel.toml`, e.g. `[budgets.\"GET /api/*\"]` with
`sql_max = 10` and `time_max_ms = 200`; CI runs `tracepanel-agent check`.
For CPU time, call `request` with `profile: cpu` (`memory` for memory too),
then read it with `get_profile`.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Client {
    Claude,
    Cursor,
    Vscode,
    Codex,
}

const ALL: [Client; 4] = [
    Client::Claude,
    Client::Cursor,
    Client::Vscode,
    Client::Codex,
];

impl Client {
    fn name(self) -> &'static str {
        match self {
            Client::Claude => "Claude Code",
            Client::Cursor => "Cursor",
            Client::Vscode => "VS Code",
            Client::Codex => "Codex",
        }
    }

    /// Its project config, from the project's directory.
    fn file(self) -> &'static str {
        match self {
            Client::Claude | Client::Vscode => ".mcp.json",
            Client::Cursor => ".cursor/mcp.json",
            Client::Codex => ".codex/config.toml",
        }
    }

    /// The files that say a project uses it.
    fn signs(self) -> &'static [&'static str] {
        match self {
            Client::Claude => &[".claude", ".mcp.json", "CLAUDE.md"],
            Client::Cursor => &[".cursor"],
            Client::Vscode => &[".vscode"],
            Client::Codex => &[".codex", "AGENTS.md"],
        }
    }
}

/// `--client`: `claude`, `cursor`, `vscode`, `codex` or `all`, several with commas.
pub fn parse_clients(value: &str) -> Result<Vec<Client>, String> {
    let mut clients = Vec::new();
    for name in value.split(',').map(str::trim) {
        let found: &[Client] = match name {
            "claude" => &[Client::Claude],
            "cursor" => &[Client::Cursor],
            "vscode" => &[Client::Vscode],
            "codex" => &[Client::Codex],
            "all" => &ALL,
            _ => {
                return Err(format!(
                    "--client takes claude, cursor, vscode, codex or all, not {name}"
                ));
            }
        };
        for client in found {
            if !clients.contains(client) {
                clients.push(*client);
            }
        }
    }
    Ok(clients)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub uninstall: bool,
    /// `--client`; else the clients whose files the project has.
    pub clients: Option<Vec<Client>>,
    /// `--command`: what the configs run, split into words.
    pub command: Option<Vec<String>>,
    pub force: bool,
    pub instructions: bool,
    /// `--dir`, `--values` and `--apps`, passed on to `mcp` when the configs run the agent itself.
    pub dir: Option<PathBuf>,
    pub values: bool,
    pub apps: bool,
    /// `--invoked-as`: how install was run, for the hints it prints (an SDK's CLI passes its own command).
    pub invoked_as: Option<String>,
    /// `--http`: the configs name the console's `/mcp` URL instead of a command.
    pub http: bool,
}

/// What a config runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    pub command: String,
    pub args: Vec<String>,
}

impl Server {
    fn line(&self) -> String {
        std::iter::once(&self.command)
            .chain(&self.args)
            .map(|word| quote(word))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn quote(word: &str) -> String {
    if !word.is_empty() && !word.contains(|c: char| c.is_whitespace() || "'\"".contains(c)) {
        word.into()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// A command line split into words as a shell would: quotes group, a backslash escapes outside single quotes.
pub fn split_command(line: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => words.extend(word.take()),
            '\'' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => word.push(c),
                        None => return Err("--command has a ' that doesn't close".into()),
                    }
                }
            }
            '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => word.extend(chars.next()),
                        Some(c) => word.push(c),
                        None => return Err("--command has a \" that doesn't close".into()),
                    }
                }
            }
            '\\' => word.get_or_insert_default().extend(chars.next()),
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    if words.is_empty() {
        return Err("--command needs a command".into());
    }
    Ok(words)
}

/// What a config's `tracepanel` server is: a command a client runs (stdio), or a URL it calls (Streamable HTTP).
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Stdio(Server),
    /// The URL; `typed`: with `"type": "http"`, which Claude Code and VS Code need (without, Claude Code reads it as
    /// stdio) and Cursor's remote servers go without.
    Http {
        url: String,
        typed: bool,
    },
}

impl From<Server> for Entry {
    fn from(server: Server) -> Self {
        Entry::Stdio(server)
    }
}

impl Entry {
    /// What it runs or where it is, for the output.
    fn line(&self) -> String {
        match self {
            Entry::Stdio(server) => format!("`{}`", server.line()),
            Entry::Http { url, .. } => url.clone(),
        }
    }

    /// The same server: the same command, or the same URL however it is written.
    fn same(&self, other: &Entry) -> bool {
        match (self, other) {
            (Entry::Http { url, .. }, Entry::Http { url: other, .. }) => url == other,
            _ => self == other,
        }
    }

    /// As `client` writes it.
    fn for_client(&self, client: Client) -> Entry {
        match self {
            Entry::Http { url, .. } => Entry::Http {
                url: url.clone(),
                typed: matches!(client, Client::Claude | Client::Vscode),
            },
            stdio => stdio.clone(),
        }
    }
}

/// `--http`: the URL of `/mcp` on the console the store's agent serves (its `console.addr`), with `--values` and
/// `--apps` as its options. An error when no agent serves one.
fn http_url(options: &Options, root: &Path) -> Result<String, String> {
    let dir = root.join(options.dir.as_deref().unwrap_or(Path::new(".tracepanel")));
    let file = dir.join("console.addr");
    let console = std::fs::read_to_string(&file).unwrap_or_default();
    let console = console.trim();
    if console.is_empty() {
        return Err(format!(
            "no console runs for {}: start the app (the agent it starts serves one) or \
             `tracepanel-agent --serve 127.0.0.1:8765`, then run this again",
            dir.display()
        ));
    }
    // An agent serving every address (0.0.0.0): a client here calls it on this machine's.
    let console = console
        .replace("://0.0.0.0:", "://127.0.0.1:")
        .replace("://[::]:", "://127.0.0.1:");
    let mut url = format!("{}/mcp", console.trim_end_matches('/'));
    let query: Vec<&str> = [(options.values, "values=1"), (options.apps, "apps=1")]
        .into_iter()
        .filter_map(|(on, option)| on.then_some(option))
        .collect();
    if !query.is_empty() {
        url = format!("{url}?{}", query.join("&"));
    }
    Ok(url)
}

/// The server to write, how its command was chosen, and the other projects found beside the one it is for.
fn server(
    options: &Options,
    root: &Path,
    exe: &Path,
    programs: &project::Programs,
) -> (Server, String, Vec<String>) {
    let mut also = Vec::new();
    let (words, why) = if let Some(words) = &options.command {
        (Some(words.clone()), "as given".into())
    } else {
        let found = project::find(root);
        match found.split_first() {
            None => (None, String::new()),
            Some((first, rest)) => {
                let agent = if programs.which("tracepanel-agent").is_some() {
                    "tracepanel-agent".to_owned()
                } else {
                    exe.display().to_string()
                };
                also = rest
                    .iter()
                    .map(|found| project::also(found, programs, &agent))
                    .collect();
                let choice = project::choose(first, programs);
                (choice.command, choice.why)
            }
        }
    };
    let mut flags = Vec::new();
    if let Some(dir) = &options.dir {
        flags.extend(["--dir".to_owned(), dir.display().to_string()]);
    }
    if options.values {
        flags.push("--values".into());
    }
    if options.apps {
        flags.push("--apps".into());
    }
    if let Some(words) = words {
        let server = Server {
            command: words[0].clone(),
            args: words[1..].iter().cloned().chain(flags).collect(),
        };
        return (server, why, also);
    }
    let args = std::iter::once("mcp".to_owned()).chain(flags).collect();
    let agent = if programs.which("tracepanel-agent").is_some() {
        Server {
            command: "tracepanel-agent".into(),
            args,
        }
    } else {
        Server {
            command: exe.display().to_string(),
            args,
        }
    };
    let how = if agent.command == "tracepanel-agent" {
        "tracepanel-agent is on PATH"
    } else {
        "tracepanel-agent isn't on PATH: the full path to this one"
    };
    let why = if why.is_empty() {
        format!("no Python, JavaScript or Go project with Tracepanel here; {how}")
    } else {
        format!("{why}; {how}")
    };
    (agent, why, also)
}

/// What setting up a config came to.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// The new text, with the server added.
    Added(String),
    /// The new text, with the other `tracepanel` server replaced (`--force`).
    Replaced(String),
    Same,
    /// A `tracepanel` server that runs something else: what it runs.
    Differs(String),
}

/// What removing came to.
#[derive(Debug, PartialEq)]
pub enum Removal {
    Absent,
    /// The new text.
    Removed(String),
    /// Nothing else was left: the file goes.
    Emptied,
}

fn json_entry(entry: &Entry, unit: &str, depth: usize) -> String {
    let text = |text: &str| serde_json::Value::from(text).to_string();
    let fields = match entry {
        Entry::Stdio(server) => vec![
            ("type", text("stdio")),
            ("command", text(&server.command)),
            ("args", json_args(server)),
        ],
        Entry::Http { url, typed: true } => vec![("type", text("http")), ("url", text(url))],
        Entry::Http { url, typed: false } => vec![("url", text(url))],
    };
    jsonc::object_text(&fields, unit, depth)
}

/// The args on one line, as `["run", "tracepanel", "mcp"]` (TOML writes arrays of strings the same way).
fn json_args(server: &Server) -> String {
    let args: Vec<String> = server
        .args
        .iter()
        .map(|arg| serde_json::Value::from(arg.as_str()).to_string())
        .collect();
    format!("[{}]", args.join(", "))
}

/// What a config's server runs, or where it is.
fn runs(value: &serde_json::Value) -> Option<Entry> {
    if let Some(url) = value.get("url").and_then(serde_json::Value::as_str)
        && value.get("command").is_none()
    {
        let typed = value.get("type").is_some();
        return Some(Entry::Http {
            url: url.to_owned(),
            typed,
        });
    }
    let command = value.get("command")?.as_str()?.to_owned();
    let args = match value.get("args") {
        None => Vec::new(),
        Some(args) => args
            .as_array()?
            .iter()
            .map(|arg| arg.as_str().map(str::to_owned))
            .collect::<Option<_>>()?,
    };
    Some(Entry::Stdio(Server { command, args }))
}

fn differs(existing: &serde_json::Value, entry: &Entry) -> String {
    let existing = match runs(existing) {
        Some(Entry::Stdio(runs)) => format!("runs `{}`", runs.line()),
        Some(Entry::Http { url, .. }) => format!("is at {url}"),
        None => "is something else".into(),
    };
    format!("its \"{NAME}\" {existing}, not {}", entry.line())
}

/// The server set up in a JSON config (Claude Code's, Cursor's, VS Code's) whose servers are under `key`.
pub fn json_install(
    text: Option<&str>,
    key: &str,
    server: &Entry,
    force: bool,
) -> Result<Outcome, String> {
    let Some(text) = text.filter(|text| !text.trim().is_empty()) else {
        let servers = jsonc::object_text(&[(NAME, json_entry(server, "  ", 2))], "  ", 1);
        return Ok(Outcome::Added(
            jsonc::object_text(&[(key, servers)], "  ", 0) + "\n",
        ));
    };
    let root = jsonc::parse(text)?;
    if root.members().is_none() {
        return Err("not a JSON object".into());
    }
    let unit = jsonc::indent_unit(text, &root);
    let Some(servers) = root.get(key) else {
        let servers = jsonc::object_text(&[(NAME, json_entry(server, &unit, 2))], &unit, 1);
        return Ok(Outcome::Added(jsonc::insert(
            text, &root, 0, key, &servers, &unit,
        )));
    };
    if servers.value.members().is_none() {
        return Err(format!("\"{key}\" isn't an object"));
    }
    let Some(existing) = servers.value.get(NAME) else {
        let entry = json_entry(server, &unit, 2);
        return Ok(Outcome::Added(jsonc::insert(
            text,
            &servers.value,
            1,
            NAME,
            &entry,
            &unit,
        )));
    };
    let value = existing.value.to_value();
    if runs(&value).is_some_and(|runs| runs.same(server)) {
        Ok(Outcome::Same)
    } else if force {
        Ok(Outcome::Replaced(jsonc::replace(
            text,
            existing,
            &json_entry(server, &unit, 2),
        )))
    } else {
        Ok(Outcome::Differs(differs(&value, server)))
    }
}

/// The `tracepanel` server removed from a JSON config.
pub fn json_uninstall(text: &str, key: &str) -> Result<Removal, String> {
    if text.trim().is_empty() {
        return Ok(Removal::Absent);
    }
    let root = jsonc::parse(text)?;
    let Some(servers) = root.get(key) else {
        return Ok(Removal::Absent);
    };
    let Some(index) = servers
        .value
        .members()
        .and_then(|members| members.iter().position(|member| member.key == NAME))
    else {
        return Ok(Removal::Absent);
    };
    let text = jsonc::remove(text, &servers.value, index);
    let left = jsonc::parse(&text)?.to_value();
    let empty = serde_json::json!({ key: {} });
    if left == empty {
        Ok(Removal::Emptied)
    } else {
        Ok(Removal::Removed(text))
    }
}

fn toml_error(text: &str, error: &toml_edit::TomlError) -> String {
    let at = error.span().map_or(0, |span| span.start);
    let before = &text[..at.min(text.len())];
    let line = before.matches('\n').count() + 1;
    let column = before.len() - before.rfind('\n').map_or(0, |at| at + 1) + 1;
    format!(
        "not valid TOML at line {line}, column {column}: {}",
        error.message().trim()
    )
}

fn toml_entry(entry: &Entry) -> toml_edit::Table {
    let mut table = toml_edit::Table::new();
    match entry {
        Entry::Stdio(server) => {
            table.insert("command", toml_edit::value(server.command.as_str()));
            let args: toml_edit::Array = server.args.iter().map(String::as_str).collect();
            table.insert("args", toml_edit::value(args));
        }
        Entry::Http { url, .. } => {
            table.insert("url", toml_edit::value(url.as_str()));
        }
    }
    table
}

/// The server set up in Codex's `config.toml`, under `[mcp_servers.tracepanel]`.
pub fn toml_install(text: Option<&str>, server: &Entry, force: bool) -> Result<Outcome, String> {
    let text = text.unwrap_or("");
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|error| toml_error(text, &error))?;
    if !doc.contains_key("mcp_servers") {
        let mut servers = toml_edit::Table::new();
        servers.set_implicit(true);
        doc.insert("mcp_servers", toml_edit::Item::Table(servers));
    }
    let item = &mut doc["mcp_servers"];
    let inline = item.is_inline_table();
    let servers = item
        .as_table_like_mut()
        .ok_or("mcp_servers isn't a table")?;
    let replace = match servers.get(NAME) {
        None => false,
        Some(existing) => {
            let existing = existing
                .as_table_like()
                .ok_or("mcp_servers.tracepanel isn't a table")?;
            let value = serde_json::json!({
                "command": existing.get("command").and_then(toml_edit::Item::as_str),
                "args": existing.get("args").and_then(toml_edit::Item::as_array).map(|args| {
                    args.iter().map(|arg| arg.as_str()).collect::<Vec<_>>()
                }),
                "url": existing.get("url").and_then(toml_edit::Item::as_str),
            });
            let value = match value {
                serde_json::Value::Object(mut map) => {
                    map.retain(|_, value| !value.is_null());
                    serde_json::Value::Object(map)
                }
                value => value,
            };
            if runs(&value).is_some_and(|runs| runs.same(server)) {
                return Ok(Outcome::Same);
            }
            if !force {
                return Ok(Outcome::Differs(differs(&value, server)));
            }
            true
        }
    };
    let entry = toml_entry(server);
    if inline {
        servers.insert(
            NAME,
            toml_edit::Item::Value(toml_edit::Value::InlineTable(entry.into_inline_table())),
        );
    } else {
        servers.insert(NAME, toml_edit::Item::Table(entry));
    }
    let mut text = doc.to_string();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(if replace {
        Outcome::Replaced(text)
    } else {
        Outcome::Added(text)
    })
}

/// The `[mcp_servers.tracepanel]` server removed from Codex's `config.toml`.
pub fn toml_uninstall(text: &str) -> Result<Removal, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|error| toml_error(text, &error))?;
    let Some(servers) = doc
        .get_mut("mcp_servers")
        .and_then(toml_edit::Item::as_table_like_mut)
    else {
        return Ok(Removal::Absent);
    };
    if servers.remove(NAME).is_none() {
        return Ok(Removal::Absent);
    }
    if servers.is_empty() {
        doc.remove("mcp_servers");
    }
    let text = doc.to_string();
    Ok(if text.trim().is_empty() {
        Removal::Emptied
    } else {
        Removal::Removed(text)
    })
}

/// The instructions block with its markers.
fn block() -> String {
    format!("{START}\n{INSTRUCTIONS}\n{END}")
}

/// Where the block is: from its start marker to past its end marker; none, or an error for a marker alone.
fn find_block(text: &str) -> Result<Option<(usize, usize)>, String> {
    match (text.find(START), text.find(END)) {
        (None, None) => Ok(None),
        (Some(start), Some(end)) if start < end => Ok(Some((start, end + END.len()))),
        _ => Err(format!(
            "has {START} and {END} out of order or one alone; fix them by hand"
        )),
    }
}

/// The instructions block added at the end of a Markdown file, or updated where it is.
pub fn block_install(text: Option<&str>) -> Result<Outcome, String> {
    let block = block();
    let Some(text) = text.filter(|text| !text.trim().is_empty()) else {
        return Ok(Outcome::Added(block + "\n"));
    };
    match find_block(text)? {
        Some((start, end)) if text[start..end] == block => Ok(Outcome::Same),
        Some((start, end)) => Ok(Outcome::Replaced(format!(
            "{}{block}{}",
            &text[..start],
            &text[end..]
        ))),
        None => {
            let text = text.trim_end_matches('\n');
            Ok(Outcome::Added(format!("{text}\n\n{block}\n")))
        }
    }
}

/// The instructions block removed, with the blank line it was set apart by.
pub fn block_uninstall(text: &str) -> Result<Removal, String> {
    let Some((start, end)) = find_block(text)? else {
        return Ok(Removal::Absent);
    };
    let before = &text[..start];
    let after = text[end..].strip_prefix('\n').unwrap_or(&text[end..]);
    let text = if after.trim().is_empty() {
        let before = before.trim_end_matches('\n');
        if before.is_empty() {
            String::new()
        } else {
            format!("{before}\n")
        }
    } else if before.is_empty() || before.ends_with("\n\n") {
        format!("{before}{}", after.strip_prefix('\n').unwrap_or(after))
    } else {
        format!("{before}{after}")
    };
    Ok(if text.trim().is_empty() {
        Removal::Emptied
    } else {
        Removal::Removed(text)
    })
}

/// The clients whose files the project has, with the file that told. An instruction file with nothing but the
/// block an install wrote tells nothing: without that, a second run would read the `AGENTS.md` the first one made
/// as a sign of Codex.
fn detect(root: &Path) -> Vec<(Client, &'static str)> {
    ALL.iter()
        .filter_map(|client| {
            let sign = client
                .signs()
                .iter()
                .find(|sign| is_sign(&root.join(sign)))?;
            Some((*client, *sign))
        })
        .collect()
}

fn is_sign(path: &Path) -> bool {
    if path.extension().is_none_or(|extension| extension != "md") || !path.is_file() {
        return path.exists();
    }
    let text = std::fs::read_to_string(path).unwrap_or_default();
    match find_block(&text) {
        Ok(Some((start, end))) => !format!("{}{}", &text[..start], &text[end..])
            .trim()
            .is_empty(),
        _ => true,
    }
}

fn read(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(path, text).map_err(|error| error.to_string())
}

/// The file removed, and its directory when that is a client's own (`.cursor/`) and now empty.
fn delete(root: &Path, file: &str) -> Result<(), String> {
    let path = root.join(file);
    std::fs::remove_file(&path).map_err(|error| error.to_string())?;
    if let Some(dir) = Path::new(file)
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty() && *dir != Path::new(".claude"))
    {
        // Only when empty: remove_dir refuses otherwise.
        let _ = std::fs::remove_dir(root.join(dir));
    }
    Ok(())
}

/// The one-line form of what an install wrote, for the output.
fn written(client: Client, entry: &Entry) -> String {
    let server = match entry {
        Entry::Stdio(server) => server,
        Entry::Http { url, .. } => {
            let url = serde_json::Value::from(url.as_str());
            return match client {
                Client::Codex => format!("[mcp_servers.{NAME}] url = {url}"),
                Client::Cursor => format!("\"mcpServers\": {{ \"{NAME}\": {{\"url\": {url}}} }}"),
                _ => format!(
                    "\"mcpServers\": {{ \"{NAME}\": {{\"type\": \"http\", \"url\": {url}}} }}"
                ),
            };
        }
    };
    let args = json_args(server);
    let command = serde_json::Value::from(server.command.as_str());
    match client {
        Client::Codex => format!("[mcp_servers.{NAME}] command = {command}, args = {args}"),
        _ => format!(
            "\"mcpServers\": {{ \"{NAME}\": {{\"type\": \"stdio\", \"command\": {command}, \"args\": {args}}} }}"
        ),
    }
}

/// The instruction files. `AGENTS.md`, which the other clients read, and Claude Code too while the project has no
/// `CLAUDE.md`; and the `CLAUDE.md` there is, unless it imports `AGENTS.md`. For Claude Code alone with a `CLAUDE.md`
/// and no `AGENTS.md`, no new `AGENTS.md`.
fn instruction_files(root: &Path, clients: &[Client], out: &mut impl Write) -> Vec<&'static str> {
    let mut files = Vec::new();
    let claude = ["CLAUDE.md", ".claude/CLAUDE.md"]
        .into_iter()
        .find(|file| root.join(file).is_file());
    let only_claude = clients.iter().all(|client| *client == Client::Claude);
    if !(only_claude && claude.is_some()) || root.join("AGENTS.md").is_file() {
        files.push("AGENTS.md");
    }
    if let Some(claude) = claude {
        let text = std::fs::read_to_string(root.join(claude)).unwrap_or_default();
        if text.contains("@AGENTS.md") {
            if !files.contains(&"AGENTS.md") {
                files.push("AGENTS.md");
            }
            let _ = writeln!(
                out,
                "{claude}: imports AGENTS.md, which has the instructions"
            );
        } else {
            files.push(claude);
        }
    }
    files
}

/// Runs `mcp install` or `mcp uninstall` in the project at `root`, saying what it does on `out`. False when a file
/// couldn't be set up: one it can't read, or a `tracepanel` server that differs without `--force`.
pub fn run(options: &Options, root: &Path, exe: &Path, out: &mut impl Write) -> bool {
    if options.uninstall {
        return uninstall(options, root, out);
    }
    let programs = project::Programs::from_env();
    let invoked = options.invoked_as.clone().unwrap_or_else(|| {
        let agent = if programs.which("tracepanel-agent").is_some() {
            "tracepanel-agent".to_owned()
        } else {
            quote(&exe.display().to_string())
        };
        format!("{agent} mcp install")
    });
    if !options.http {
        let (server, why, also) = server(options, root, exe, &programs);
        return install(options, root, &(server.into(), why, also), &invoked, out);
    }
    match http_url(options, root) {
        Ok(url) => {
            let entry = Entry::Http { url, typed: true };
            install(
                options,
                root,
                &(entry, HTTP_WHY.into(), Vec::new()),
                &invoked,
                out,
            )
        }
        Err(error) => {
            let _ = writeln!(out, "{error}");
            false
        }
    }
}

/// Why `--http` names the console's URL, and what that asks of it.
const HTTP_WHY: &str = "the console's /mcp, this machine only. Its port is the console's: an agent an SDK starts \
    serves it on any free one, which changes when the agent restarts, and the configs then point nowhere. Give the \
    console a fixed port (`tracepanel-agent --serve 127.0.0.1:8765`) or keep stdio, the default; HTTP is for \
    clients that reach the agent only over the network (a devcontainer, another machine)";

/// `invoked`: the command that runs install again, for the hint on the other clients.
fn install(
    options: &Options,
    root: &Path,
    (server, why, also): &(Entry, String, Vec<String>),
    invoked: &str,
    out: &mut impl Write,
) -> bool {
    match server {
        Entry::Stdio(command) => {
            let _ = writeln!(out, "Command: {} ({why})", command.line());
        }
        Entry::Http { url, .. } => {
            let _ = writeln!(out, "URL: {url} ({why})");
        }
    }
    for line in also {
        let _ = writeln!(out, "{line}");
    }
    let clients = match &options.clients {
        Some(clients) => clients.clone(),
        None => {
            let found = detect(root);
            if found.is_empty() {
                let _ = writeln!(
                    out,
                    "No coding agent's files here: setting up Claude Code. For others: \
                     {invoked} --client cursor, vscode, codex or all"
                );
                vec![Client::Claude]
            } else {
                let names: Vec<String> = found
                    .iter()
                    .map(|(client, sign)| {
                        let slash = if root.join(sign).is_dir() { "/" } else { "" };
                        format!("{} ({sign}{slash})", client.name())
                    })
                    .collect();
                let _ = writeln!(out, "Found: {}", names.join(", "));
                found.into_iter().map(|(client, _)| client).collect()
            }
        }
    };
    let mut ok = true;
    for (index, client) in clients.iter().enumerate() {
        let file = client.file();
        // A file two clients share (`.mcp.json`) is set up once, for both.
        if clients[..index].iter().any(|before| before.file() == file) {
            continue;
        }
        let server = &server.for_client(*client);
        let path = root.join(file);
        let outcome = read(&path).and_then(|text| match client {
            Client::Codex => toml_install(text.as_deref(), server, options.force),
            _ => json_install(text.as_deref(), "mcpServers", server, options.force),
        });
        let names: Vec<&str> = clients
            .iter()
            .filter(|other| other.file() == file)
            .map(|other| other.name())
            .collect();
        let name = names.join(" and ");
        match outcome {
            Ok(Outcome::Added(text)) | Ok(Outcome::Replaced(text))
                if write(&path, &text).is_err() =>
            {
                let _ = writeln!(out, "{file}: couldn't write it");
                ok = false;
            }
            Ok(Outcome::Added(_)) => {
                let _ = writeln!(
                    out,
                    "{file}: added for {name}\n  {}",
                    written(*client, server)
                );
            }
            Ok(Outcome::Replaced(_)) => {
                let _ = writeln!(
                    out,
                    "{file}: replaced \"{NAME}\" for {name} (--force)\n  {}",
                    written(*client, server)
                );
            }
            Ok(Outcome::Same) => {
                let _ = writeln!(out, "{file}: already set up for {name}");
            }
            Ok(Outcome::Differs(what)) => {
                let _ = writeln!(out, "{file}: left as is: {what}; --force replaces it");
                ok = false;
            }
            Err(error) => {
                let _ = writeln!(out, "{file}: left as is: {error}");
                ok = false;
            }
        }
    }
    if clients.contains(&Client::Vscode) {
        ok &= vscode_legacy(root, server, options.force, out);
    }
    if options.instructions {
        for file in instruction_files(root, &clients, out) {
            let path = root.join(file);
            match read(&path).and_then(|text| block_install(text.as_deref())) {
                Ok(Outcome::Added(text)) | Ok(Outcome::Replaced(text))
                    if write(&path, &text).is_err() =>
                {
                    let _ = writeln!(out, "{file}: couldn't write it");
                    ok = false;
                }
                Ok(Outcome::Added(_)) => {
                    let _ = writeln!(
                        out,
                        "{file}: added the instructions, between {START} and {END}"
                    );
                }
                Ok(Outcome::Replaced(_)) => {
                    let _ = writeln!(out, "{file}: updated the instructions");
                }
                Ok(Outcome::Same | Outcome::Differs(_)) => {
                    let _ = writeln!(out, "{file}: the instructions are up to date");
                }
                Err(error) => {
                    let _ = writeln!(out, "{file}: left as is: {error}");
                    ok = false;
                }
            }
        }
    }
    if clients.contains(&Client::Claude) {
        let _ = writeln!(
            out,
            "Claude Code asks to approve the servers in .mcp.json the first time it starts here."
        );
    }
    if clients.contains(&Client::Vscode) {
        let _ = writeln!(
            out,
            "VS Code's Copilot reads .mcp.json in a trusted workspace."
        );
    }
    if clients.contains(&Client::Codex) {
        let _ = writeln!(
            out,
            "Codex reads .codex/config.toml only in a project you trust."
        );
    }
    ok
}

/// The `tracepanel` server an older install wrote into `.vscode/mcp.json` taken out, now that VS Code reads it from
/// `.mcp.json`: when it runs what the install wrote, or with `--force`. One that runs something else stays, said so.
fn vscode_legacy(root: &Path, server: &Entry, force: bool, out: &mut impl Write) -> bool {
    let path = root.join(VSCODE_LEGACY);
    let text = match read(&path) {
        Ok(Some(text)) => text,
        Ok(None) => return true,
        Err(error) => {
            let _ = writeln!(out, "{VSCODE_LEGACY}: left as is: {error}");
            return false;
        }
    };
    let existing = jsonc::parse(&text).ok().and_then(|root| {
        let servers = root.get("servers")?;
        Some(servers.value.get(NAME)?.value.to_value())
    });
    let Some(existing) = existing else {
        return true;
    };
    if !force && !runs(&existing).is_some_and(|runs| runs.same(server)) {
        let _ = writeln!(
            out,
            "{VSCODE_LEGACY}: left as is: {}; VS Code runs the one in .mcp.json too, --force removes it",
            differs(&existing, server)
        );
        return false;
    }
    let done = match json_uninstall(&text, "servers") {
        Ok(Removal::Removed(text)) => write(&path, &text),
        Ok(Removal::Emptied) => delete(root, VSCODE_LEGACY),
        Ok(Removal::Absent) => return true,
        Err(error) => Err(error),
    };
    match done {
        Ok(()) => {
            let _ = writeln!(
                out,
                "{VSCODE_LEGACY}: removed \"{NAME}\", which VS Code now reads from .mcp.json"
            );
            true
        }
        Err(error) => {
            let _ = writeln!(out, "{VSCODE_LEGACY}: couldn't write it: {error}");
            false
        }
    }
}

fn uninstall(options: &Options, root: &Path, out: &mut impl Write) -> bool {
    let clients = options.clients.clone().unwrap_or(ALL.to_vec());
    // The client whose config each file is; none for the instructions.
    let mut files: Vec<(&str, Option<Client>)> = Vec::new();
    for client in &clients {
        if !files.iter().any(|(file, _)| *file == client.file()) {
            files.push((client.file(), Some(*client)));
        }
    }
    if clients.contains(&Client::Vscode) {
        files.push((VSCODE_LEGACY, Some(Client::Vscode)));
    }
    if options.instructions {
        for file in ["AGENTS.md", "CLAUDE.md", ".claude/CLAUDE.md"] {
            files.push((file, None));
        }
    }
    let (mut ok, mut any) = (true, false);
    for (file, client) in files {
        let path = root.join(file);
        let outcome = match (read(&path), client) {
            (Ok(None), _) => continue,
            (Ok(Some(text)), Some(Client::Codex)) => toml_uninstall(&text),
            (Ok(Some(text)), Some(_)) if file == VSCODE_LEGACY => json_uninstall(&text, "servers"),
            (Ok(Some(text)), Some(_)) => json_uninstall(&text, "mcpServers"),
            (Ok(Some(text)), None) => block_uninstall(&text),
            (Err(error), _) => Err(error),
        };
        let what = if file.ends_with(".md") {
            "the instructions".to_owned()
        } else {
            format!("\"{NAME}\"")
        };
        match outcome {
            Ok(Removal::Absent) => {}
            Ok(Removal::Removed(text)) => {
                any = true;
                match write(&path, &text) {
                    Ok(()) => {
                        let _ = writeln!(out, "{file}: removed {what}");
                    }
                    Err(error) => {
                        let _ = writeln!(out, "{file}: couldn't write it: {error}");
                        ok = false;
                    }
                }
            }
            Ok(Removal::Emptied) => {
                any = true;
                match delete(root, file) {
                    Ok(()) => {
                        let _ = writeln!(
                            out,
                            "{file}: removed {what}; nothing else was left, so the file too"
                        );
                    }
                    Err(error) => {
                        let _ = writeln!(out, "{file}: couldn't remove it: {error}");
                        ok = false;
                    }
                }
            }
            Err(error) => {
                let _ = writeln!(out, "{file}: left as is: {error}");
                ok = false;
            }
        }
    }
    if !any && ok {
        let _ = writeln!(
            out,
            "Nothing to remove: no Tracepanel server or instructions here"
        );
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent() -> Entry {
        Entry::Stdio(Server {
            command: "tracepanel-agent".into(),
            args: vec!["mcp".into()],
        })
    }

    fn uv() -> Entry {
        Entry::Stdio(Server {
            command: "uv".into(),
            args: vec!["run".into(), "tracepanel".into(), "mcp".into()],
        })
    }

    fn text(outcome: Outcome) -> String {
        match outcome {
            Outcome::Added(text) | Outcome::Replaced(text) => text,
            outcome => panic!("no text: {outcome:?}"),
        }
    }

    const CLAUDE: &str = r#"{
  "mcpServers": {
    "tracepanel": {
      "type": "stdio",
      "command": "tracepanel-agent",
      "args": ["mcp"]
    }
  }
}
"#;

    #[test]
    fn json_into_no_file() {
        assert_eq!(
            json_install(None, "mcpServers", &agent(), false),
            Ok(Outcome::Added(CLAUDE.into()))
        );
        assert_eq!(
            json_install(Some(" \n"), "servers", &agent(), false),
            Ok(Outcome::Added(CLAUDE.replace("mcpServers", "servers")))
        );
    }

    #[test]
    fn json_next_to_other_servers_and_keys() {
        let before = r#"{
    // Ours.
    "servers": {
        "github": {"type": "http", "url": "https://api.githubcopilot.com/mcp/"},
    },
    "inputs": []
}
"#;
        let after = r#"{
    // Ours.
    "servers": {
        "github": {"type": "http", "url": "https://api.githubcopilot.com/mcp/"},
        "tracepanel": {
            "type": "stdio",
            "command": "tracepanel-agent",
            "args": ["mcp"]
        },
    },
    "inputs": []
}
"#;
        assert_eq!(
            json_install(Some(before), "servers", &agent(), false),
            Ok(Outcome::Added(after.into()))
        );

        assert_eq!(
            json_uninstall(after, "servers"),
            Ok(Removal::Removed(before.into()))
        );
    }

    #[test]
    fn json_without_its_servers_key() {
        let before = "{\n  \"theme\": \"dark\"\n}\n";
        let after = r#"{
  "theme": "dark",
  "mcpServers": {
    "tracepanel": {
      "type": "stdio",
      "command": "uv",
      "args": ["run", "tracepanel", "mcp"]
    }
  }
}
"#;
        assert_eq!(
            json_install(Some(before), "mcpServers", &uv(), false),
            Ok(Outcome::Added(after.into()))
        );

        assert_eq!(
            json_uninstall(after, "mcpServers"),
            Ok(Removal::Removed(
                "{\n  \"theme\": \"dark\",\n  \"mcpServers\": {}\n}\n".into()
            ))
        );
    }

    #[test]
    fn json_with_tracepanel_already() {
        let same = r#"{"mcpServers": {"tracepanel": {"command": "tracepanel-agent", "args": ["mcp"], "env": {}}}}"#;
        assert_eq!(
            json_install(Some(same), "mcpServers", &agent(), false),
            Ok(Outcome::Same)
        );

        let other = r#"{"mcpServers": {"a": {"command": "a"}, "tracepanel": {"command": "uv", "args": ["run", "tracepanel", "mcp"]}}}"#;
        assert_eq!(
            json_install(Some(other), "mcpServers", &agent(), false),
            Ok(Outcome::Differs(
                "its \"tracepanel\" runs `uv run tracepanel mcp`, not `tracepanel-agent mcp`"
                    .into()
            ))
        );
        assert_eq!(
            json_install(Some(other), "mcpServers", &agent(), true),
            Ok(Outcome::Replaced(
                r#"{"mcpServers": {"a": {"command": "a"}, "tracepanel": {
      "type": "stdio",
      "command": "tracepanel-agent",
      "args": ["mcp"]
    }}}"#
                    .into()
            ))
        );

        let remote =
            r#"{"servers": {"tracepanel": {"type": "http", "url": "http://127.0.0.1:8765/mcp"}}}"#;
        assert_eq!(
            json_install(Some(remote), "servers", &agent(), false),
            Ok(Outcome::Differs(
                "its \"tracepanel\" is at http://127.0.0.1:8765/mcp, not `tracepanel-agent mcp`"
                    .into()
            ))
        );
    }

    #[test]
    fn json_that_isnt() {
        assert_eq!(
            json_install(Some("{\"mcpServers\": {\n"), "mcpServers", &agent(), false),
            Err("not valid JSON at line 2, column 1: a key or } expected".into())
        );
        assert_eq!(
            json_install(Some("[]"), "mcpServers", &agent(), false),
            Err("not a JSON object".into())
        );
        assert_eq!(
            json_install(Some(r#"{"mcpServers": []}"#), "mcpServers", &agent(), false),
            Err("\"mcpServers\" isn't an object".into())
        );

        assert_eq!(
            json_uninstall("{\"mcpServers\": {,}}", "mcpServers"),
            Err("not valid JSON at line 1, column 17: a key or } expected".into())
        );
    }

    #[test]
    fn json_uninstall_leaves_the_rest() {
        assert_eq!(json_uninstall(CLAUDE, "mcpServers"), Ok(Removal::Emptied));
        assert_eq!(json_uninstall(CLAUDE, "servers"), Ok(Removal::Absent));
        assert_eq!(json_uninstall("", "servers"), Ok(Removal::Absent));

        let first = r#"{"mcpServers": {"tracepanel": {"command": "x"}, "a": {"command": "a"}}}"#;
        assert_eq!(
            json_uninstall(first, "mcpServers"),
            Ok(Removal::Removed(
                r#"{"mcpServers": {"a": {"command": "a"}}}"#.into()
            ))
        );
    }

    const CODEX: &str = "[mcp_servers.tracepanel]
command = \"tracepanel-agent\"
args = [\"mcp\"]
";

    #[test]
    fn toml_into_no_file() {
        assert_eq!(
            toml_install(None, &agent(), false),
            Ok(Outcome::Added(CODEX.into()))
        );
    }

    #[test]
    fn toml_next_to_other_servers_and_keys() {
        let before = "# Codex.
model = \"gpt-5\" # the default

[mcp_servers.github]
url = \"https://api.githubcopilot.com/mcp/\"

[profiles.fast]
model = \"gpt-5-mini\"
";
        let after = "# Codex.
model = \"gpt-5\" # the default

[mcp_servers.github]
url = \"https://api.githubcopilot.com/mcp/\"

[mcp_servers.tracepanel]
command = \"tracepanel-agent\"
args = [\"mcp\"]

[profiles.fast]
model = \"gpt-5-mini\"
";
        assert_eq!(
            toml_install(Some(before), &agent(), false),
            Ok(Outcome::Added(after.into()))
        );

        assert_eq!(toml_uninstall(after), Ok(Removal::Removed(before.into())));
    }

    #[test]
    fn toml_inline_servers() {
        let before = "mcp_servers = { github = { url = \"https://example.com/mcp\" } }\n";
        let after = text(toml_install(Some(before), &agent(), false).unwrap());

        assert_eq!(
            after,
            "mcp_servers = { github = { url = \"https://example.com/mcp\" } , tracepanel = { command = \"tracepanel-agent\", args = [\"mcp\"] } }\n"
        );

        assert_eq!(toml_uninstall(&after), Ok(Removal::Removed(before.into())));
    }

    #[test]
    fn toml_with_tracepanel_already() {
        let same = "[mcp_servers.tracepanel]\ncommand = \"tracepanel-agent\"\nargs = [\"mcp\"]\n\n[mcp_servers.tracepanel.env]\nA = \"1\"\n";
        assert_eq!(toml_install(Some(same), &agent(), false), Ok(Outcome::Same));

        let other = "[mcp_servers.tracepanel]\ncommand = \"tracepanel\"\nargs = [\"mcp\"]\n";
        assert_eq!(
            toml_install(Some(other), &agent(), false),
            Ok(Outcome::Differs(
                "its \"tracepanel\" runs `tracepanel mcp`, not `tracepanel-agent mcp`".into()
            ))
        );
        assert_eq!(
            toml_install(Some(other), &agent(), true),
            Ok(Outcome::Replaced(CODEX.into()))
        );
    }

    #[test]
    fn toml_that_isnt() {
        assert_eq!(
            toml_install(Some("model = \"gpt-5\"\n[mcp_servers\n"), &agent(), false),
            Err("not valid TOML at line 2, column 13: unclosed table, expected `]`".into())
        );
        assert_eq!(
            toml_install(Some("mcp_servers = 1\n"), &agent(), false),
            Err("mcp_servers isn't a table".into())
        );
        assert_eq!(
            toml_install(Some("mcp_servers.tracepanel = 1\n"), &agent(), false),
            Err("mcp_servers.tracepanel isn't a table".into())
        );
    }

    #[test]
    fn toml_uninstall_leaves_the_rest() {
        assert_eq!(toml_uninstall(CODEX), Ok(Removal::Emptied));
        assert_eq!(toml_uninstall("model = \"o3\"\n"), Ok(Removal::Absent));
    }

    #[test]
    fn the_block_inserted_updated_and_removed() {
        let block = block();
        assert_eq!(block.lines().count(), 33);

        assert_eq!(
            block_install(None),
            Ok(Outcome::Added(format!("{block}\n")))
        );

        let before = "# Project\n\nRun the tests with `make test`.\n";
        let after = format!("{before}\n{block}\n");
        assert_eq!(
            block_install(Some(before)),
            Ok(Outcome::Added(after.clone()))
        );
        assert_eq!(block_install(Some(&after)), Ok(Outcome::Same));

        let old = format!("# Project\n\n{START}\nOld words.\n{END}\n\nMore.\n");
        let updated = format!("# Project\n\n{block}\n\nMore.\n");
        assert_eq!(
            block_install(Some(&old)),
            Ok(Outcome::Replaced(updated.clone()))
        );

        assert_eq!(block_uninstall(&after), Ok(Removal::Removed(before.into())));
        assert_eq!(
            block_uninstall(&updated),
            Ok(Removal::Removed("# Project\n\nMore.\n".into()))
        );
        assert_eq!(block_uninstall(&format!("{block}\n")), Ok(Removal::Emptied));
        assert_eq!(block_uninstall(before), Ok(Removal::Absent));
    }

    #[test]
    fn a_marker_alone() {
        let error = format!("has {START} and {END} out of order or one alone; fix them by hand");
        assert_eq!(
            block_install(Some(&format!("a\n{START}\nb\n"))),
            Err(error.clone())
        );
        assert_eq!(block_uninstall(&format!("{END}\n{START}\n")), Err(error));
    }

    #[test]
    fn the_command() {
        assert_eq!(
            split_command(r#"npx  @tracepanel/js mcp"#),
            Ok(vec!["npx".into(), "@tracepanel/js".into(), "mcp".into()])
        );
        assert_eq!(
            split_command(r#"'/Program Files/agent' "mcp" a\ b"#),
            Ok(vec![
                "/Program Files/agent".into(),
                "mcp".into(),
                "a b".into()
            ])
        );
        assert_eq!(split_command("  "), Err("--command needs a command".into()));
        assert_eq!(
            split_command("'a"),
            Err("--command has a ' that doesn't close".into())
        );

        // Not in a project of an SDK: the agent, with --dir and --values.
        let root = std::env::temp_dir().join(format!("tracepanel-install-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("tracepanel-agent"), "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                bin.join("tracepanel-agent"),
                std::fs::Permissions::from_mode(0o755),
            )
            .unwrap();
        }
        let on_path = project::Programs {
            path: vec![bin],
            go_bin: None,
        };
        let off_path = project::Programs {
            path: Vec::new(),
            go_bin: None,
        };
        let exe = Path::new("/opt/tracepanel-agent");
        let options = Options {
            uninstall: false,
            clients: None,
            command: None,
            force: false,
            instructions: true,
            dir: Some(".tp".into()),
            values: true,
            apps: true,
            invoked_as: None,
            http: false,
        };
        assert_eq!(
            server(&options, &root, exe, &on_path),
            (
                Server {
                    command: "tracepanel-agent".into(),
                    args: vec![
                        "mcp".into(),
                        "--dir".into(),
                        ".tp".into(),
                        "--values".into(),
                        "--apps".into()
                    ],
                },
                "no Python, JavaScript or Go project with Tracepanel here; tracepanel-agent is on PATH"
                    .into(),
                Vec::new()
            )
        );
        let bare = Options {
            dir: None,
            values: false,
            apps: false,
            ..options
        };
        assert_eq!(
            server(&bare, &root, exe, &off_path),
            (
                Server {
                    command: "/opt/tracepanel-agent".into(),
                    args: vec!["mcp".into()],
                },
                "no Python, JavaScript or Go project with Tracepanel here; tracepanel-agent isn't on \
                 PATH: the full path to this one"
                    .into(),
                Vec::new()
            )
        );

        // A project's SDK: its command, with --dir and --values after it, and the other project beside it.
        std::fs::write(
            root.join("go.mod"),
            "require github.com/tracepanel/tracepanel-go v0.17.0\n",
        )
        .unwrap();
        std::fs::write(
            root.join("package.json"),
            "{\"dependencies\": {\"@tracepanel/js\": \"0.17.0\"}}",
        )
        .unwrap();
        assert_eq!(
            server(
                &Options {
                    values: true,
                    ..bare.clone()
                },
                &root,
                exe,
                &off_path
            ),
            (
                Server {
                    command: "npx".into(),
                    args: vec!["@tracepanel/js".into(), "mcp".into(), "--values".into()],
                },
                "package.json: a JavaScript project".into(),
                vec![
                    "Also a Go project (go.mod): --command \"go run \
                     github.com/tracepanel/tracepanel-go/cmd/tracepanel mcp\" writes its command"
                        .into()
                ]
            )
        );

        // --command, as given, with them too.
        let given = Options {
            command: Some(split_command("uv run tracepanel mcp").unwrap()),
            dir: Some(".tp".into()),
            values: false,
            apps: true,
            ..bare.clone()
        };
        assert_eq!(
            server(&given, &root, exe, &off_path),
            (
                Server {
                    command: "uv".into(),
                    args: vec![
                        "run".into(),
                        "tracepanel".into(),
                        "mcp".into(),
                        "--dir".into(),
                        ".tp".into(),
                        "--apps".into()
                    ],
                },
                "as given".into(),
                Vec::new()
            )
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    fn http(typed: bool) -> Entry {
        Entry::Http {
            url: "http://127.0.0.1:8765/mcp".into(),
            typed,
        }
    }

    #[test]
    fn http_entries_as_each_client_writes_them() {
        assert_eq!(
            json_install(None, "mcpServers", &http(true), false),
            Ok(Outcome::Added(
                "{\n  \"mcpServers\": {\n    \"tracepanel\": {\n      \"type\": \"http\",\n      \
                 \"url\": \"http://127.0.0.1:8765/mcp\"\n    }\n  }\n}\n"
                    .into()
            ))
        );
        // Cursor's: a url alone.
        assert_eq!(
            json_install(None, "mcpServers", &http(false), false),
            Ok(Outcome::Added(
                "{\n  \"mcpServers\": {\n    \"tracepanel\": {\n      \"url\": \"http://127.0.0.1:8765/mcp\"\n    }\n  }\n}\n"
                    .into()
            ))
        );
        assert_eq!(
            toml_install(None, &http(false), false),
            Ok(Outcome::Added(
                "[mcp_servers.tracepanel]\nurl = \"http://127.0.0.1:8765/mcp\"\n".into()
            ))
        );
        assert_eq!(http(true).for_client(Client::Cursor), http(false));
        assert_eq!(http(false).for_client(Client::Vscode), http(true));

        // The same URL, with a type or without, is the same server; a command in its place differs.
        let typed = r#"{"mcpServers": {"tracepanel": {"type": "http", "url": "http://127.0.0.1:8765/mcp"}}}"#;
        assert_eq!(
            json_install(Some(typed), "mcpServers", &http(false), false),
            Ok(Outcome::Same)
        );
        let toml = "[mcp_servers.tracepanel]\nurl = \"http://127.0.0.1:8765/mcp\"\n";
        assert_eq!(
            toml_install(Some(toml), &http(false), false),
            Ok(Outcome::Same)
        );
        assert_eq!(
            json_install(Some(typed), "mcpServers", &agent(), false),
            Ok(Outcome::Differs(
                "its \"tracepanel\" is at http://127.0.0.1:8765/mcp, not `tracepanel-agent mcp`"
                    .into()
            ))
        );
        assert_eq!(
            toml_install(Some(toml), &agent(), false),
            Ok(Outcome::Differs(
                "its \"tracepanel\" is at http://127.0.0.1:8765/mcp, not `tracepanel-agent mcp`"
                    .into()
            ))
        );
        assert_eq!(
            json_install(Some(CLAUDE), "mcpServers", &http(true), false),
            Ok(Outcome::Differs(
                "its \"tracepanel\" runs `tracepanel-agent mcp`, not http://127.0.0.1:8765/mcp"
                    .into()
            ))
        );
        assert_eq!(
            text(json_install(Some(CLAUDE), "mcpServers", &http(true), true).unwrap()),
            "{\n  \"mcpServers\": {\n    \"tracepanel\": {\n      \"type\": \"http\",\n      \
             \"url\": \"http://127.0.0.1:8765/mcp\"\n    }\n  }\n}\n"
        );
    }

    #[test]
    fn the_url_of_the_console_that_runs() {
        let root = std::env::temp_dir().join(format!("tracepanel-http-url-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let options = Options {
            uninstall: false,
            clients: None,
            command: None,
            force: false,
            instructions: true,
            dir: None,
            values: false,
            apps: false,
            invoked_as: None,
            http: true,
        };
        assert_eq!(
            http_url(&options, &root),
            Err(format!(
                "no console runs for {}: start the app (the agent it starts serves one) or \
                 `tracepanel-agent --serve 127.0.0.1:8765`, then run this again",
                root.join(".tracepanel").display()
            ))
        );

        std::fs::create_dir_all(root.join(".tp")).unwrap();
        std::fs::write(root.join(".tp/console.addr"), "http://0.0.0.0:8765/\n").unwrap();
        let options = Options {
            dir: Some(".tp".into()),
            values: true,
            apps: true,
            ..options
        };
        assert_eq!(
            http_url(&options, &root),
            Ok("http://127.0.0.1:8765/mcp?values=1&apps=1".into())
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_clients() {
        assert_eq!(
            parse_clients("cursor,claude,cursor"),
            Ok(vec![Client::Cursor, Client::Claude])
        );
        assert_eq!(parse_clients("all"), Ok(ALL.to_vec()));
        assert_eq!(
            parse_clients("zed"),
            Err("--client takes claude, cursor, vscode, codex or all, not zed".into())
        );
    }
}
