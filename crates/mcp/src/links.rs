//! Links into the console, to exactly what an answer names: a trace on a tab with a row of its call tree picked, an
//! issue's page, a list with its search. The addresses are the console's own (`ui/apps/local/src/routes.ts`):
//! `#/t/<id>?tab=…&span=…`, `#/issue/<fingerprint>`, `#/<section>?q=…`. None when no agent serves the console: then
//! the answer says how to start one.

use crate::compact::text;
use serde_json::Value;

/// Said in place of a link when no agent serves the console.
pub(crate) const NOT_RUNNING: &str = "console: not running; the agent the app starts serves it, or \
    `tracepanel-agent --serve 127.0.0.1:8765` in the project";

/// A query string's value as the console's `URLSearchParams` writes it: `+` for a space, `%XX` for the rest.
fn encoded(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The console an agent serves for this store, at its address (`console.addr`).
pub(crate) struct Console(pub(crate) Option<String>);

impl Console {
    fn at(&self, hash: &str) -> Option<String> {
        self.0.as_ref().map(|url| format!("{url}{hash}"))
    }

    /// A trace, on `tab` (the console's: tree, error, issues, sql, cache, http, logs, profile), the call tree's row
    /// `span` picked.
    pub(crate) fn trace(&self, id: &str, tab: Option<&str>, span: Option<&str>) -> Option<String> {
        let params: Vec<String> = [("tab", tab), ("span", span)]
            .into_iter()
            .filter_map(|(key, value)| Some(format!("{key}={}", encoded(value?))))
            .collect();
        let query = if params.is_empty() {
            String::new()
        } else {
            format!("?{}", params.join("&"))
        };
        self.at(&format!("#/t/{id}{query}"))
    }

    /// A trace's Profile tab, on its memory for `memory`.
    pub(crate) fn profile(&self, id: &str, memory: bool) -> Option<String> {
        let memory = if memory { "&profile=memory" } else { "" };
        self.at(&format!("#/t/{id}?tab=profile{memory}"))
    }

    /// An issue's page; an error's is listed under Errors.
    pub(crate) fn issue(&self, fingerprint: &str, kind: &str) -> Option<String> {
        let errors = if kind == "error" { "?in=errors" } else { "" };
        self.at(&format!("#/issue/{fingerprint}{errors}"))
    }

    /// A page of the console's lists (`traces`, `issues`, `endpoints`, `logs`, `calls/sql`…) with its search.
    pub(crate) fn list(&self, section: &str, query: &str) -> Option<String> {
        let query = if query.is_empty() {
            String::new()
        } else {
            format!("?q={}", encoded(query))
        };
        self.at(&format!("#/{section}{query}"))
    }

    /// `console: <link>`, or how to start the console without one.
    pub(crate) fn line(link: Option<String>) -> String {
        link.map_or_else(|| NOT_RUNNING.to_owned(), |link| format!("console: {link}"))
    }
}

/// The tab a trace opens on for what it is: its error when it failed, else its issues when it has any, else its call
/// tree (NAVIGATION.md: a link that names a tab opens it).
pub(crate) fn trace_tab(doc: &Value) -> &'static str {
    let errors = doc["errors"]
        .as_array()
        .is_some_and(|errors| !errors.is_empty());
    let findings = doc["issues"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|issue| text(issue, "kind") != "error");
    if errors {
        "error"
    } else if findings {
        "issues"
    } else {
        "tree"
    }
}

/// A trace's id, a ULID: what `span` takes for a chain trace, not a row.
pub(crate) fn is_trace_id(value: &str) -> bool {
    value.len() == 26
        && value
            .chars()
            .all(|char| char.is_ascii_digit() || char.is_ascii_uppercase())
}

/// The call tree's row an issue is about: its first span.
pub(crate) fn issue_span(issue: &Value) -> Option<&str> {
    issue["span_ids"]
        .as_array()
        .and_then(|spans| spans.first())
        .and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_the_consoles_addresses() {
        let console = Console(Some("http://127.0.0.1:8765/".into()));

        assert_eq!(
            [
                console.trace("01M4", Some("tree"), Some("s1")),
                console.trace("01M4", None, None),
                console.profile("01M4", true),
                console.issue("3e55c87ed325564b", "error"),
                console.list("traces", "route:/api/* status>=500"),
                console.list("issues", ""),
            ],
            [
                "http://127.0.0.1:8765/#/t/01M4?tab=tree&span=s1",
                "http://127.0.0.1:8765/#/t/01M4",
                "http://127.0.0.1:8765/#/t/01M4?tab=profile&profile=memory",
                "http://127.0.0.1:8765/#/issue/3e55c87ed325564b?in=errors",
                "http://127.0.0.1:8765/#/traces?q=route%3A%2Fapi%2F*+status%3E%3D500",
                "http://127.0.0.1:8765/#/issues",
            ]
            .map(|link| Some(link.to_owned()))
        );
        assert_eq!(Console(None).trace("01M4", None, None), None);
        assert_eq!(Console::line(None), NOT_RUNNING);
    }
}
