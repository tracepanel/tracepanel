//! The agents of other projects on this machine: a call one project's app makes to another's is served by a trace in
//! the other project's store, which this agent can't read. Each agent with a console says where it is in the user's
//! cache (`agents/<pid>.json`: its store, its console, a token), and asks the others which of their traces served a
//! call of its own, by the W3C ids the call carried. The MCP server asks them the same way (`Asking`), with or without
//! an agent of its own project running. A neighbour answers that only with its token: no page in a
//! browser and no other user of the machine can read the registry, so none can ask.
//!
//! An agent that stops (Ctrl-C, SIGTERM, `--idle-exit`) leaves its entry marked stopped (`stopped_at`), and one found
//! gone (killed: its process or its console no longer there) is marked so by whoever finds it: for `STOPPED_FOR`, or
//! until its project's agent registers again, an answer whose calls its store served says it stopped, rather than
//! that they went untraced.

use serde_json::{Value, json};
use std::collections::HashMap;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tracepanel_store_local::{
    CHAIN_ASK_TIME, CHAIN_LEVELS, Calls, Reader, Served, ServedCalls, Unanswered, W3cCall,
};

/// The file in a store's directory that says where its agent takes OTLP/HTTP (`http://HOST:PORT`), while it does.
pub const OTLP_FILE: &str = "otlp.addr";

/// How long a neighbour has to answer: the console's relations and the MCP server's answers wait for it.
const ASK_TIMEOUT: Duration = Duration::from_millis(400);

/// How long a neighbour that didn't answer in time is left out before it is asked again: a hung agent slows one
/// answer, not each.
const SILENT_FOR: Duration = Duration::from_secs(10);

/// How long a neighbour that stopped stays in the registry, said with the answers whose calls its store served: its
/// app may be restarted in a moment, or be stopped for good.
const STOPPED_FOR: Duration = Duration::from_secs(600);

/// This agent's entry in the registry, marked stopped when it goes.
pub struct Registration {
    path: PathBuf,
    entry: Value,
}

impl Drop for Registration {
    fn drop(&mut self) {
        let _ = mark_stopped(&self.path, &self.entry);
    }
}

/// Seconds since the epoch, as `stopped_at` says them.
fn now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Writes a registry entry whole, for no reader to see half of it; only its user reads it.
fn write_entry(path: &Path, entry: &Value) -> std::io::Result<()> {
    let partial = path.with_extension("part");
    std::fs::write(&partial, entry.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&partial, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&partial, path)
}

/// The entry at `path` marked stopped now: kept for `STOPPED_FOR`, its store asked which calls it served.
fn mark_stopped(path: &Path, entry: &Value) -> std::io::Result<()> {
    let mut stopped = entry.clone();
    stopped["stopped_at"] = Value::from(now_s());
    write_entry(path, &stopped)
}

/// A neighbour: its store, its console, and the token it answers with.
#[derive(Debug, Clone)]
pub struct Neighbour {
    pub dir: String,
    pub console: String,
    token: String,
}

/// The registry: TRACEPANEL_CACHE_DIR, else the user's cache (%LOCALAPPDATA%, $XDG_CACHE_HOME, ~/.cache), as the JVM
/// SDK keeps its agent download.
fn registry() -> Option<PathBuf> {
    let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let base = var("TRACEPANEL_CACHE_DIR")
        .map(PathBuf::from)
        .or_else(|| var("LOCALAPPDATA").map(|dir| Path::new(&dir).join("tracepanel")))
        .or_else(|| var("XDG_CACHE_HOME").map(|dir| Path::new(&dir).join("tracepanel")))
        .or_else(|| var("HOME").map(|home| Path::new(&home).join(".cache").join("tracepanel")))?;
    Some(base.join("agents"))
}

/// A token no one else guesses: from the system's random source, else from the process's random hasher seeds.
pub fn token() -> String {
    let mut bytes = [0u8; 16];
    let random = std::fs::File::open("/dev/urandom")
        .and_then(|mut source| std::io::Read::read_exact(&mut source, &mut bytes))
        .is_ok();
    if !random {
        use std::hash::{BuildHasher, Hasher};
        for chunk in bytes.chunks_mut(8) {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            hasher.write_u128(now.map_or(0, |since| since.as_nanos()));
            chunk.copy_from_slice(&hasher.finish().to_le_bytes());
        }
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Says where this agent is: its store `dir`, its `console`, and the `token` it answers neighbours with. The entry an
/// agent of its project left marked stopped goes: it is back.
pub fn register(dir: &Path, console: &str, token: &str) -> std::io::Result<Registration> {
    let registry = registry().ok_or_else(|| std::io::Error::other("no cache directory"))?;
    std::fs::create_dir_all(&registry)?;
    let store = canonical(dir);
    for (path, entry) in entries(&registry) {
        if entry.stopped_at.is_some() && canonical(Path::new(&entry.neighbour.dir)) == store {
            let _ = std::fs::remove_file(path);
        }
    }
    let path = registry.join(format!("{}.json", std::process::id()));
    let entry = json!({"pid": std::process::id(), "dir": dir, "console": console, "token": token});
    write_entry(&path, &entry)?;
    Ok(Registration { path, entry })
}

/// A registry entry: the neighbour, its process's id, when it stopped (seconds since the epoch), as written.
struct Entry {
    neighbour: Neighbour,
    pid: Option<u32>,
    stopped_at: Option<u64>,
    value: Value,
}

/// The registry's entries, with their files.
fn entries(registry: &Path) -> Vec<(PathBuf, Entry)> {
    let Ok(listed) = std::fs::read_dir(registry) else {
        return Vec::new();
    };
    listed
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .filter_map(|path| {
            let entry = std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| entry_of(&text))?;
            Some((path, entry))
        })
        .collect()
}

/// The other agents registered and running.
pub fn neighbours(own_console: &str) -> Vec<Neighbour> {
    registered(&|neighbour| neighbour.console == own_console).0
}

/// The agents registered but those `own` says are this one: those running, and those that stopped. One found gone
/// (its process no longer runs, another program may hold its port by now; or its console doesn't take a connection)
/// is marked stopped in the registry, as one that stopped says itself. One stopped longer than `STOPPED_FOR` ago, or
/// whose project's agent runs again, leaves the registry.
fn registered(own: &dyn Fn(&Neighbour) -> bool) -> (Vec<Neighbour>, Vec<Neighbour>) {
    let (mut live, mut gone) = (Vec::new(), Vec::new());
    let Some(registry) = registry() else {
        return (live, gone);
    };
    let now = now_s();
    let (mut stopped, mut back) = (Vec::new(), HashSet::new());
    for (path, entry) in entries(&registry) {
        if let Some(at) = entry.stopped_at {
            if now.saturating_sub(at) > STOPPED_FOR.as_secs() {
                let _ = std::fs::remove_file(&path);
            } else {
                stopped.push((path, entry.neighbour));
            }
            continue;
        }
        if own(&entry.neighbour) {
            back.insert(canonical(Path::new(&entry.neighbour.dir)));
            continue;
        }
        if entry.pid.is_some_and(|pid| !running(pid)) || !answers(&entry.neighbour.console) {
            let _ = mark_stopped(&path, &entry.value);
            stopped.push((path, entry.neighbour));
            continue;
        }
        live.push(entry.neighbour);
    }
    back.extend(
        live.iter()
            .map(|neighbour| canonical(Path::new(&neighbour.dir))),
    );
    for (path, neighbour) in stopped {
        if back.contains(&canonical(Path::new(&neighbour.dir))) {
            let _ = std::fs::remove_file(path);
        } else if !own(&neighbour) {
            gone.push(neighbour);
        }
    }
    (live, gone)
}

/// A registry entry as written.
fn entry_of(text: &str) -> Option<Entry> {
    let value: Value = serde_json::from_str(text).ok()?;
    let neighbour = Neighbour {
        dir: value["dir"].as_str()?.to_owned(),
        console: value["console"].as_str()?.to_owned(),
        token: value["token"].as_str()?.to_owned(),
    };
    let pid = value["pid"]
        .as_u64()
        .and_then(|pid| u32::try_from(pid).ok());
    let stopped_at = value["stopped_at"].as_u64();
    Some(Entry {
        neighbour,
        pid,
        stopped_at,
        value,
    })
}

/// Whether a process runs with this id: one of another user's runs too. Where that can't be told, it is taken to.
fn running(pid: u32) -> bool {
    #[cfg(unix)]
    {
        let Ok(pid) = libc::pid_t::try_from(pid) else {
            return true;
        };
        // SAFETY: signal 0 sends nothing; it only checks that the process exists.
        let sent = unsafe { libc::kill(pid, 0) };
        sent == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

/// Whether a console's port takes a connection: a gone agent's doesn't.
fn answers(console: &str) -> bool {
    let address = console.trim_start_matches("http://").trim_end_matches('/');
    address
        .parse()
        .is_ok_and(|address| std::net::TcpStream::connect_timeout(&address, ASK_TIMEOUT).is_ok())
}

/// A neighbour that didn't answer in time (or answered something else than a trace or none).
#[derive(Debug)]
pub struct NoAnswer;

/// The trace of `neighbour` that served the call with these W3C ids, with where its console is, and its own calls no
/// trace there answered (`calls`, from an agent of 0.18 on); none if it has none.
pub fn ask(
    neighbour: &Neighbour,
    w3c_trace: &str,
    w3c_span: &str,
) -> Result<Option<Value>, NoAnswer> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(ASK_TIMEOUT))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let url = format!(
        "{}api/w3c?trace={w3c_trace}&span={w3c_span}",
        neighbour.console
    );
    let mut response = agent
        .get(&url)
        .header("x-tracepanel-token", &neighbour.token)
        .call()
        .map_err(|_| NoAnswer)?;
    match response.status().as_u16() {
        200 => {}
        404 => return Ok(None),
        _ => return Err(NoAnswer),
    }
    let mut answer: Value = response.body_mut().read_json().map_err(|_| NoAnswer)?;
    answer["console"] = Value::from(neighbour.console.clone());
    answer["project"] = Value::from(project(&neighbour.dir));
    Ok(Some(answer))
}

/// Which registered agent is this one: by its console (an agent), or by its store (the MCP server, which may run
/// with no agent of its own).
enum Own {
    Console(String),
    Store(PathBuf),
}

/// A neighbour that didn't answer: its project, its console, when it last didn't and when it was last left out for
/// it; `stopped`: it has stopped, and `calls` (the call's span id, when) are those its store served, else it didn't
/// answer in time.
struct Silent {
    project: String,
    console: String,
    failed: Instant,
    skipped: Option<Instant>,
    stopped: bool,
    calls: Vec<(Instant, String)>,
}

/// Asks the other agents on this machine for the traces that served calls no trace here answered: the one way the
/// console and the MCP server follow a chain of calls into another project. A neighbour that doesn't answer in time
/// is left out for a while (`SILENT_FOR`), and said (`silent_since`); one that has stopped is said with each answer
/// whose calls its store served (while the registry keeps it, `STOPPED_FOR`), and not with others.
pub struct Asking {
    own: Own,
    silent: Mutex<HashMap<String, Silent>>,
}

impl Asking {
    /// As the agent serving `console` asks.
    pub fn except_console(console: &str) -> Self {
        Self::new(Own::Console(console.to_owned()))
    }

    /// As a reader of the store in `dir` (`.tracepanel`) asks: the agent serving it, if any, isn't a neighbour.
    pub fn except_store(dir: &Path) -> Self {
        Self::new(Own::Store(canonical(dir)))
    }

    fn new(own: Own) -> Self {
        Self {
            own,
            silent: Mutex::new(HashMap::new()),
        }
    }

    fn is_own(&self, neighbour: &Neighbour) -> bool {
        match &self.own {
            Own::Console(console) => neighbour.console == *console,
            Own::Store(dir) => canonical(Path::new(&neighbour.dir)) == *dir,
        }
    }

    /// For each call (W3C trace id, W3C span id, the call's span id), the trace a neighbour has for it, as the
    /// call tree lists it (`remote_calls`): its summary, `detail` (the whole trace), `span_id`, `project`, `console`,
    /// and `calls`, its own calls no trace there answered (`onward`).
    pub fn answers(&self, calls: &[W3cCall]) -> Vec<Value> {
        if calls.is_empty() {
            return Vec::new();
        }
        let (neighbours, gone) = registered(&|neighbour| self.is_own(neighbour));
        let mut found = Vec::new();
        for (w3c_trace, w3c_span, span) in calls {
            let served = neighbours.iter().find_map(|neighbour| {
                if self.left_out(neighbour) {
                    return None;
                }
                match ask(neighbour, w3c_trace, w3c_span) {
                    Ok(found) => {
                        let mut found = found?;
                        found["span_id"] = Value::from(span.clone());
                        Some(found)
                    }
                    Err(NoAnswer) => {
                        self.failed(neighbour);
                        None
                    }
                }
            });
            match served {
                Some(served) => found.push(served),
                // A call no running agent answered may be one an agent that stopped served: its store says.
                None => {
                    if let Some(neighbour) = gone
                        .iter()
                        .find(|neighbour| stopped_served(neighbour, w3c_trace, w3c_span))
                    {
                        self.stopped(neighbour, span);
                    }
                }
            }
        }
        found
    }

    /// `answers`, and under each the traces its own calls reached in turn (`remote_calls`), asked of the agents again:
    /// each call once, a trace met twice once, up to `CHAIN_LEVELS` down, for `CHAIN_ASK_TIME`. As the console's
    /// links list them: with no `calls`.
    pub fn answers_down(&self, calls: &[W3cCall]) -> Vec<Value> {
        let mut asked = HashSet::new();
        let mut seen = HashSet::new();
        self.down(calls, 1, Instant::now(), &mut asked, &mut seen)
    }

    fn down(
        &self,
        calls: &[W3cCall],
        level: usize,
        started: Instant,
        asked: &mut HashSet<(String, String)>,
        seen: &mut HashSet<String>,
    ) -> Vec<Value> {
        let calls: Vec<W3cCall> = calls
            .iter()
            .filter(|(trace, span, _)| asked.insert((trace.clone(), span.clone())))
            .cloned()
            .collect();
        let mut found = self.answers(&calls);
        found.retain(|found| {
            found["trace"]["id"]
                .as_str()
                .is_some_and(|id| seen.insert(id.to_owned()))
        });
        for found in &mut found {
            let calls = onward(found);
            if calls.is_empty() || level >= CHAIN_LEVELS || started.elapsed() >= CHAIN_ASK_TIME {
                continue;
            }
            let under = self.down(&calls, level + 1, started, asked, seen);
            if !under.is_empty() {
                found["remote_calls"] = Value::Array(under);
            }
        }
        found
    }

    /// Whether `neighbour` didn't answer a moment ago: then it isn't asked, and is said again.
    fn left_out(&self, neighbour: &Neighbour) -> bool {
        let Ok(mut silent) = self.silent.lock() else {
            return false;
        };
        match silent.get_mut(&neighbour.console) {
            Some(entry) if !entry.stopped && entry.failed.elapsed() < SILENT_FOR => {
                entry.skipped = Some(Instant::now());
                true
            }
            _ => false,
        }
    }

    fn failed(&self, neighbour: &Neighbour) {
        if let Ok(mut silent) = self.silent.lock() {
            silent.insert(
                neighbour.console.clone(),
                Silent {
                    project: project(&neighbour.dir),
                    console: neighbour.console.clone(),
                    failed: Instant::now(),
                    skipped: None,
                    stopped: false,
                    calls: Vec::new(),
                },
            );
        }
    }

    /// `neighbour` has stopped, and its store served the call `span`: said with this answer.
    fn stopped(&self, neighbour: &Neighbour, span: &str) {
        let Ok(mut silent) = self.silent.lock() else {
            return;
        };
        let now = Instant::now();
        let entry = silent
            .entry(neighbour.console.clone())
            .or_insert_with(|| Silent {
                project: project(&neighbour.dir),
                console: neighbour.console.clone(),
                failed: now,
                skipped: None,
                stopped: true,
                calls: Vec::new(),
            });
        if !entry.stopped {
            entry.stopped = true;
            entry.calls.clear();
        }
        entry.failed = now;
        // Those of answers said already go: a session asks a long while.
        entry.calls.retain(|(at, _)| at.elapsed() < SILENT_FOR);
        entry.calls.push((now, span.to_owned()));
    }
}

/// Whether the store of `neighbour`, an agent that stopped, has the trace that served the call with these W3C ids.
fn stopped_served(neighbour: &Neighbour, w3c_trace: &str, w3c_span: &str) -> bool {
    let store = tracepanel_store_local::path_in(Path::new(&neighbour.dir));
    // Not one opened here when there is none: opening makes the file.
    store.exists()
        && Reader::new(&store)
            .served(w3c_trace, w3c_span)
            .is_ok_and(|served| served.is_some())
}

/// The calls a neighbour's trace made that no trace there answered, as it listed them (`calls`), taken out of its
/// answer.
pub fn onward(found: &mut Value) -> Vec<W3cCall> {
    let Some(calls) = found
        .as_object_mut()
        .and_then(|found| found.remove("calls"))
    else {
        return Vec::new();
    };
    calls
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|call| {
            let text = |at: usize| call[at].as_str().map(str::to_owned);
            Some((text(0)?, text(1)?, text(2)?))
        })
        .collect()
}

impl tracepanel_store_local::Neighbours for Asking {
    fn served(&self, reader: &Reader, calls: Calls) -> ServedCalls {
        let unanswered = match calls {
            Calls::Of(id) => reader.unanswered_calls(id)?,
            Calls::These(calls) => calls.to_vec(),
        };
        Ok(self
            .answers(&unanswered)
            .into_iter()
            .filter_map(|mut found| {
                let calls = onward(&mut found);
                let doc = found.as_object_mut()?.remove("detail")?;
                Some(Served {
                    via: found["span_id"].as_str()?.to_owned(),
                    doc,
                    project: found["project"].as_str().unwrap_or_default().to_owned(),
                    row: found,
                    calls,
                })
            })
            .collect())
    }

    fn silent_since(&self, since: Instant) -> Vec<Unanswered> {
        let Ok(silent) = self.silent.lock() else {
            return Vec::new();
        };
        let mut said: Vec<Unanswered> = silent
            .values()
            .filter(|entry| entry.failed >= since || entry.skipped.is_some_and(|at| at >= since))
            .filter_map(|entry| {
                let calls: Vec<String> = entry
                    .calls
                    .iter()
                    .filter(|(at, _)| *at >= since)
                    .map(|(_, span)| span.clone())
                    .collect();
                (!entry.stopped || !calls.is_empty()).then(|| Unanswered {
                    project: entry.project.clone(),
                    console: entry.console.clone(),
                    stopped: entry.stopped,
                    calls,
                })
            })
            .collect();
        said.sort();
        said
    }
}

/// A store's directory as written in full, for two spellings of it to compare equal.
fn canonical(dir: &Path) -> PathBuf {
    std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_owned())
}

/// Who holds the OTLP port this agent wanted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OtlpHolder {
    /// The agent of this project.
    Agent(String),
    /// A Tracepanel agent from before agents said whose they are, with no console to find it by.
    OlderAgent,
    /// Another program: a collector of the developer's own, or nothing that answers HTTP.
    Other,
}

/// Who takes OTLP/HTTP on the port of `address` (`HOST:PORT`). Its agent says whose it is when asked on
/// 127.0.0.1 (`GET /tracepanel`), with or without a console. An agent from before that is found by its store's
/// `otlp.addr`, while it has a console, else told by how it refuses an export that isn't one.
pub fn holding_otlp(address: &str, own_console: &str) -> OtlpHolder {
    let Some(port) = port(address) else {
        return OtlpHolder::Other;
    };
    if let Some(project) = ask_otlp(port) {
        return OtlpHolder::Agent(project);
    }
    let registered = neighbours(own_console).into_iter().find_map(|neighbour| {
        let held = std::fs::read_to_string(Path::new(&neighbour.dir).join(OTLP_FILE)).ok()?;
        (self::port(held.trim()) == Some(port)).then(|| project(&neighbour.dir))
    });
    match registered {
        Some(project) => OtlpHolder::Agent(project),
        None if older_agent(port) => OtlpHolder::OlderAgent,
        None => OtlpHolder::Other,
    }
}

/// An HTTP client for the OTLP port's holder: only 127.0.0.1, and quick, since it may be anything.
fn otlp_client() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(ASK_TIMEOUT))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .new_agent()
}

/// The project whose agent serves OTLP on 127.0.0.1:`port`, as it says.
fn ask_otlp(port: u16) -> Option<String> {
    let mut response = otlp_client()
        .get(format!("http://127.0.0.1:{port}/tracepanel"))
        .call()
        .ok()?;
    if response.status() != 200 {
        return None;
    }
    let answer: Value = response
        .body_mut()
        .with_config()
        .limit(1 << 12)
        .read_json()
        .ok()?;
    answer.get("tracepanel")?;
    answer["project"].as_str().map(str::to_owned)
}

/// Whether 127.0.0.1:`port` refuses a JSON export that isn't one as an agent does (`JSON: ...`, as plain text): an
/// agent from before it said whose it is.
fn older_agent(port: u16) -> bool {
    let Ok(mut response) = otlp_client()
        .post(format!("http://127.0.0.1:{port}/v1/traces"))
        .content_type("application/json")
        .send("!")
    else {
        return false;
    };
    response.status() == 400
        && response
            .body_mut()
            .with_config()
            .limit(1 << 12)
            .read_to_string()
            .is_ok_and(|text| text.starts_with("JSON: "))
}

/// The port of `HOST:PORT` or `http://HOST:PORT`.
fn port(address: &str) -> Option<u16> {
    address
        .trim_end_matches('/')
        .rsplit_once(':')
        .and_then(|(_, port)| port.parse().ok())
}

/// A project by its store's directory: the folder that holds `.tracepanel`.
pub fn project(dir: &str) -> String {
    let path = Path::new(dir);
    let folder = if path.file_name().is_some_and(|name| name == ".tracepanel") {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    folder.file_name().map_or_else(
        || dir.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}
