//! `tracepanel-agent`: the project's agent. It receives the traces its processes record (an SDK in each: Python, Go)
//! over a unix socket (TCP on Windows, or with `--listen tcp:HOST:PORT`), finds their issues, keeps them in the
//! project's store and, with `--serve`, serves the console. OpenTelemetry exporters send it their spans over OTLP/HTTP
//! (`--otlp`, else `TRACEPANEL_OTLP`, else 127.0.0.1:4318, where they send them unless told otherwise). Its addresses
//! go to `<dir>/agent.addr` and `<dir>/console.addr`, where the SDKs look for them, and `<dir>/otlp.addr` while it
//! takes OTLP. One agent serves a store: it holds `<dir>/agent.lock` while it
//! runs, and another started on the same store exits at once with status 3 (`ALREADY_RUNS`). Where other machines
//! reach one of its addresses (`0.0.0.0`, for an app in a container), they need the store's token: `<dir>/agent.token`,
//! or `TRACEPANEL_AGENT_TOKEN` (`tracepanel_protocol::access`). With `TRACEPANEL_API_KEY` set, it also sends the
//! traces it keeps to Tracepanel Cloud (`tracepanel-sender`).

#[cfg(all(target_arch = "arm", target_env = "musl"))]
mod arm_eabi;
mod install;
mod jsonc;
mod project;

#[cfg(unix)]
use sha1::{Digest, Sha1};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::time::Duration;
use tracepanel_protocol::{Activity, Batch, Listener, Received, Sink, access};
use tracepanel_sender::Sender;
use tracepanel_server::neighbors::{OtlpHolder, Registration};
use tracepanel_store_local::{self as store_local, Store};

/// Frames waiting for the writer; a full queue drops frames rather than slowing the senders down.
const QUEUE: usize = 1024;

/// Frames dropped because the writer was behind: said once as it starts, counted at exit.
static DROPPED: AtomicU64 = AtomicU64::new(0);

const USAGE: &str = "usage: tracepanel-agent [--dir DIR] [--listen unix|tcp:HOST:PORT] [--serve HOST:PORT] \
                     [--otlp HOST:PORT|off] [--idle-exit SECONDS] [--record DIR] [--llm-prices FILE]
       tracepanel-agent mcp [--dir DIR] [--values] [--app-url URL] [--apps]
       tracepanel-agent mcp install [--client NAMES] [--command CMD | --http] [--force] [--no-instructions] [--dir DIR]
                                    [--values] [--apps] [--invoked-as CMD]
       tracepanel-agent mcp uninstall [--client NAMES] [--no-instructions]
       tracepanel-agent check [--dir DIR] [--query QUERY | --trace ID] [--budgets] [--format text|github]
       tracepanel-agent licenses
  --dir        the project's store directory (default .tracepanel)
  --listen     where SDKs connect: a unix socket (default; not on Windows) or TCP, e.g. tcp:127.0.0.1:0
  --serve      also serve the console (UI and API), e.g. 127.0.0.1:8765 (port 0: any free one), and the MCP
               server over HTTP at /mcp. Other machines (an app in a container) reach an address such as
               0.0.0.0:PORT only with the token in DIR/agent.token, made then, or $TRACEPANEL_AGENT_TOKEN: SDKs
               read that variable; /mcp takes them only when $TRACEPANEL_MCP_REMOTE=1 too
  --otlp       take OpenTelemetry exporters' spans over OTLP/HTTP here, or off (default $TRACEPANEL_OTLP, else
               127.0.0.1:4318). One agent per machine gets a port: give each project's its own, as
               TRACEPANEL_OTLP=127.0.0.1:4319 in that project's environment
  --idle-exit  exit after this many seconds unused (an agent an SDK started)
  --record     also save each trace as received, before analysis, to DIR/<id>.json (schema/examples)
  --llm-prices the LLM prices to estimate costs with, over the built-in ones (default DIR/llm-prices.json, if any)
  --version    print the version

  mcp          an MCP server on stdin and stdout, for AI coding agents: reads the store, compact
  --values     with mcp: show SQL parameters and local variables (secrets masked); off by default
  --app-url    with mcp: where the app listens, for the request tool, e.g. http://127.0.0.1:8000 (default:
               the Host of the newest request the app recorded); this machine only
  --apps       with mcp: MCP Apps, the trace in the chat of clients that render them (Claude, ChatGPT, VS Code);
               others get the same text. Off by default; also $TRACEPANEL_MCP_APPS=1

  mcp install  set the MCP server up in this project for coding agents: .mcp.json (Claude Code),
               .cursor/mcp.json, .vscode/mcp.json, .codex/config.toml; keeps their other servers and
               says what it wrote. Adds when to use the tools to AGENTS.md (and CLAUDE.md, if there is one)
  --client     claude, cursor, vscode, codex or all, several with commas (default: those whose files
               the project has, else claude)
  --command    what the configs run, e.g. \"uv run tracepanel mcp\", with --dir, --values and --apps after
               it (default: the project's SDK's, found from here up: uv run tracepanel mcp, npx
               @tracepanel/js mcp, go run github.com/tracepanel/tracepanel-go/cmd/tracepanel mcp and the like;
               else tracepanel-agent mcp, or this agent's full path when tracepanel-agent isn't on PATH)
  --http       the configs call the console's /mcp URL (from DIR/console.addr, with --values and --apps as
               ?values=1&apps=1) instead of running a command: for a devcontainer or another machine. Its
               port must not change: start the console on a fixed one (--serve 127.0.0.1:8765)
  --force      replace a tracepanel server that runs something else
  --no-instructions  leave AGENTS.md and CLAUDE.md alone
  --invoked-as how install was run, for the hints it prints, e.g. \"npx @tracepanel/js mcp install\" (an SDK's
               CLI passes its own; default: tracepanel-agent mcp install)
  mcp uninstall      remove what mcp install added (default: from every client's config)

  check        PASS or FAIL for the traces, a line per rule: the budgets ([budgets] in tracepanel.toml),
               the baseline the MCP tool baseline_save keeps, no errors, no new issues. Exits 1 on FAIL
               (2 when it can't check), for CI
  --query      with check: the traces to check, every one that matches (default: all)
  --trace      with check: one trace, by its id
  --budgets    with check: the budgets, which must be there, not the baseline
  --format     with check: text (default) or github, which adds an annotation per broken rule

  licenses     print the agent's license and the notices of the code it is built from";

enum Message {
    Batch(Batch),
    Stop,
}

/// The exit status of an agent started on a store another agent serves: the SDK that started it connects to that one.
const ALREADY_RUNS: u8 = 3;

/// The file an agent holds an exclusive lock on while it serves the store: the OS lets it go when the agent exits,
/// however it exits.
const LOCK_FILE: &str = "agent.lock";

/// Another agent serves the store.
#[derive(Debug)]
struct AlreadyRuns(PathBuf);

impl std::fmt::Display for AlreadyRuns {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "an agent already runs for {}", self.0.display())
    }
}

impl std::error::Error for AlreadyRuns {}

/// What the command line asks for.
#[derive(Debug, PartialEq)]
struct Options {
    dir: PathBuf,
    listen: Option<String>,
    serve: Option<String>,
    /// What `--otlp` says (`HOST:PORT` or `off`); none: `TRACEPANEL_OTLP` or the default (`otlp_address`).
    otlp: Option<String>,
    idle_exit: Option<i64>,
    record: Option<PathBuf>,
    /// The LLM prices over the built-in ones; none: the store's `llm-prices.json`, when there is one.
    llm_prices: Option<PathBuf>,
}

/// The file of LLM prices in the store's directory that overrides the built-in ones, when it is there.
const LLM_PRICES: &str = "llm-prices.json";

/// Where OpenTelemetry exporters send OTLP/HTTP unless told otherwise.
const OTLP_DEFAULT: &str = "127.0.0.1:4318";

/// Where OTLP/HTTP is served without `--otlp`: an SDK starts the agent in its app's environment, so a project's own
/// port goes there.
const OTLP_ENV: &str = "TRACEPANEL_OTLP";

/// `TRACEPANEL_MCP_APPS=1`: MCP Apps on, as `mcp --apps`.
const APPS_ENV: &str = "TRACEPANEL_MCP_APPS";

/// Whether `TRACEPANEL_MCP_APPS` turns MCP Apps on: 1 or true.
fn apps_from_env(value: Option<&str>) -> bool {
    value.is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true"))
}

/// Where OTLP/HTTP is served: `--otlp`, else `TRACEPANEL_OTLP`, else the default; none when the one that says is `off`.
fn otlp_address(flag: Option<&str>, env: Option<&str>) -> Option<String> {
    let env = env.map(str::trim).filter(|env| !env.is_empty());
    let address = flag.or(env).unwrap_or(OTLP_DEFAULT);
    (address != "off").then(|| address.to_owned())
}

/// What to do: run, or print something and exit.
#[derive(Debug, PartialEq)]
enum Command {
    Run(Options),
    /// The MCP server on the store in `dir`.
    Mcp {
        dir: PathBuf,
        values: bool,
        app_url: Option<String>,
        /// `--apps`: MCP Apps on.
        apps: bool,
    },
    /// `check`: a verdict on the store's traces.
    Check {
        dir: PathBuf,
        request: tracepanel_mcp::check::Request,
        github: bool,
    },
    Help,
    Version,
    /// Print the licenses and notices the binary carries.
    Licenses,
    /// `mcp install` or `mcp uninstall`.
    McpInstall(install::Options),
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Command, String> {
    let args: Vec<String> = args.into_iter().collect();
    if let Some(at) = args
        .windows(2)
        .position(|pair| pair[0] == "mcp" && (pair[1] == "install" || pair[1] == "uninstall"))
    {
        if args[at + 2..]
            .iter()
            .any(|arg| arg == "--help" || arg == "-h")
        {
            return Ok(Command::Help);
        }
        return parse_install(&args[..at], &args[at + 1..]).map(Command::McpInstall);
    }
    if args.first().is_some_and(|arg| arg == "check")
        || (args.len() > 2 && args[0] == "--dir" && args[2] == "check")
    {
        return parse_check(&args);
    }
    let mut options = Options {
        dir: PathBuf::from(".tracepanel"),
        listen: None,
        serve: None,
        otlp: None,
        idle_exit: None,
        record: None,
        llm_prices: None,
    };
    let (mut mcp, mut values, mut apps) = (false, false, false);
    let mut app_url = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = |what: &str| args.next().ok_or_else(|| format!("{arg} needs {what}"));
        match arg.as_str() {
            "--help" | "-h" => return Ok(Command::Help),
            "mcp" => mcp = true,
            "--values" => values = true,
            "--apps" => apps = true,
            "--app-url" => {
                app_url = Some(tracepanel_mcp::app_url(&value("an address")?)?);
            }
            "--version" | "-V" => return Ok(Command::Version),
            "licenses" => return Ok(Command::Licenses),
            "--dir" => options.dir = PathBuf::from(value("a directory")?),
            "--serve" => options.serve = Some(value("HOST:PORT")?),
            "--record" => options.record = Some(PathBuf::from(value("a directory")?)),
            "--llm-prices" => options.llm_prices = Some(PathBuf::from(value("a file")?)),
            "--otlp" => options.otlp = Some(value("HOST:PORT or off")?),
            "--listen" => {
                let listen = value("unix or tcp:HOST:PORT")?;
                if listen != "unix" && !listen.starts_with("tcp:") {
                    return Err(format!(
                        "--listen takes unix or tcp:HOST:PORT, not {listen}"
                    ));
                }
                options.listen = Some(listen);
            }
            "--idle-exit" => {
                let seconds = value("a number of seconds")?;
                let seconds = seconds
                    .parse()
                    .ok()
                    .filter(|seconds: &i64| *seconds > 0)
                    .ok_or_else(|| {
                        format!("--idle-exit takes a number of seconds, not {seconds}")
                    })?;
                options.idle_exit = Some(seconds);
            }
            _ => return Err(format!("unknown option {arg}")),
        }
    }
    if mcp {
        let agent = options.listen.is_some()
            || options.serve.is_some()
            || options.idle_exit.is_some()
            || options.record.is_some()
            || options.llm_prices.is_some();
        if agent {
            return Err("mcp takes only --dir, --values, --app-url and --apps".into());
        }
        return Ok(Command::Mcp {
            dir: options.dir,
            values,
            app_url,
            apps,
        });
    }
    if apps {
        return Err("--apps goes with mcp".into());
    }
    if values {
        return Err("--values goes with mcp".into());
    }
    if app_url.is_some() {
        return Err("--app-url goes with mcp".into());
    }
    Ok(Command::Run(options))
}

/// `check` and its options (`--dir` may come before it).
fn parse_check(args: &[String]) -> Result<Command, String> {
    let mut dir = PathBuf::from(".tracepanel");
    let mut request = tracepanel_mcp::check::Request {
        every: true,
        ..Default::default()
    };
    let mut github = false;
    let mut args = args.iter().filter(|arg| *arg != "check");
    while let Some(arg) = args.next() {
        let mut value = |what: &str| args.next().ok_or_else(|| format!("{arg} needs {what}"));
        match arg.as_str() {
            "--dir" => dir = PathBuf::from(value("a directory")?),
            "--query" => request.query = value("a search")?.clone(),
            "--trace" => request.trace = value("a trace id")?.clone(),
            "--budgets" => request.budgets_only = true,
            "--format" => match value("text or github")?.as_str() {
                "text" => github = false,
                "github" => github = true,
                other => return Err(format!("--format is text or github, not {other}")),
            },
            _ => return Err(format!("check doesn't take {arg}")),
        }
    }
    if !request.query.is_empty() && !request.trace.is_empty() {
        return Err("check takes --query or --trace, not both".into());
    }
    Ok(Command::Check {
        dir,
        request,
        github,
    })
}

/// A GitHub Actions workflow command's value, escaped.
fn github_escape(text: &str, property: bool) -> String {
    let text = text
        .replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A");
    if property {
        text.replace(':', "%3A").replace(',', "%2C")
    } else {
        text
    }
}

/// The verdict, printed; with `github`, an annotation per broken rule (at its place in the code when the trace says).
fn print_check(
    report: &tracepanel_mcp::check::Report,
    github: bool,
    out: &mut impl std::io::Write,
) -> std::io::Result<()> {
    writeln!(out, "{}", report.text)?;
    if github {
        for failure in &report.failures {
            let place = failure
                .place
                .as_ref()
                .map_or(String::new(), |(file, line)| {
                    format!("file={},line={line},", github_escape(file, true))
                });
            writeln!(
                out,
                "::error {place}title={}::{}",
                github_escape(&format!("Tracepanel check: {}", failure.endpoint), true),
                github_escape(&failure.text, false)
            )?;
        }
    }
    Ok(())
}

/// `mcp install` and `mcp uninstall`: `before` holds the arguments ahead of `mcp` (`--dir`), `args` starts at the subcommand.
fn parse_install(before: &[String], args: &[String]) -> Result<install::Options, String> {
    let uninstall = args[0] == "uninstall";
    let mut options = install::Options {
        uninstall,
        clients: None,
        command: None,
        force: false,
        instructions: true,
        dir: None,
        values: false,
        apps: false,
        invoked_as: None,
        http: false,
    };
    let mut args = before.iter().chain(&args[1..]);
    while let Some(arg) = args.next() {
        let mut value = |what: &str| args.next().ok_or_else(|| format!("{arg} needs {what}"));
        match arg.as_str() {
            "--client" => options.clients = Some(install::parse_clients(value("a client")?)?),
            "--no-instructions" => options.instructions = false,
            "--command" if !uninstall => {
                options.command = Some(install::split_command(value("a command")?)?);
            }
            "--force" if !uninstall => options.force = true,
            "--dir" if !uninstall => options.dir = Some(PathBuf::from(value("a directory")?)),
            "--values" if !uninstall => options.values = true,
            "--apps" if !uninstall => options.apps = true,
            "--invoked-as" if !uninstall => options.invoked_as = Some(value("a command")?.clone()),
            "--http" if !uninstall => options.http = true,
            _ => {
                return Err(format!(
                    "mcp {} doesn't take {arg}",
                    if uninstall { "uninstall" } else { "install" }
                ));
            }
        }
    }
    if options.http && options.command.is_some() {
        return Err("mcp install takes --http or --command, not both".into());
    }
    Ok(options)
}

#[tokio::main]
async fn main() -> ExitCode {
    match parse(std::env::args().skip(1)) {
        Ok(Command::Help) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::Version) => {
            println!("tracepanel-agent {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Command::Licenses) => {
            // Not print!: piped into head or a pager that quits early, it would panic on the closed pipe.
            use std::io::Write;
            let _ = std::io::stdout().write_all(tracepanel_server::LICENSES.as_bytes());
            ExitCode::SUCCESS
        }
        Ok(Command::McpInstall(options)) => {
            let (root, exe) = match (std::env::current_dir(), std::env::current_exe()) {
                (Ok(root), Ok(exe)) => (root, exe),
                (Err(error), _) | (_, Err(error)) => {
                    eprintln!("tracepanel-agent mcp: {error}");
                    return ExitCode::FAILURE;
                }
            };
            if install::run(&options, &root, &exe, &mut std::io::stdout()) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Ok(Command::Check {
            dir,
            request,
            github,
        }) => match tracepanel_mcp::check::check(&dir, &request) {
            Ok(report) => {
                let _ = print_check(&report, github, &mut std::io::stdout());
                if report.pass {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                }
            }
            Err(error) => {
                eprintln!("tracepanel-agent check: {error}");
                ExitCode::from(2)
            }
        },
        Ok(Command::Mcp {
            dir,
            values,
            app_url,
            apps,
        }) => {
            // stdout is the protocol's: nothing else is printed there.
            // The other projects' agents on this machine, asked as the console asks them, whether or not an agent
            // serves this store.
            let neighbours = tracepanel_server::neighbors::Asking::except_store(&dir);
            let mut server = tracepanel_mcp::Server::new(dir, values)
                .with_app_url(app_url)
                .with_snapshot_file(tracepanel_server::snapshot_file)
                .with_neighbours(std::sync::Arc::new(neighbours));
            if apps || apps_from_env(std::env::var(APPS_ENV).ok().as_deref()) {
                server = server.with_apps(
                    tracepanel_server::snapshot_data,
                    tracepanel_server::viewer_page,
                );
            }
            match server.serve(tokio::io::stdin(), tokio::io::stdout()).await {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("tracepanel-agent mcp: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Command::Run(options)) => match run(options).await {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("tracepanel-agent: {error}");
                if error.is::<AlreadyRuns>() {
                    ExitCode::from(ALREADY_RUNS)
                } else {
                    ExitCode::FAILURE
                }
            }
        },
        Err(error) => {
            eprintln!("tracepanel-agent: {error}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

async fn run(options: Options) -> Result<(), Box<dyn std::error::Error>> {
    let Options {
        dir,
        listen,
        serve,
        otlp,
        idle_exit,
        record,
        llm_prices,
    } = options;
    let cloud = tracepanel_sender::Config::from_env(|name| std::env::var(name).ok())?;
    std::fs::create_dir_all(&dir)?;
    let dir = dir.canonicalize()?;
    // Before the store is opened or the socket bound: agents started at the same moment (an app's workers, each
    // starting one) would take each other's socket and address files, and one would be left with clients nobody sees.
    let _lock = lock(&dir)?;
    prices(&dir, llm_prices.as_deref())?;
    let store_path = store_local::path_in(&dir);
    let addr_file = dir.join("agent.addr");
    let console_file = dir.join("console.addr");
    let otlp_file = dir.join(tracepanel_server::neighbors::OTLP_FILE);
    let running = std::fs::read_to_string(&addr_file).unwrap_or_default();
    if tracepanel_protocol::answers(running.trim()) {
        // An agent from before the lock.
        return Err(AlreadyRuns(dir).into());
    }
    // The addresses of an agent that didn't exit cleanly (killed, a reboot): nobody answers there.
    remove_all(&[&addr_file, &console_file, &otlp_file]);
    let store = Store::open(&store_path)?;
    let listener = bind(&dir, listen.as_deref()).await?;
    let address = listener.address()?;
    let otlp_wanted = otlp_address(otlp.as_deref(), std::env::var(OTLP_ENV).ok().as_deref());
    let mut activity = Activity::default();
    // Listening where other machines reach it (an app in a container): they need the token.
    // `TRACEPANEL_MCP_REMOTE=1` with a console: `/mcp` takes other machines' calls with the token, wherever it listens.
    let mcp_reached = (serve.is_some() && mcp_remote()).then(|| "/mcp".to_owned());
    let token_line = match others_reach(listen.as_deref(), serve.as_deref(), otlp_wanted.as_deref())
        .map(str::to_owned)
        .or(mcp_reached)
    {
        Some(address) => {
            let env = std::env::var(access::TOKEN_ENV).ok();
            let (token, source) = access::token(&dir, env.as_deref())?;
            activity.access = access::Access::with_token(&token);
            Some(match source {
                access::Source::Env => format!(
                    "from {} (other machines reach {address}: they send it)",
                    access::TOKEN_ENV
                ),
                access::Source::File(file) => format!(
                    "{} (other machines reach {address}: they send it)",
                    file.display()
                ),
            })
        }
        None => None,
    };
    activity.touch();

    let (queue, frames) = sync_channel::<Message>(QUEUE);
    if let Some(record) = &record {
        std::fs::create_dir_all(record)?;
    }
    let cloud_line = cloud
        .as_ref()
        .map(|cloud| format!("{} ({})", cloud.url, cloud.environment));
    // Batches wait here while the cloud can't take them, for this agent or the next one.
    let sender = match cloud {
        Some(cloud) => Some(Sender::start(
            cloud,
            dir.join("cloud"),
            tracepanel_sender::Options::default(),
        )?),
        None => None,
    };
    // A migrate command's trace makes its app's unapplied migrations what they are after it.
    let about = activity.about.clone();
    let writer =
        std::thread::spawn(move || write(store, &frames, record.as_deref(), sender, &about));
    let sender = queue.clone();
    let sink: Sink = Arc::new(move |batch: Batch| enqueue(&sender, batch));

    // The agent says whose it is on its OTLP port: another project's agent that wants the same one names it.
    let project = tracepanel_server::neighbors::project(&dir.to_string_lossy());
    let OtlpStart {
        task: otlp,
        url: otlp_url,
        missed: otlp_missed,
    } = match &otlp_wanted {
        Some(addr) => start_otlp(addr, &otlp_file, &sink, &activity, project).await?,
        None => OtlpStart::default(),
    };
    let server = tokio::spawn({
        let activity = activity.clone();
        let sink = sink.clone();
        async move { tracepanel_protocol::serve(listener, sink, activity).await }
    });
    let (console, registration, mcp) = match serve {
        Some(addr) => {
            let started = start_console(&addr, &dir, &store_path, &console_file, &activity, &sink);
            let (url, task, registration, mcp) = started.await?;
            (Some((url, task)), registration, Some(mcp))
        }
        None => (None, None, None),
    };
    std::fs::write(&addr_file, format!("{address}\n"))?;
    println!("tracepanel-agent {}", env!("CARGO_PKG_VERSION"));
    println!("  store    {}", store_path.display());
    println!("  traces   {address}");
    if let Some((url, _)) = &console {
        println!("  console  {url}");
    }
    if let Some(mcp) = &mcp {
        println!("  mcp      {mcp}");
    }
    if let Some(url) = &otlp_url {
        println!("  otlp     {url}");
    }
    if let Some(cloud) = &cloud_line {
        println!("  cloud    {cloud}");
    }
    if let Some(token) = &token_line {
        println!("  token    {token}");
    }
    match idle_exit {
        Some(seconds) => println!("Ctrl-C stops it; it exits after {seconds} s unused"),
        None => println!("Ctrl-C stops it"),
    }
    if let Some(missed) = otlp_missed {
        let own = console.as_ref().map(|(url, _)| url.clone());
        say_otlp_missed(missed, own.unwrap_or_default()).await;
    }

    tokio::select! {
        result = server => { result??; }
        () = stopped() => {}
        () = idle(&activity, idle_exit) => { println!("tracepanel-agent: idle, exiting"); }
    }
    if let Some((_, console)) = console {
        console.abort();
    }
    if let Some(otlp) = otlp {
        otlp.abort();
    }
    // What was received gets written before exiting.
    let _ = queue.send(Message::Stop);
    let _ = writer.join();
    drop(registration);
    remove_all(&[&addr_file, &console_file, &otlp_file]);
    if let Some(socket) = address.strip_prefix("unix:") {
        let _ = std::fs::remove_file(socket);
    }
    Ok(())
}

/// The store's lock, held until the agent exits; `AlreadyRuns` while another agent holds it. A file system without
/// locks (some network ones) is said and gone without.
fn lock(dir: &Path) -> Result<Option<std::fs::File>, Box<dyn std::error::Error>> {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(LOCK_FILE))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Err(AlreadyRuns(dir.to_path_buf()).into()),
        Err(std::fs::TryLockError::Error(error))
            if error.kind() == std::io::ErrorKind::Unsupported =>
        {
            eprintln!(
                "tracepanel-agent: can't lock {}: {error}",
                dir.join(LOCK_FILE).display()
            );
            Ok(None)
        }
        Err(std::fs::TryLockError::Error(error)) => Err(error.into()),
    }
}

/// A short path in the temp directory, one per store directory: a unix socket's path is limited to ~100 bytes,
/// which a project's own directory may not leave room for.
#[cfg(unix)]
fn socket_path(dir: &Path) -> PathBuf {
    let digest = Sha1::digest(dir.as_os_str().as_encoded_bytes());
    let hex: String = digest
        .iter()
        .take(6)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    std::env::temp_dir().join(format!("tracepanel-{hex}.sock"))
}

/// Removes these files, the ones that are there.
fn remove_all(files: &[&Path]) {
    for file in files {
        let _ = std::fs::remove_file(file);
    }
}

type OtlpTask = tokio::task::JoinHandle<std::io::Result<()>>;
type ConsoleTask = tokio::task::JoinHandle<()>;

/// What came of the OTLP port the agent wants.
#[derive(Default)]
struct OtlpStart {
    /// Serving it, or waiting for it to free.
    task: Option<OtlpTask>,
    url: Option<String>,
    /// Why it isn't served yet.
    missed: Option<tracepanel_server::Otlp>,
}

/// Binds the OTLP port and serves it. Where that fails, says so in the console and keeps trying.
async fn start_otlp(
    addr: &str,
    otlp_file: &Path,
    sink: &Sink,
    activity: &Activity,
    project: String,
) -> std::io::Result<OtlpStart> {
    match tokio::net::TcpListener::bind(addr).await {
        Ok(listener) => Ok(OtlpStart {
            url: Some(format!("http://{}", took_otlp(&listener, otlp_file)?)),
            task: Some(tokio::spawn(tracepanel_otlp::serve(
                listener,
                sink.clone(),
                activity.clone(),
                project,
            ))),
            missed: None,
        }),
        Err(error) => {
            let taken = error.kind() == std::io::ErrorKind::AddrInUse;
            let missed = tracepanel_server::Otlp {
                address: addr.to_owned(),
                serving: false,
                error: Some(error.to_string()),
                taken,
                free: if taken { free_after(addr).await } else { None },
            };
            tracepanel_server::otlp(missed.clone());
            // Its holder may go (another project's agent stopped): this one takes the port then.
            let task = tokio::spawn(retry_otlp(
                addr.to_owned(),
                otlp_file.to_owned(),
                sink.clone(),
                activity.clone(),
                project,
            ));
            Ok(OtlpStart {
                task: Some(task),
                url: None,
                missed: Some(missed),
            })
        }
    }
}

/// Says why OTLP isn't served. Once the SDKs have the address: asking the neighbours takes a moment.
async fn say_otlp_missed(missed: tracepanel_server::Otlp, own: String) {
    let holder = if missed.taken {
        let address = missed.address.clone();
        tokio::task::spawn_blocking(move || {
            tracepanel_server::neighbors::holding_otlp(&address, &own)
        })
        .await
        .unwrap_or(OtlpHolder::Other)
    } else {
        OtlpHolder::Other
    };
    eprintln!("tracepanel-agent: {}", otlp_missed_line(&missed, &holder));
}

/// The first of the agent's addresses other machines reach (`--listen tcp:`, `--serve`, OTLP), if any.
fn others_reach<'a>(
    listen: Option<&'a str>,
    serve: Option<&'a str>,
    otlp: Option<&'a str>,
) -> Option<&'a str> {
    [
        listen.and_then(|listen| listen.strip_prefix("tcp:")),
        serve,
        otlp,
    ]
    .into_iter()
    .flatten()
    .find(|address| access::reaches_others(address))
}

/// Serves the console on `addr`, with the MCP server at `/mcp`, and writes where to find it: its URL, its task, this
/// agent's entry among its neighbours (removed as it goes) and the MCP server's line for the output.
async fn start_console(
    addr: &str,
    dir: &Path,
    store_path: &Path,
    console_file: &Path,
    activity: &Activity,
    sink: &Sink,
) -> std::io::Result<(String, ConsoleTask, Option<Registration>, String)> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let reader = store_local::Reader::new(store_path);
    let url = format!("http://{}/", listener.local_addr()?);
    // Where an app's own console (Django's /__tracepanel__/) sends its API calls.
    std::fs::write(console_file, format!("{url}\n"))?;
    // Where the agents of other projects on this machine find it, to ask which of its traces answered their
    // apps' calls.
    let token = tracepanel_server::neighbors::token();
    tracepanel_server::identify(token.clone(), url.clone());
    let registration = tracepanel_server::neighbors::register(dir, &url, &token).ok();
    // Other machines call `/mcp` with the agent's token (`agent.token`), as the console, when
    // `TRACEPANEL_MCP_REMOTE=1` opens it to them.
    let mcp_token = mcp_remote()
        .then(|| activity.access.token().map(str::to_owned))
        .flatten();
    let mut mcp_line = format!("{url}mcp");
    if mcp_token.is_some() {
        mcp_line += " (other machines too, with the agent's token)";
    }
    let mcp = tracepanel_mcp::Server::new(dir.to_path_buf(), false)
        .with_snapshot_file(tracepanel_server::snapshot_file)
        .with_neighbours(std::sync::Arc::new(
            tracepanel_server::neighbors::Asking::except_console(&url),
        ))
        .with_apps(
            tracepanel_server::snapshot_data,
            tracepanel_server::viewer_page,
        );
    let mcp = tracepanel_mcp::http::router(mcp, mcp_token);
    let task = tokio::spawn(serve_console(
        listener,
        reader,
        activity.clone(),
        sink.clone(),
        mcp,
        served_name(addr),
    ));
    Ok((url, task, registration, mcp_line))
}

/// `TRACEPANEL_MCP_REMOTE=1`: other machines may call `/mcp` too, with the agent's token.
fn mcp_remote() -> bool {
    apps_from_env(
        std::env::var(tracepanel_mcp::http::REMOTE_ENV)
            .ok()
            .as_deref(),
    )
}

/// The host name of `--serve HOST:PORT`, which browsers may then send as `Host` (an IP address or `localhost` they may
/// send anyway).
fn served_name(addr: &str) -> Vec<String> {
    let host = addr.rsplit_once(':').map_or(addr, |(host, _)| host);
    if host.is_empty() || host.starts_with('[') || host.parse::<std::net::IpAddr>().is_ok() {
        Vec::new()
    } else {
        vec![host.to_owned()]
    }
}

/// The listener SDKs connect to: `tcp:HOST:PORT`, else a unix socket where there are any, else TCP on a free port.
async fn bind(dir: &Path, listen: Option<&str>) -> std::io::Result<Listener> {
    if let Some(addr) = listen.and_then(|listen| listen.strip_prefix("tcp:")) {
        return Listener::tcp(addr).await;
    }
    #[cfg(unix)]
    {
        let socket = socket_path(dir);
        // A socket left by an agent that didn't exit cleanly.
        let _ = std::fs::remove_file(&socket);
        Listener::unix(&socket)
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Listener::tcp("127.0.0.1:0").await
    }
}

/// Resolves once nothing has used the agent for `seconds` (never without a limit): an agent an SDK started.
async fn idle(activity: &Activity, seconds: Option<i64>) {
    let Some(seconds) = seconds else {
        return std::future::pending().await;
    };
    let check = std::time::Duration::from_secs((seconds as u64 / 4).clamp(1, 30));
    loop {
        tokio::time::sleep(check).await;
        if activity.idle_seconds() >= seconds {
            return;
        }
    }
}

/// The OTLP port taken: its `HOST:PORT` goes to `otlp.addr` and the console's API. A port in use (another project's
/// agent, a collector of the developer's own) is said and tried again later (`retry_otlp`): the SDKs' traces matter
/// more.
fn took_otlp(listener: &tokio::net::TcpListener, file: &Path) -> std::io::Result<String> {
    let address = listener.local_addr()?.to_string();
    std::fs::write(file, format!("http://{address}\n"))?;
    tracepanel_server::otlp(tracepanel_server::Otlp {
        address: address.clone(),
        serving: true,
        error: None,
        taken: false,
        free: None,
    });
    Ok(address)
}

/// How often an agent with no OTLP tries its port again.
const OTLP_RETRY: Duration = Duration::from_secs(10);

/// `OTLP_RETRY`, or as many milliseconds as `TRACEPANEL_OTLP_RETRY_MS` says (the tests' own, not documented).
fn otlp_retry() -> Duration {
    std::env::var("TRACEPANEL_OTLP_RETRY_MS")
        .ok()
        .and_then(|ms| ms.trim().parse().ok())
        .map_or(OTLP_RETRY, Duration::from_millis)
}

/// Tries `addr` every `otlp_retry()` until it is free (its holder gone), then serves OTLP/HTTP there, into the same
/// queue as the SDKs' traces, until the task is dropped.
async fn retry_otlp(
    addr: String,
    file: PathBuf,
    sink: tracepanel_protocol::Sink,
    activity: Activity,
    project: String,
) -> std::io::Result<()> {
    let every = otlp_retry();
    loop {
        tokio::time::sleep(every).await;
        if let Ok(listener) = tokio::net::TcpListener::bind(&addr).await {
            let address = took_otlp(&listener, &file)?;
            eprintln!("tracepanel-agent: OTLP on http://{address} now: the port is free again");
            return tracepanel_otlp::serve(listener, sink, activity, project).await;
        }
    }
}

/// How many ports after a taken one are tried for a free one to suggest.
const FREE_TRIES: u16 = 20;

/// A free `HOST:PORT` after the port of `addr`, on its host: where this project's apps can send OTLP instead.
async fn free_after(addr: &str) -> Option<String> {
    let (host, port) = addr.rsplit_once(':')?;
    let port: u16 = port.parse().ok()?;
    for next in (1..=FREE_TRIES).filter_map(|step| port.checked_add(step)) {
        let candidate = format!("{host}:{next}");
        if tokio::net::TcpListener::bind(&candidate).await.is_ok() {
            return Some(candidate);
        }
    }
    None
}

/// The log line of an agent that takes no OTLP: why, and for a taken port, what this project's apps do instead.
fn otlp_missed_line(missed: &tracepanel_server::Otlp, holder: &OtlpHolder) -> String {
    let address = &missed.address;
    let error = missed.error.as_deref().unwrap_or("not served");
    if !missed.taken {
        return format!("no OTLP on {address}: {error}");
    }
    let by = match holder {
        OtlpHolder::Agent(project) => format!("the agent of {project}"),
        OtlpHolder::OlderAgent => "an older Tracepanel agent".to_owned(),
        OtlpHolder::Other => "another program".to_owned(),
    };
    match &missed.free {
        Some(free) => format!(
            "no OTLP on {address}: it is taken by {by}. Set {OTLP_ENV}={free} for this project's apps and point \
             its OTLP exporters there"
        ),
        None => format!(
            "no OTLP on {address}: it is taken by {by}. Set {OTLP_ENV} to a free HOST:PORT for this project's \
             apps and point its OTLP exporters there"
        ),
    }
}

async fn serve_console(
    listener: tokio::net::TcpListener,
    reader: store_local::Reader,
    activity: Activity,
    sink: tracepanel_protocol::Sink,
    mcp: axum::Router,
    names: Vec<String>,
) {
    // The console takes a page's browser traces too, on its own address (a dev server proxies it to the page).
    let served =
        tracepanel_server::serve_on(listener, reader, activity, Some(sink), Some(mcp), names);
    if let Err(error) = served.await {
        eprintln!("tracepanel-agent: console stopped: {error}");
    }
}

fn enqueue(queue: &SyncSender<Message>, batch: Batch) {
    let full = matches!(
        queue.try_send(Message::Batch(batch)),
        Err(TrySendError::Full(_))
    );
    if full && DROPPED.fetch_add(1, Ordering::Relaxed) == 0 {
        eprintln!(
            "tracepanel-agent: the writer is behind: frames are being dropped (counted at exit)"
        );
    }
}

fn write(
    mut store: Store,
    frames: &Receiver<Message>,
    record: Option<&Path>,
    sender: Option<Sender>,
    about: &tracepanel_protocol::about::About,
) {
    let mut written: u64 = 0;
    while let Ok(message) = frames.recv() {
        let Message::Batch(batch) = message else {
            // Stop: drain what is queued, then exit.
            while let Ok(Message::Batch(batch)) = frames.try_recv() {
                written += write_batch(&mut store, &batch, record, sender.as_ref(), about);
            }
            break;
        };
        written += write_batch(&mut store, &batch, record, sender.as_ref(), about);
    }
    match DROPPED.load(Ordering::Relaxed) {
        0 => println!("tracepanel-agent: {written} traces written"),
        dropped => println!("tracepanel-agent: {written} traces written, {dropped} frames dropped"),
    }
    if let Some(sender) = sender {
        let report = sender.stop();
        println!(
            "tracepanel-agent: {} traces sent to the cloud, {} dropped, {} waiting to be sent",
            report.sent, report.dropped, report.spooled
        );
    }
}

fn write_batch(
    store: &mut Store,
    batch: &Batch,
    record: Option<&Path>,
    sender: Option<&Sender>,
    about: &tracepanel_protocol::about::About,
) -> u64 {
    if let Some(max_traces) = batch.max_traces {
        store.max_traces = max_traces;
    }
    match batch.decode() {
        Ok(mut traces) => {
            if let Some(record) = record {
                save(record, &traces);
            }
            for received in &mut traces {
                tracepanel_analysis::apply(received, &batch.thresholds);
            }
            // As kept here, issues and all; the sender strips what stays local.
            if let Some(sender) = sender {
                for received in &traces {
                    sender.offer(received.doc.clone());
                }
            }
            let written = write_traces(store, &traces);
            // Once stored: the console links the app's migrations to the trace.
            let now = tracepanel_protocol::live::now_us();
            for received in &traces {
                about.migrated(&received.trace, now);
            }
            written
        }
        Err(error) => {
            eprintln!("tracepanel-agent: undecodable frame: {error}");
            0
        }
    }
}

/// Traces as an SDK sent them (`--record`): what `schema/examples` is made of.
fn save(dir: &Path, traces: &[Received]) {
    for received in traces {
        let pretty = serde_json::from_str::<serde_json::Value>(&received.doc)
            .and_then(|doc| serde_json::to_string_pretty(&doc));
        let path = dir.join(format!("{}.json", received.trace.id));
        if let Err(error) = pretty
            .map_err(std::io::Error::other)
            .and_then(|text| std::fs::write(&path, text + "\n"))
        {
            eprintln!("tracepanel-agent: can't record {}: {error}", path.display());
        }
    }
}

fn write_traces(store: &mut Store, traces: &[Received]) -> u64 {
    match store.write(traces) {
        Ok(()) => traces.len() as u64,
        Err(error) => {
            eprintln!("tracepanel-agent: store write failed: {error}");
            0
        }
    }
}

#[cfg(unix)]
async fn stopped() {
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .expect("SIGTERM handler");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate.recv() => {}
    }
}

#[cfg(not(unix))]
async fn stopped() {
    let _ = tokio::signal::ctrl_c().await;
}

/// The LLM prices the costs are estimated with: the built-in ones, under the file asked for or the store's own.
fn prices(dir: &Path, asked: Option<&Path>) -> Result<(), String> {
    let path = asked.map_or_else(|| dir.join(LLM_PRICES), Path::to_owned);
    let table = match std::fs::read_to_string(&path) {
        Ok(table) => table,
        Err(error) if asked.is_some() => return Err(format!("{}: {error}", path.display())),
        Err(_) => return Ok(()),
    };
    tracepanel_analysis::llm::set_prices(&table)
        .map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn the_name_given_to_serve() {
        assert_eq!(
            served_name("devbox.lan:7702"),
            vec!["devbox.lan".to_owned()]
        );
        assert_eq!(served_name("localhost:0"), vec!["localhost".to_owned()]);
        assert_eq!(served_name("127.0.0.1:0"), Vec::<String>::new());
        assert_eq!(served_name("0.0.0.0:7702"), Vec::<String>::new());
        assert_eq!(served_name("[::1]:7702"), Vec::<String>::new());
    }

    #[test]
    fn the_command_line() {
        assert_eq!(
            parse(args(
                "--dir .tp --serve 127.0.0.1:0 --idle-exit 1800 --listen tcp:127.0.0.1:0 --otlp 0.0.0.0:4318"
            )),
            Ok(Command::Run(Options {
                dir: PathBuf::from(".tp"),
                listen: Some("tcp:127.0.0.1:0".into()),
                serve: Some("127.0.0.1:0".into()),
                otlp: Some("0.0.0.0:4318".into()),
                idle_exit: Some(1800),
                record: None,
                llm_prices: None,
            }))
        );
        assert_eq!(
            parse(args("")),
            Ok(Command::Run(Options {
                dir: PathBuf::from(".tracepanel"),
                listen: None,
                serve: None,
                otlp: None,
                idle_exit: None,
                record: None,
                llm_prices: None,
            }))
        );
        assert_eq!(
            parse(args("--otlp off")),
            Ok(Command::Run(Options {
                dir: PathBuf::from(".tracepanel"),
                listen: None,
                serve: None,
                otlp: Some("off".into()),
                idle_exit: None,
                record: None,
                llm_prices: None,
            }))
        );
        assert_eq!(
            parse(args("--llm-prices prices.json")),
            Ok(Command::Run(Options {
                dir: PathBuf::from(".tracepanel"),
                listen: None,
                serve: None,
                otlp: None,
                idle_exit: None,
                record: None,
                llm_prices: Some(PathBuf::from("prices.json")),
            }))
        );
        assert_eq!(parse(args("--help")), Ok(Command::Help));
        assert_eq!(parse(args("-V")), Ok(Command::Version));
        assert_eq!(parse(args("licenses")), Ok(Command::Licenses));
        // tracepanel's CLI puts --dir first.
        assert_eq!(
            parse(args("--dir .tp mcp --values")),
            Ok(Command::Mcp {
                dir: PathBuf::from(".tp"),
                values: true,
                apps: false,
                app_url: None,
            })
        );
        assert_eq!(
            parse(args("mcp")),
            Ok(Command::Mcp {
                dir: PathBuf::from(".tracepanel"),
                values: false,
                apps: false,
                app_url: None,
            })
        );
        assert_eq!(
            parse(args("mcp --apps")),
            Ok(Command::Mcp {
                dir: PathBuf::from(".tracepanel"),
                values: false,
                app_url: None,
                apps: true,
            })
        );
        assert_eq!(parse(args("--apps")), Err("--apps goes with mcp".into()));
        assert!(apps_from_env(Some("1")) && apps_from_env(Some("true")));
        assert!(!apps_from_env(None) && !apps_from_env(Some("0")) && !apps_from_env(Some("")));
        assert_eq!(
            parse(args("mcp --app-url http://localhost:8000/")),
            Ok(Command::Mcp {
                dir: PathBuf::from(".tracepanel"),
                values: false,
                apps: false,
                app_url: Some("http://localhost:8000".into()),
            })
        );
    }

    #[test]
    fn check_for_ci() {
        let check = |line: &str| match parse(args(line)) {
            Ok(Command::Check {
                dir,
                request,
                github,
            }) => Ok((
                dir,
                request.query,
                request.trace,
                request.budgets_only,
                request.every,
                github,
            )),
            Ok(other) => panic!("{other:?}"),
            Err(error) => Err(error),
        };
        assert_eq!(
            check("check"),
            Ok((
                PathBuf::from(".tracepanel"),
                String::new(),
                String::new(),
                false,
                true,
                false
            ))
        );
        assert_eq!(
            check("--dir .tp check --budgets --format github --query route:/api/*"),
            Ok((
                PathBuf::from(".tp"),
                "route:/api/*".into(),
                String::new(),
                true,
                true,
                true
            ))
        );
        assert_eq!(
            check("check --format json"),
            Err("--format is text or github, not json".into())
        );
        assert_eq!(
            check("check --query a --trace b"),
            Err("check takes --query or --trace, not both".into())
        );
        assert_eq!(
            check("check --values"),
            Err("check doesn't take --values".into())
        );
    }

    #[test]
    fn github_annotations() {
        let report = tracepanel_mcp::check::Report {
            pass: false,
            text: "FAIL  GET /: 1 of 2 rules broken".into(),
            structured: serde_json::Value::Null,
            failures: vec![
                tracepanel_mcp::check::Failure {
                    endpoint: "GET /".into(),
                    text: "new issue: N+1: 50 similar queries · SELECT auth_user at blog/views.py:28 in post_list".into(),
                    place: Some(("blog/views.py".into(), 28)),
                },
                tracepanel_mcp::check::Failure {
                    endpoint: "GET /".into(),
                    text: "sql 151 > 10 (budget GET /), 100%".into(),
                    place: None,
                },
            ],
        };
        let mut out = Vec::new();
        print_check(&report, true, &mut out).unwrap();

        assert_eq!(
            String::from_utf8(out).unwrap(),
            "FAIL  GET /: 1 of 2 rules broken
::error file=blog/views.py,line=28,title=Tracepanel check%3A GET /::new issue: N+1: 50 similar queries · SELECT auth_user at blog/views.py:28 in post_list
::error title=Tracepanel check%3A GET /::sql 151 > 10 (budget GET /), 100%25
"
        );
    }

    #[test]
    fn mcp_install_and_uninstall() {
        let mut line =
            args("mcp install --client cursor,codex --force --no-instructions --command");
        line.push("uv run tracepanel mcp".into());
        assert_eq!(
            parse(line),
            Ok(Command::McpInstall(install::Options {
                uninstall: false,
                clients: Some(vec![install::Client::Cursor, install::Client::Codex]),
                command: Some(vec![
                    "uv".into(),
                    "run".into(),
                    "tracepanel".into(),
                    "mcp".into()
                ]),
                force: true,
                instructions: false,
                dir: None,
                values: false,
                apps: false,
                invoked_as: None,
                http: false,
            }))
        );
        // --dir before mcp, as tracepanel's CLI puts it, goes into the command.
        assert_eq!(
            parse(args("--dir .tp mcp install --values")),
            Ok(Command::McpInstall(install::Options {
                uninstall: false,
                clients: None,
                command: None,
                force: false,
                instructions: true,
                dir: Some(PathBuf::from(".tp")),
                values: true,
                apps: false,
                invoked_as: None,
                http: false,
            }))
        );
        // An SDK's CLI says how it was run, for the hints install prints.
        let mut line = args("mcp install --invoked-as");
        line.push("npx @tracepanel/js mcp install".into());
        assert_eq!(
            parse(line),
            Ok(Command::McpInstall(install::Options {
                uninstall: false,
                clients: None,
                command: None,
                force: false,
                instructions: true,
                dir: None,
                values: false,
                apps: false,
                invoked_as: Some("npx @tracepanel/js mcp install".into()),
                http: false,
            }))
        );
        assert_eq!(
            parse(args("mcp uninstall --client all")),
            Ok(Command::McpInstall(install::Options {
                uninstall: true,
                clients: Some(vec![
                    install::Client::Claude,
                    install::Client::Cursor,
                    install::Client::Vscode,
                    install::Client::Codex,
                ]),
                command: None,
                force: false,
                instructions: true,
                dir: None,
                values: false,
                apps: false,
                invoked_as: None,
                http: false,
            }))
        );

        assert_eq!(
            parse(args("mcp install --http --values")),
            Ok(Command::McpInstall(install::Options {
                uninstall: false,
                clients: None,
                command: None,
                force: false,
                instructions: true,
                dir: None,
                values: true,
                apps: false,
                invoked_as: None,
                http: true,
            }))
        );
        assert_eq!(
            parse(args("mcp install --http --command x")),
            Err("mcp install takes --http or --command, not both".into())
        );
        assert_eq!(
            parse(args("mcp uninstall --http")),
            Err("mcp uninstall doesn't take --http".into())
        );

        assert_eq!(
            parse(args("mcp uninstall --force")),
            Err("mcp uninstall doesn't take --force".into())
        );
        assert_eq!(
            parse(args("mcp install --serve 127.0.0.1:0")),
            Err("mcp install doesn't take --serve".into())
        );
        assert_eq!(parse(args("mcp install --help")), Ok(Command::Help));
        assert_eq!(
            parse(args("mcp install --client")),
            Err("--client needs a client".into())
        );
    }

    #[test]
    fn otlp_from_the_flag_else_the_environment_else_the_default() {
        assert_eq!(otlp_address(None, None), Some("127.0.0.1:4318".into()));
        assert_eq!(
            otlp_address(None, Some("127.0.0.1:4319")),
            Some("127.0.0.1:4319".into())
        );
        assert_eq!(otlp_address(None, Some("off")), None);
        // Set to nothing: as if unset.
        assert_eq!(otlp_address(None, Some(" ")), Some("127.0.0.1:4318".into()));

        // The flag wins, either way.
        assert_eq!(
            otlp_address(Some("0.0.0.0:4320"), Some("127.0.0.1:4319")),
            Some("0.0.0.0:4320".into())
        );
        assert_eq!(otlp_address(Some("off"), Some("127.0.0.1:4319")), None);
        assert_eq!(
            otlp_address(Some("127.0.0.1:4319"), Some("off")),
            Some("127.0.0.1:4319".into())
        );
    }

    #[test]
    fn a_taken_otlp_port_says_whose_and_what_to_set() {
        let taken = tracepanel_server::Otlp {
            address: "127.0.0.1:4318".into(),
            serving: false,
            error: Some("Address already in use (os error 48)".into()),
            taken: true,
            free: Some("127.0.0.1:4319".into()),
        };

        assert_eq!(
            otlp_missed_line(&taken, &OtlpHolder::Agent("shop".into())),
            "no OTLP on 127.0.0.1:4318: it is taken by the agent of shop. Set TRACEPANEL_OTLP=127.0.0.1:4319 for \
             this project's apps and point its OTLP exporters there"
        );
        assert_eq!(
            otlp_missed_line(&taken, &OtlpHolder::Other),
            "no OTLP on 127.0.0.1:4318: it is taken by another program. Set TRACEPANEL_OTLP=127.0.0.1:4319 for \
             this project's apps and point its OTLP exporters there"
        );
        assert_eq!(
            otlp_missed_line(&taken, &OtlpHolder::OlderAgent),
            "no OTLP on 127.0.0.1:4318: it is taken by an older Tracepanel agent. Set TRACEPANEL_OTLP=127.0.0.1:4319 \
             for this project's apps and point its OTLP exporters there"
        );
        assert_eq!(
            otlp_missed_line(
                &tracepanel_server::Otlp {
                    address: "10.9.9.9:4318".into(),
                    serving: false,
                    error: Some("Can't assign requested address (os error 49)".into()),
                    taken: false,
                    free: None,
                },
                &OtlpHolder::Other
            ),
            "no OTLP on 10.9.9.9:4318: Can't assign requested address (os error 49)"
        );
    }

    #[test]
    fn mistakes_say_what_is_wrong() {
        assert_eq!(
            parse(args("--serve")),
            Err("--serve needs HOST:PORT".into())
        );
        assert_eq!(
            parse(args("--listen udp:1")),
            Err("--listen takes unix or tcp:HOST:PORT, not udp:1".into())
        );
        assert_eq!(
            parse(args("--idle-exit soon")),
            Err("--idle-exit takes a number of seconds, not soon".into())
        );
        assert_eq!(
            parse(args("--idle-exit 0")),
            Err("--idle-exit takes a number of seconds, not 0".into())
        );
        assert_eq!(
            parse(args("--colour")),
            Err("unknown option --colour".into())
        );
        assert_eq!(
            parse(args("mcp --serve 127.0.0.1:0")),
            Err("mcp takes only --dir, --values, --app-url and --apps".into())
        );
        assert_eq!(
            parse(args("--values")),
            Err("--values goes with mcp".into())
        );
        assert_eq!(
            parse(args("mcp --app-url http://example.com")),
            Err(
                "--app-url is the app on this machine (localhost, 127.0.0.1 or [::1]), not example.com".into()
            )
        );
    }

    #[test]
    fn llm_prices_from_the_store_or_the_file_asked_for() {
        let dir = std::env::temp_dir().join(format!("tracepanel-prices-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("missing.json");

        // No file of the store's: the built-in prices.
        assert_eq!(prices(&dir, None), Ok(()));
        assert!(
            prices(&dir, Some(&missing))
                .unwrap_err()
                .starts_with(&missing.display().to_string())
        );

        std::fs::write(dir.join(LLM_PRICES), "{").unwrap();
        assert!(
            prices(&dir, None)
                .unwrap_err()
                .contains("llm-prices.json: not JSON")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
