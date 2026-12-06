//! `report`: what a verified change did at runtime, in Markdown for a PR description or the chat. A summary line, a
//! before/after table, the issues fixed, new and still there with where in the code, the statements that changed, the
//! profiles when both traces have them, and console links. Both traces go into snapshot files, the console's Share
//! (one HTML file each, which opens in any browser with no agent and no network), next to `report.md` in
//! `.tracepanel/reports/<date>-<slug>/`, to attach to the PR. Without `--values` the snapshots keep what stays local
//! (SQL parameters, local variables, email bodies), as Share does without "Include values".

use crate::Server;
use crate::check::{doc_label, place, shown};
use crate::compact::{self, int, short, text};
use crate::links::{self, Console};
use crate::profile;
use crate::split;
use crate::tools::{Answer, Refusal, document, required, string};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tracepanel_store_local::no_remote;

/// Statements listed, at most.
const STATEMENTS: usize = 8;
/// A statement in the table, at most.
const STATEMENT: usize = 90;

/// `N+1`, `duplicates`, `slow-sql`: an issue's kind as a person reads it.
fn kind_label(kind: &str) -> &str {
    if kind == "n+1" { "N+1" } else { kind }
}

/// Text safe in a table cell: no `|` to end it, no line break.
fn cell(value: &str) -> String {
    short(value, usize::MAX).replace('|', "\\|")
}

/// Code in backticks, with none inside to end it.
fn code(value: &str) -> String {
    format!("`{}`", value.replace('`', "'"))
}

/// The status a person reads: the HTTP status, else the trace's.
fn status(doc: &Value) -> String {
    doc["attrs"]["http.status_code"]
        .as_i64()
        .map_or_else(|| text(doc, "status").to_owned(), |code| code.to_string())
}

/// `-78%`; empty from nothing.
fn change(old: i64, new: i64) -> String {
    if old == 0 {
        return String::new();
    }
    format!("{:+.0}%", (new - old) as f64 * 100.0 / old as f64)
}

/// The queries of a trace, and their time as the console's header says it.
fn sql(doc: &Value) -> (i64, String) {
    let queries: Vec<&Value> = compact::sql_spans(doc).collect();
    let time = if queries.is_empty() {
        split::duration(0.0)
    } else {
        split::calls_time(doc, &queries).0
    };
    (queries.len() as i64, time)
}

/// Where in the code an issue is: its `path:line`, else what its culprit says.
fn place_of(culprit: &str) -> Option<String> {
    match place(culprit) {
        Some((file, line)) => Some(format!("{file}:{line}")),
        None => (!culprit.is_empty()).then(|| culprit.to_owned()),
    }
}

/// `3 N+1`, `2 N+1 and 1 duplicates`: issues by kind.
fn by_kind(issues: &[Value]) -> String {
    let mut kinds: Vec<(&str, usize)> = Vec::new();
    for issue in issues {
        let kind = kind_label(text(issue, "kind"));
        match kinds.iter_mut().find(|(each, _)| *each == kind) {
            Some((_, count)) => *count += 1,
            None => kinds.push((kind, 1)),
        }
    }
    let said: Vec<String> = kinds
        .iter()
        .map(|(kind, count)| format!("{count} {kind}"))
        .collect();
    match said.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// A name for a folder or file: lowercase words joined by `-`.
fn slug(text: &str) -> String {
    let mut out = String::new();
    let text = text.to_lowercase().replace("n+1", "n-plus-1");
    for char in text.chars() {
        if char.is_ascii_alphanumeric() {
            out.push(char);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out: String = out.trim_end_matches('-').chars().take(60).collect();
    let out = out.trim_end_matches('-');
    if out.is_empty() {
        "report".into()
    } else {
        out.into()
    }
}

/// Today in UTC, `2026-12-06`.
fn today() -> String {
    let days = tracepanel_store_local::search::now_us().div_euclid(86_400_000_000);
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// A new folder under `reports`: `<date>-<slug>`, then `-2`, `-3`… when one was made already.
fn new_folder(reports: &Path, name: &str) -> PathBuf {
    let base = format!("{}-{name}", today());
    (1..)
        .map(|n| {
            reports.join(if n == 1 {
                base.clone()
            } else {
                format!("{base}-{n}")
            })
        })
        .find(|folder| !folder.exists())
        .unwrap_or_else(|| reports.join(base))
}

/// The issues of a comparison's list, with where in the code they are.
fn issues_of(compared: &Value, list: &str) -> Vec<Value> {
    compared["issues"][list]
        .as_array()
        .into_iter()
        .flatten()
        .map(|issue| {
            let mut issue = issue.clone();
            let at = place(text(&issue, "culprit"));
            issue["file"] = json!(at.as_ref().map(|(file, _)| file));
            issue["line"] = json!(at.as_ref().map(|(_, line)| line));
            issue
        })
        .collect()
}

/// One side of the table, as JSON.
fn side(doc: &Value, link: Option<&String>) -> Value {
    let (count, _) = sql(doc);
    json!({
        "id": text(doc, "id"),
        "duration_us": int(doc, "duration"),
        "sql": count,
        "status": text(doc, "status"),
        "http_status": doc["attrs"]["http.status_code"].as_i64(),
        "issues": doc["issues"].as_array().map_or(0, Vec::len),
        "link": link,
    })
}

/// The snapshot files written, or why none.
struct Snapshots {
    folder: PathBuf,
    files: Vec<(&'static str, PathBuf, usize)>,
    failed: Option<String>,
}

/// Writes each trace's snapshot (the console's Share file) into `folder`, as `<name>-<side>.html`.
fn write_snapshots(
    server: &Server,
    folder: &Path,
    name: &str,
    docs: [(&'static str, &Value); 2],
) -> Result<Vec<(&'static str, PathBuf, usize)>, String> {
    let file = server
        .snapshot_file
        .ok_or("this build of the MCP server writes no snapshot files")?;
    std::fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let mut written = Vec::new();
    for (side, doc) in docs {
        let id = text(doc, "id");
        let snapshot = server
            .reader
            .snapshot(id, server.values, &no_remote)
            .map_err(|error| format!("the store can't be read: {error}"))?
            .ok_or_else(|| format!("trace {id} is no longer stored"))?;
        let page = file(
            &snapshot,
            &format!("{} · Tracepanel snapshot", text(doc, "name")),
        )?;
        let path = folder.join(format!("{name}-{side}.html"));
        std::fs::write(&path, &page).map_err(|error| format!("{}: {error}", path.display()))?;
        written.push((side, path, page.len()));
    }
    Ok(written)
}

fn size(bytes: usize) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}

pub(crate) fn report(server: &Server, args: &Value) -> Result<Answer, Refusal> {
    let (old, new) = (required(args, "before")?, required(args, "after")?);
    let before = document(server, &old)?;
    let after = document(server, &new)?;
    let (_, compared) = compact::compare(&before, &after);

    let (old_label, new_label) = (doc_label(&before), doc_label(&after));
    let endpoint = if old_label == new_label {
        new_label.clone()
    } else {
        format!("{old_label} → {new_label}")
    };
    let title = match string(args, "title") {
        title if title.is_empty() => endpoint.clone(),
        title => title,
    };
    let (fixed, added, still) = (
        issues_of(&compared, "fixed"),
        issues_of(&compared, "new"),
        issues_of(&compared, "still"),
    );
    let ((old_sql, old_db), (new_sql, new_db)) = (sql(&before), sql(&after));
    let time = |doc: &Value| split::duration(int(doc, "duration") as f64);

    // The summary: what a reader takes from it at a glance.
    let mut said = vec![
        format!("{old_sql} → {new_sql} SQL"),
        format!("{} → {}", time(&before), time(&after)),
    ];
    if status(&before) != status(&after) {
        said.push(format!("{} → {}", status(&before), status(&after)));
    }
    if !fixed.is_empty() {
        said.push(format!("{} fixed", by_kind(&fixed)));
    }
    if !added.is_empty() {
        said.push(format!("{} new", by_kind(&added)));
    }
    if fixed.is_empty() && added.is_empty() && !still.is_empty() {
        said.push(format!("{} still there", by_kind(&still)));
    }
    let summary = format!("{endpoint}: {}", said.join(", "));

    let issues_change = [
        (!fixed.is_empty()).then(|| format!("{} fixed", fixed.len())),
        (!added.is_empty()).then(|| format!("{} new", added.len())),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    let count = |doc: &Value| doc["issues"].as_array().map_or(0, Vec::len);
    let mut md = vec![
        format!("## {}", cell(&title)),
        String::new(),
        summary.clone(),
        String::new(),
        "| | Before | After | Change |".into(),
        "| --- | ---: | ---: | ---: |".into(),
        format!(
            "| Time | {} | {} | {} |",
            time(&before),
            time(&after),
            change(int(&before, "duration"), int(&after, "duration"))
        ),
        format!(
            "| SQL queries | {old_sql} | {new_sql} | {} |",
            change(old_sql, new_sql)
        ),
        format!("| SQL time | {old_db} | {new_db} | |"),
        format!("| Status | {} | {} | |", status(&before), status(&after)),
        format!(
            "| Issues | {} | {} | {issues_change} |",
            count(&before),
            count(&after)
        ),
    ];

    // The issues, where they are in the code; the ones the after trace has, by their row in the console.
    let console = server.console();
    let after_id = text(&after, "id");
    let row_of = |fingerprint: &str| {
        after["issues"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|issue| text(issue, "fingerprint") == fingerprint)
            .and_then(links::issue_span)
            .and_then(|span| console.trace(after_id, Some("tree"), Some(span)))
    };
    if !(fixed.is_empty() && added.is_empty() && still.is_empty()) {
        md.extend([String::new(), "### Issues".into()]);
        for (heading, list, linked) in [
            ("Fixed", &fixed, false),
            ("New", &added, true),
            ("Still there", &still, true),
        ] {
            if list.is_empty() {
                continue;
            }
            md.extend([String::new(), format!("{heading}:"), String::new()]);
            for issue in list.iter() {
                let mut line = format!("- {}", cell(text(issue, "title")));
                if let Some(at) = place_of(text(issue, "culprit")) {
                    line.push_str(&format!(" — {}", code(&at)));
                }
                if linked && let Some(row) = row_of(text(issue, "fingerprint")) {
                    line.push_str(&format!(" ([in the console]({row}))"));
                }
                md.push(line);
            }
        }
    }

    let statements = compared["statements"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    if !statements.is_empty() {
        md.extend([
            String::new(),
            format!("### Statements that changed ({})", statements.len()),
            String::new(),
            "| Before | After | Statement |".into(),
            "| ---: | ---: | --- |".into(),
        ]);
        for statement in statements.iter().take(STATEMENTS) {
            md.push(format!(
                "| ×{} | ×{} | {} |",
                int(statement, "before"),
                int(statement, "after"),
                cell(&code(&short(text(statement, "statement"), STATEMENT)))
            ));
        }
        if statements.len() > STATEMENTS {
            md.push(format!(
                "\n… {} more: compare_traces lists them.",
                statements.len() - STATEMENTS
            ));
        }
    }

    // Profiles: only when both traces have one, as compare_traces compares them.
    let profiled = !profile::kinds(&before).is_empty() && !profile::kinds(&after).is_empty();
    if profiled && let Some(lines) = profile::compare(&before, &after) {
        md.extend([
            String::new(),
            "### Profile".into(),
            String::new(),
            "```".into(),
            lines,
            "```".into(),
        ]);
    }

    let before_link = console.trace(&old, Some(links::trace_tab(&before)), None);
    let after_link = console.trace(&new, Some(links::trace_tab(&after)), None);
    md.extend([String::new(), "### Traces".into(), String::new()]);
    for (side, doc, link) in [
        ("Before", &before, &before_link),
        ("After", &after, &after_link),
    ] {
        let mut line = format!(
            "- {side}: {} {}",
            code(text(doc, "id")),
            cell(&compact::trace_head(doc))
        );
        if let Some(link) = link {
            line.push_str(&format!(" — [in the console]({link})"));
        }
        md.push(line);
    }
    if after_link.is_none() {
        md.extend([String::new(), Console::line(None)]);
    }

    let name = slug(&title);
    let folder = new_folder(&server.dir.join("reports"), &name);
    let snapshots = match write_snapshots(
        server,
        &folder,
        &name,
        [("after", &after), ("before", &before)],
    ) {
        Ok(files) => Snapshots {
            folder: folder.clone(),
            files,
            failed: None,
        },
        Err(why) => Snapshots {
            folder: folder.clone(),
            files: Vec::new(),
            failed: Some(why),
        },
    };
    md.extend([String::new(), "### Snapshots".into(), String::new()]);
    match &snapshots.failed {
        Some(why) => md.push(format!("No snapshot files: {why}.")),
        None => {
            md.push(
                "Each trace as one HTML file: the console with the trace inside, which opens in any browser \
                 with no network. Attach them to the PR."
                    .into(),
            );
            md.push(String::new());
            for (side, path, bytes) in &snapshots.files {
                let side = if *side == "after" { "After" } else { "Before" };
                md.push(format!(
                    "- {side}: {} ({})",
                    code(&shown(path)),
                    size(*bytes)
                ));
            }
            md.push(String::new());
            md.push(if server.values {
                "With values (the MCP server runs with --values): SQL parameters, local variables, email bodies \
                 and log fields are in the files."
                    .into()
            } else {
                "Without values: no SQL parameters, local variables, email bodies or log fields (the MCP server \
                 runs without --values)."
                    .into()
            });
        }
    }

    let mut markdown = md.join("\n");
    let report_file = snapshots.folder.join("report.md");
    let written =
        snapshots.failed.is_none() && std::fs::write(&report_file, format!("{markdown}\n")).is_ok();
    let files = |side: &str| {
        snapshots
            .files
            .iter()
            .find(|(each, ..)| *each == side)
            .map(|(_, path, _)| shown(path))
    };
    let structured = json!({
        "title": title,
        "summary": summary,
        "endpoint": endpoint,
        "before": side(&before, before_link.as_ref()),
        "after": side(&after, after_link.as_ref()),
        "issues": {"fixed": fixed, "new": added, "still": still},
        "statements": statements,
        "files": {
            "folder": written.then(|| shown(&snapshots.folder)),
            "report": written.then(|| shown(&report_file)),
            "before": files("before"),
            "after": files("after"),
        },
        "values": server.values,
        "markdown": markdown,
    });
    if written {
        markdown.push_str(&format!(
            "\n\n---\nShow this to the user. Also in {}.",
            code(&shown(&report_file))
        ));
    }
    Ok(Answer {
        text: markdown,
        structured: Some(structured),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_for_folders() {
        assert_eq!(
            [
                slug("GET /api/catalog/products"),
                slug("Fix N+1 in the product list!"),
                slug("—"),
            ],
            [
                "get-api-catalog-products",
                "fix-n-plus-1-in-the-product-list",
                "report"
            ]
        );
        assert_eq!(
            by_kind(&[json!({"kind": "n+1"}), json!({"kind": "n+1"})]),
            "2 N+1"
        );
        assert_eq!(
            by_kind(&[
                json!({"kind": "n+1"}),
                json!({"kind": "duplicates"}),
                json!({"kind": "slow-sql"})
            ]),
            "1 N+1, 1 duplicates and 1 slow-sql"
        );
        assert_eq!(today().len(), 10);
    }
}
