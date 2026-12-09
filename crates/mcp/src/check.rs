//! A verdict on what the app did: `PASS` or `FAIL`, then a line per rule with its numbers. The rules: the project's
//! budgets (`budgets`), the baseline `baseline_save` keeps in the store's directory (local, not in git), and without
//! either, no errors and no new issues since the endpoint's previous trace. The MCP tool `check` and the CLI's
//! `tracepanel-agent check` (for CI) share it.

use crate::budgets::{Budgets, Limits, Rules, Target};
use crate::compact::{self, int, text};
use crate::split;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use tracepanel_store_local::{ReadError, Reader, search};

/// The baseline's file, in the store's directory.
pub const BASELINE: &str = "baseline.json";
/// Traces a check or a baseline reads, at most.
const TRACES: i64 = 500;
/// Traces a baseline reads the issues of, per endpoint.
const ISSUE_TRACES: usize = 20;
/// Traces a baseline takes per endpoint, the latest: older ones may be of code that has changed since.
const BASELINE_TRACES: usize = 10;
/// Slower than the baseline's p50 by this factor, and by `SLOWER_US` at least, is worse: one request's time varies
/// (the first after a restart is often twice as slow), a regression worth a FAIL doesn't hide in that.
const SLOWER: f64 = 2.0;
const SLOWER_US: f64 = 50_000.0;

/// What to check, and against what.
#[derive(Debug, Default, PartialEq)]
pub struct Request {
    /// The traces: a search; each endpoint's newest one, or all with `every`.
    pub query: String,
    /// One trace, by its id, in place of `query`.
    pub trace: String,
    /// The rules, in place of the project's budgets and baseline.
    pub rules: Option<Limits>,
    /// The budgets alone, which must be there: no baseline (CI has none).
    pub budgets_only: bool,
    /// Every trace that matches, not only each endpoint's newest.
    pub every: bool,
}

/// A rule broken: what, and where in the code when the trace says.
#[derive(Debug, PartialEq)]
pub struct Failure {
    pub endpoint: String,
    pub text: String,
    /// `(file, line)`.
    pub place: Option<(String, u32)>,
}

/// The verdict.
#[derive(Debug)]
pub struct Report {
    pub pass: bool,
    pub text: String,
    pub structured: Value,
    pub failures: Vec<Failure>,
}

fn read_error(error: ReadError) -> String {
    match error {
        ReadError::Search(message) => message,
        ReadError::Store(error) => format!("the store can't be read: {error}"),
    }
}

/// Why `dir` has no traces to read: no store yet, or only an older agent's. A store's file is named by its format
/// (`traces.v25.sqlite3`): an agent of an older format keeps writing its own file while it runs, which this one
/// doesn't read.
pub(crate) fn no_store(dir: &Path) -> String {
    let ours = env!("CARGO_PKG_VERSION");
    match (older_store(dir), running_agent(dir)) {
        (Some(file), Some(version)) => {
            let version = version.map_or_else(String::new, |version| format!(" ({version})"));
            format!(
                "No traces in this version's store: an older Tracepanel agent{version} runs on {}, writing {file}, \
                 which this one ({ours}) doesn't read. Stop it (or the app that started it) and start the app with \
                 this version, or give that app a store of its own.",
                dir.display()
            )
        }
        (Some(file), None) => format!(
            "No traces yet in this version's store: {} has only {file}, an older Tracepanel agent's. Run the app with \
             this version ({ours}) and make a request.",
            dir.display()
        ),
        _ => format!(
            "No traces yet: {} has no store. Run the app with Tracepanel and make a request.",
            dir.display()
        ),
    }
}

/// The newest store file in `dir` of a format before this agent's, by name.
fn older_store(dir: &Path) -> Option<String> {
    let ours: u32 = tracepanel_store_local::version().parse().ok()?;
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let format: u32 = name
                .strip_prefix("traces.v")?
                .strip_suffix(".sqlite3")?
                .parse()
                .ok()?;
            (format < ours).then_some((format, name))
        })
        .max()
        .map(|(_, name)| name)
}

/// The agent serving `dir`'s console (`console.addr`), if one answers: with its version, which an agent says from
/// 0.16 on (`api/app`).
fn running_agent(dir: &Path) -> Option<Option<String>> {
    let url = std::fs::read_to_string(dir.join("console.addr")).ok()?;
    let url = url.trim().replace("://0.0.0.0:", "://127.0.0.1:");
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_millis(400)))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .new_agent();
    let mut response = agent
        .get(format!("{}/api/app", url.trim_end_matches('/')))
        .call()
        .ok()?;
    if response.status() != 200 {
        return Some(None);
    }
    let text = response
        .body_mut()
        .with_config()
        .limit(1 << 16)
        .read_to_string()
        .ok();
    let version = text
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|about| about["agent"].as_str().map(str::to_owned));
    Some(version)
}

fn document(reader: &Reader, id: &str) -> Result<Value, String> {
    let raw = reader
        .get_trace(id)
        .map_err(|error| read_error(ReadError::Store(error)))?
        .ok_or_else(|| format!("No trace {id}: find_traces lists the recent ones."))?;
    serde_json::from_str(&raw).map_err(|error| format!("trace {id} can't be read: {error}"))
}

/// What a check calls a trace's endpoint or task: `GET /api/orders/{id}`, `task send_digest`.
fn label(kind: &str, method: &str, route: &str, path: &str, name: &str) -> String {
    if kind == "http" && !method.is_empty() {
        let route = if route.is_empty() { path } else { route };
        format!("{method} {route}")
    } else {
        format!("{kind} {name}")
    }
}

/// The label of a row of a trace search.
fn row_label(row: &Value) -> String {
    label(
        text(row, "kind"),
        text(row, "method"),
        text(row, "route"),
        text(row, "path"),
        text(row, "name"),
    )
}

fn target(doc: &Value) -> Target<'_> {
    let attrs = &doc["attrs"];
    Target {
        kind: text(doc, "kind"),
        method: text(attrs, "http.method"),
        route: text(attrs, "http.route"),
        path: text(attrs, "http.path"),
        name: text(doc, "name"),
    }
}

pub(crate) fn doc_label(doc: &Value) -> String {
    let target = target(doc);
    label(
        target.kind,
        target.method,
        target.route,
        target.path,
        target.name,
    )
}

/// A search for the traces of `doc`'s endpoint or task.
fn same_query(doc: &Value) -> String {
    let quoted = |value: &str| format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""));
    let target = target(doc);
    let mut query = if target.kind == "http" && !target.method.is_empty() {
        let (key, value) = if target.route.is_empty() {
            ("path", target.path)
        } else {
            ("route", target.route)
        };
        format!("kind:http method:{} {key}:{}", target.method, quoted(value))
    } else {
        format!("kind:{} name:{}", target.kind, quoted(target.name))
    };
    let service = text(&doc["attrs"], "service.name");
    if !service.is_empty() {
        query.push_str(&format!(" service:{}", quoted(service)));
    }
    query
}

fn sql_count(doc: &Value) -> i64 {
    doc["spans"].as_array().map_or(0, |spans| {
        spans.iter().filter(|span| span["kind"] == "sql").count() as i64
    })
}

fn failed(doc: &Value) -> bool {
    text(doc, "status") == "error"
        || doc["attrs"]["http.status_code"]
            .as_i64()
            .is_some_and(|status| status >= 500)
}

/// `(fingerprint, kind, title, culprit)` of each issue a trace has.
fn issues(doc: &Value) -> Vec<(String, String, String, String)> {
    doc["issues"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|issue| {
            (
                text(issue, "fingerprint").to_owned(),
                text(issue, "kind").to_owned(),
                text(issue, "title").to_owned(),
                text(issue, "culprit").to_owned(),
            )
        })
        .collect()
}

/// The first `path:line` a culprit names: `blog/views.py:28 in post_list` is `(blog/views.py, 28)`.
pub(crate) fn place(culprit: &str) -> Option<(String, u32)> {
    culprit
        .split(|char: char| char.is_whitespace() || "(),".contains(char))
        .find_map(|word| {
            let (file, line) = word.rsplit_once(':')?;
            let line = line.parse().ok()?;
            (!file.is_empty()).then(|| (file.to_owned(), line))
        })
}

/// `+487%`; none from nothing.
fn change(old: f64, new: f64) -> Option<String> {
    (old != 0.0).then(|| format!("{:+.0}%", (new - old) * 100.0 / old))
}

/// `, +487%` after a baseline's number.
fn percent(old: f64, new: f64) -> String {
    change(old, new).map_or(String::new(), |change| format!(", {change}"))
}

/// `3`, `2.5`: a count, whole where it is.
fn number(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    }
}

/// The baseline's endpoints, when one was saved.
fn read_baseline(dir: &Path) -> Result<Option<Map<String, Value>>, String> {
    let path = dir.join(BASELINE);
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Ok(None);
    };
    let parsed: Value = serde_json::from_str(&raw).map_err(|error| {
        format!(
            "{}: not a baseline Tracepanel can read ({error}); baseline_save writes a new one",
            path.display()
        )
    })?;
    Ok(parsed["endpoints"].as_object().cloned())
}

/// Each line of the verdict.
enum Status {
    Ok,
    Fail,
    Info,
}

struct Line {
    status: Status,
    rule: &'static str,
    text: String,
    trace: Option<String>,
    place: Option<(String, u32)>,
}

impl Line {
    fn new(status: Status, rule: &'static str, text: String) -> Self {
        Self {
            status,
            rule,
            text,
            trace: None,
            place: None,
        }
    }

    fn shown(&self) -> String {
        let status = match self.status {
            Status::Ok => "ok  ",
            Status::Fail => "FAIL",
            Status::Info => "info",
        };
        format!("  {status} {}", self.text)
    }
}

/// An endpoint's traces under check, newest first.
struct Group {
    label: String,
    docs: Vec<Value>,
}

/// A path as a person reads it: from the current directory when under it.
pub(crate) fn shown(path: &Path) -> String {
    std::env::current_dir()
        .ok()
        .and_then(|here| path.strip_prefix(here).ok().map(Path::to_path_buf))
        .unwrap_or_else(|| path.to_owned())
        .display()
        .to_string()
}

/// The project's root, where its budgets are looked for from: the store's directory's parent.
fn root(dir: &Path) -> PathBuf {
    let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_owned());
    dir.parent().map_or(dir.clone(), Path::to_path_buf)
}

/// The verdict on the traces `request` names.
pub fn check(dir: &Path, request: &Request) -> Result<Report, String> {
    let store = tracepanel_store_local::path_in(dir);
    if !store.exists() {
        return Err(no_store(dir));
    }
    let reader = Reader::new(&store);
    let mut groups: Vec<Group> = Vec::new();
    if request.trace.is_empty() {
        let rows = reader
            .search_traces(&request.query, TRACES, None)
            .map_err(read_error)?
            .items;
        if rows.is_empty() {
            return Err(if request.query.is_empty() {
                "No traces yet: make the requests first, then check.".to_owned()
            } else {
                format!(
                    "No traces match `{}`: find_traces shows what was recorded.",
                    request.query
                )
            });
        }
        for row in &rows {
            let label = row_label(row);
            let at = match groups.iter().position(|group| group.label == label) {
                Some(_) if !request.every => continue,
                Some(at) => at,
                None => {
                    groups.push(Group {
                        label,
                        docs: Vec::new(),
                    });
                    groups.len() - 1
                }
            };
            groups[at].docs.push(document(&reader, text(row, "id"))?);
        }
    } else {
        let doc = document(&reader, &request.trace)?;
        groups.push(Group {
            label: doc_label(&doc),
            docs: vec![doc],
        });
    }

    let budgets = match &request.rules {
        Some(_) => None,
        None => Budgets::find(&root(dir))?,
    };
    if request.budgets_only && budgets.is_none() {
        return Err(format!(
            "No budgets: no [budgets] in tracepanel.toml (or [tool.tracepanel.budgets] in pyproject.toml) from {} up.",
            root(dir).display()
        ));
    }
    let baseline = if request.rules.is_some() || request.budgets_only {
        None
    } else {
        read_baseline(dir)?
    };

    let mut checked = Vec::new();
    for group in &groups {
        let rules = match (&request.rules, &budgets) {
            (Some(limits), _) => Rules::default().with(limits, "rules"),
            (None, Some(budgets)) => budgets.rules(&target(&group.docs[0])),
            (None, None) => Rules::default(),
        };
        let base = baseline
            .as_ref()
            .and_then(|baseline| baseline.get(&group.label));
        let previous = if base.is_none() {
            let oldest = int(group.docs.last().unwrap_or(&Value::Null), "start");
            let rows = reader
                .search_traces(&same_query(&group.docs[0]), 1, Some(oldest))
                .map_err(read_error)?
                .items;
            match rows.first() {
                Some(row) => Some(document(&reader, text(row, "id"))?),
                None => None,
            }
        } else {
            None
        };
        checked.push((group, evaluate(group, &rules, base, previous.as_ref())));
    }
    // The endpoints that failed first.
    checked.sort_by_key(|(_, lines)| !lines.iter().any(|line| matches!(line.status, Status::Fail)));

    let failed_groups = checked
        .iter()
        .filter(|(_, lines)| lines.iter().any(|line| matches!(line.status, Status::Fail)))
        .count();
    let pass = failed_groups == 0;
    let verdict = if pass { "PASS" } else { "FAIL" };
    let summary = if checked.len() == 1 {
        let lines = &checked[0].1;
        let rules_where = |broken: bool| {
            let mut rules: Vec<&str> = lines
                .iter()
                .filter(|line| match line.status {
                    Status::Fail => true,
                    Status::Ok => !broken,
                    Status::Info => false,
                })
                .map(|line| line.rule)
                .collect();
            rules.dedup();
            rules.len()
        };
        let (fails, rules) = (rules_where(true), rules_where(false));
        if pass {
            format!(
                "{}: {}",
                checked[0].0.label,
                compact::count(rules as i64, "rule holds", "rules hold")
            )
        } else {
            format!("{}: {fails} of {rules} rules broken", checked[0].0.label)
        }
    } else if pass {
        format!("{} endpoints", checked.len())
    } else {
        format!(
            "{failed_groups} of {} endpoints broke their rules",
            checked.len()
        )
    };

    let mut out = vec![format!("{verdict}  {summary}")];
    let mut structured_groups = Vec::new();
    let mut failures = Vec::new();
    for (group, lines) in &checked {
        out.push(String::new());
        out.push(if group.docs.len() == 1 {
            format!(
                "{}  {}",
                text(&group.docs[0], "id"),
                compact::trace_head(&group.docs[0])
            )
        } else {
            format!(
                "{} · {} traces, newest {}",
                group.label,
                group.docs.len(),
                text(&group.docs[0], "id")
            )
        });
        out.extend(lines.iter().map(Line::shown));
        let group_pass = !lines.iter().any(|line| matches!(line.status, Status::Fail));
        structured_groups.push(json!({
            "endpoint": group.label,
            "verdict": if group_pass { "PASS" } else { "FAIL" },
            "traces": group.docs.iter().map(|doc| text(doc, "id")).collect::<Vec<_>>(),
            "results": lines.iter().map(|line| json!({
                "rule": line.rule,
                "status": match line.status { Status::Ok => "ok", Status::Fail => "fail", Status::Info => "info" },
                "text": line.text,
                "trace": line.trace,
            })).collect::<Vec<_>>(),
        }));
        failures.extend(
            lines
                .iter()
                .filter(|line| matches!(line.status, Status::Fail))
                .map(|line| Failure {
                    endpoint: group.label.clone(),
                    text: line.text.clone(),
                    place: line.place.clone(),
                }),
        );
    }
    out.push(String::new());
    out.push(against(dir, request, budgets.as_ref(), baseline.is_some()));
    Ok(Report {
        pass,
        text: out.join("\n"),
        structured: json!({"verdict": verdict, "endpoints": structured_groups}),
        failures,
    })
}

/// What the check held the traces to.
fn against(dir: &Path, request: &Request, budgets: Option<&Budgets>, baseline: bool) -> String {
    if request.rules.is_some() {
        return "rules: the ones given; no errors and no new issues unless set false".into();
    }
    let mut parts = Vec::new();
    match budgets {
        Some(budgets) => parts.push(format!(
            "budgets {} {}",
            shown(&budgets.file),
            budgets.section
        )),
        None => parts.push("no budgets ([budgets] in tracepanel.toml)".into()),
    }
    if baseline {
        parts.push(format!("baseline {}", shown(&dir.join(BASELINE))));
    } else if !request.budgets_only {
        parts.push("no baseline (baseline_save keeps one)".into());
    }
    format!("rules: no errors, no new issues; {}", parts.join("; "))
}

fn evaluate(
    group: &Group,
    rules: &Rules,
    base: Option<&Value>,
    previous: Option<&Value>,
) -> Vec<Line> {
    let docs = &group.docs;
    let many = docs.len() > 1;
    let mut lines = Vec::new();

    if rules.no_errors {
        let errors: Vec<&Value> = docs.iter().filter(|doc| failed(doc)).collect();
        if errors.is_empty() {
            lines.push(Line::new(Status::Ok, "no_errors", "no errors".into()));
        }
        for doc in errors.iter().take(5) {
            let status = doc["attrs"]["http.status_code"]
                .as_i64()
                .map_or_else(|| "error".to_owned(), |status| status.to_string());
            let cause = issues(doc)
                .into_iter()
                .find(|(_, kind, _, _)| kind == "error");
            let mut line = Line::new(
                Status::Fail,
                "no_errors",
                match &cause {
                    Some((_, _, title, culprit)) if !culprit.is_empty() => {
                        format!("error: {status} · {title} at {culprit}")
                    }
                    Some((_, _, title, _)) => format!("error: {status} · {title}"),
                    None => format!("error: {status} in {}", group.label),
                },
            );
            line.trace = Some(text(doc, "id").to_owned());
            line.place = cause.and_then(|(_, _, _, culprit)| place(&culprit));
            if many {
                line.text.push_str(&format!(" · trace {}", text(doc, "id")));
            }
            lines.push(line);
        }
    }

    if rules.no_new_issues {
        let mut now: Vec<(String, String, String, String, String)> = Vec::new();
        for doc in docs {
            for (fingerprint, kind, title, culprit) in issues(doc) {
                if !now.iter().any(|issue| issue.0 == fingerprint) {
                    now.push((
                        fingerprint,
                        kind,
                        title,
                        culprit,
                        text(doc, "id").to_owned(),
                    ));
                }
            }
        }
        let (reference, known): (String, Vec<String>) = match (base, previous) {
            (Some(base), _) => (
                "the baseline".into(),
                base["issues"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|issue| text(issue, "fingerprint").to_owned())
                    .collect(),
            ),
            (None, Some(previous)) => (
                format!("the previous trace {}", text(previous, "id")),
                issues(previous).into_iter().map(|issue| issue.0).collect(),
            ),
            (None, None) => ("no earlier trace".into(), Vec::new()),
        };
        let new: Vec<_> = now
            .iter()
            .filter(|issue| !known.contains(&issue.0))
            .collect();
        if new.is_empty() {
            let fixed = known
                .iter()
                .filter(|fingerprint| !now.iter().any(|issue| &issue.0 == *fingerprint))
                .count();
            lines.push(Line::new(
                Status::Ok,
                "no_new_issues",
                format!(
                    "no new issues ({fixed} fixed, {} still there, vs {reference})",
                    now.len()
                ),
            ));
        }
        for (_, _, title, culprit, trace) in new {
            let mut line = Line::new(
                Status::Fail,
                "no_new_issues",
                if culprit.is_empty() {
                    format!("new issue: {title}")
                } else {
                    format!("new issue: {title} at {culprit}")
                },
            );
            if many {
                line.text.push_str(&format!(" · trace {trace}"));
            }
            line.trace = Some(trace.clone());
            line.place = place(culprit);
            lines.push(line);
        }
    }

    let worst = |value: fn(&Value) -> i64| -> (i64, &Value) {
        let doc = docs.iter().max_by_key(|doc| value(doc)).unwrap_or(&docs[0]);
        (value(doc), doc)
    };
    let in_worst = |doc: &Value| {
        if many {
            format!(" · worst of {}: {}", docs.len(), text(doc, "id"))
        } else {
            String::new()
        }
    };
    if let Some((max, source)) = &rules.sql_max {
        let (sql, doc) = worst(sql_count);
        let (status, sign) = if sql > *max {
            (Status::Fail, ">")
        } else {
            (Status::Ok, "≤")
        };
        let mut line = Line::new(
            status,
            "sql_max",
            format!("sql {sql} {sign} {max} ({source}){}", in_worst(doc)),
        );
        line.trace = Some(text(doc, "id").to_owned());
        lines.push(line);
    }
    if let Some((max, source)) = &rules.time_max_ms {
        let (time, doc) = worst(|doc| int(doc, "duration"));
        let (status, sign) = if time as f64 > max * 1000.0 {
            (Status::Fail, ">")
        } else {
            (Status::Ok, "≤")
        };
        let mut line = Line::new(
            status,
            "time_max_ms",
            format!(
                "time {} {sign} {} ({source}){}",
                split::duration(time as f64),
                split::duration(max * 1000.0),
                in_worst(doc)
            ),
        );
        line.trace = Some(text(doc, "id").to_owned());
        lines.push(line);
    }

    let mut durations: Vec<i64> = docs.iter().map(|doc| int(doc, "duration")).collect();
    durations.sort_unstable();
    let p50 = durations[durations.len() / 2] as f64;
    let sql = docs.iter().map(sql_count).sum::<i64>() as f64 / docs.len() as f64;
    let (time_what, sql_what) = if many {
        ("time p50", "sql per call")
    } else {
        ("time", "sql")
    };
    if let Some(base) = base {
        let base_p50 = base["p50_us"].as_f64().unwrap_or(0.0);
        let base_sql = base["sql_per_call"].as_f64().unwrap_or(0.0);
        let slower = p50 > base_p50 * SLOWER && p50 - base_p50 >= SLOWER_US;
        let mut line = Line::new(
            if slower { Status::Fail } else { Status::Ok },
            "baseline_time",
            format!(
                "{time_what} {} (baseline {}{})",
                split::duration(p50),
                split::duration(base_p50),
                percent(base_p50, p50)
            ),
        );
        if slower && !many {
            line.text
                .push_str(" · one request: make it again to rule out a cold start");
        }
        lines.push(line);
        lines.push(Line::new(
            if sql > base_sql + 0.5 {
                Status::Fail
            } else {
                Status::Ok
            },
            "baseline_sql",
            format!(
                "{sql_what} {} (baseline {}{})",
                number(sql),
                number(base_sql),
                percent(base_sql, sql)
            ),
        ));
    } else if let Some(previous) = previous {
        let (old_time, old_sql) = (int(previous, "duration") as f64, sql_count(previous) as f64);
        let mut line = Line::new(
            Status::Info,
            "previous",
            format!(
                "vs the previous trace {}: {time_what} {} → {}{}, sql {} → {}",
                text(previous, "id"),
                split::duration(old_time),
                split::duration(p50),
                change(old_time, p50).map_or(String::new(), |change| format!(" ({change})")),
                number(old_sql),
                number(sql),
            ),
        );
        line.trace = Some(text(previous, "id").to_owned());
        lines.push(line);
    }
    lines
}

/// Keeps each endpoint's p50 time, SQL per call and issues, from the traces `query` finds, in the baseline (others'
/// stay as they were): what `check` compares with.
pub fn save_baseline(dir: &Path, query: &str) -> Result<String, String> {
    let store = tracepanel_store_local::path_in(dir);
    if !store.exists() {
        return Err(no_store(dir));
    }
    let reader = Reader::new(&store);
    let rows = reader
        .search_traces(query, TRACES, None)
        .map_err(read_error)?
        .items;
    if rows.is_empty() {
        return Err(if query.is_empty() {
            "No traces yet: make the requests first, then save the baseline.".to_owned()
        } else {
            format!("No traces match `{query}`: find_traces shows what was recorded.")
        });
    }
    // Each endpoint's latest traces (the rows come newest first), and how many it has in all.
    let mut groups: Vec<(String, Vec<&Value>, usize)> = Vec::new();
    for row in &rows {
        let label = row_label(row);
        match groups.iter_mut().find(|(each, ..)| *each == label) {
            Some((_, rows, all)) => {
                *all += 1;
                if rows.len() < BASELINE_TRACES {
                    rows.push(row);
                }
            }
            None => groups.push((label, vec![row], 1)),
        }
    }
    let path = dir.join(BASELINE);
    let mut endpoints = read_baseline(dir).ok().flatten().unwrap_or_default();
    let now = search::now_us();
    let mut lines = Vec::new();
    for (label, rows, all) in &groups {
        let mut durations: Vec<i64> = rows.iter().map(|row| int(row, "duration")).collect();
        durations.sort_unstable();
        let p50 = durations[durations.len() / 2];
        let sql =
            rows.iter().map(|row| int(row, "queries")).sum::<i64>() as f64 / rows.len() as f64;
        let sql = (sql * 10.0).round() / 10.0;
        let mut seen: Vec<Value> = Vec::new();
        for row in rows
            .iter()
            .filter(|row| int(row, "issues") > 0)
            .take(ISSUE_TRACES)
        {
            for (fingerprint, kind, title, culprit) in issues(&document(&reader, text(row, "id"))?)
            {
                if !seen.iter().any(|issue| issue["fingerprint"] == fingerprint) {
                    seen.push(json!({"fingerprint": fingerprint, "kind": kind, "title": title, "culprit": culprit}));
                }
            }
        }
        let calls = if *all > rows.len() {
            format!("the latest {} of {all} calls", rows.len())
        } else {
            compact::count(rows.len() as i64, "call", "calls")
        };
        lines.push(format!(
            "{label} · {calls} · p50 {} · {} SQL per call · {}",
            split::duration(p50 as f64),
            number(sql),
            compact::count(seen.len() as i64, "issue", "issues"),
        ));
        endpoints.insert(
            label.clone(),
            json!({"calls": rows.len(), "p50_us": p50, "sql_per_call": sql, "issues": seen, "saved": now}),
        );
    }
    let saved = json!({"version": 1, "endpoints": endpoints});
    std::fs::write(&path, format!("{:#}\n", saved))
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let used: usize = groups.iter().map(|(_, rows, _)| rows.len()).sum();
    let latest = if used < rows.len() {
        format!(
            " (each endpoint's latest {BASELINE_TRACES}: older ones may be of code that has changed since)"
        )
    } else {
        String::new()
    };
    Ok(format!(
        "baseline saved to {}: {} from {}{latest}\n{}\n\ncheck compares with it: slower than {SLOWER}× its p50 (and \
         by 50 ms), more SQL per call, issues it doesn't list. Save it again to move it.",
        shown(&path),
        compact::count(groups.len() as i64, "endpoint", "endpoints"),
        compact::count(used as i64, "trace", "traces"),
        lines.join("\n"),
    ))
}

#[cfg(test)]
mod tests {
    use super::place;

    #[test]
    fn a_culprits_place() {
        assert_eq!(
            place("shop/api.py:40 in list_products"),
            Some(("shop/api.py".into(), 40))
        );
        assert_eq!(
            place("blog/post_list.html (rendered from blog/views.py:28 in post_list)"),
            Some(("blog/views.py".into(), 28))
        );
        assert_eq!(
            place("app.go:130 in (*App).slowReport"),
            Some(("app.go".into(), 130))
        );
        assert_eq!(place("blog.views.post_list"), None);
    }
}
