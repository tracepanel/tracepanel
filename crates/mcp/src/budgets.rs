//! The project's budgets: what a request or a task may cost, by the pattern of its endpoint or name, in
//! `tracepanel.toml` (committed with the code, shared by the team):
//!
//! ```toml
//! [budgets]
//! no_errors = true                  # for everything; true unless set false
//!
//! [budgets."GET /api/catalog/*"]
//! sql_max = 10
//! time_max_ms = 200
//!
//! [budgets."task shop.tasks.*"]
//! time_max_ms = 5000
//! no_new_issues = false
//! ```
//!
//! Or as `[tool.tracepanel.budgets]` in `pyproject.toml`. The file is found as the Python SDK finds its settings: the
//! nearest `tracepanel.toml`, or `pyproject.toml` with `[tool.tracepanel]`, from the project up; a `pyproject.toml`
//! without the section ends the search. Where several patterns match, the more specific one's keys win.

use serde_json::Value;
use std::path::{Path, PathBuf};
use toml_edit::{DocumentMut, Item, TableLike};

/// A rule's keys.
pub const KEYS: [&str; 4] = ["sql_max", "time_max_ms", "no_new_issues", "no_errors"];
const METHODS: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];
const KINDS: [&str; 5] = ["task", "command", "websocket", "rpc", "page"];

/// What one rule sets; unset keys leave the weaker rule's value (or the default) in place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Limits {
    pub sql_max: Option<i64>,
    pub time_max_ms: Option<f64>,
    pub no_new_issues: Option<bool>,
    pub no_errors: Option<bool>,
}

/// A value as either format has it.
enum Raw {
    Int(i64),
    Float(f64),
    Bool(bool),
    Other(String),
}

impl Raw {
    fn shown(&self) -> String {
        match self {
            Raw::Int(value) => value.to_string(),
            Raw::Float(value) => value.to_string(),
            Raw::Bool(value) => value.to_string(),
            Raw::Other(value) => value.clone(),
        }
    }
}

impl Limits {
    fn set(&mut self, key: &str, raw: Raw, at: &str) -> Result<(), String> {
        match (key, raw) {
            ("sql_max", Raw::Int(value)) if value >= 0 => self.sql_max = Some(value),
            ("sql_max", raw) => {
                return Err(format!(
                    "{at}: sql_max is a whole number of queries, not {}",
                    raw.shown()
                ));
            }
            ("time_max_ms", Raw::Int(value)) if value > 0 => self.time_max_ms = Some(value as f64),
            ("time_max_ms", Raw::Float(value)) if value > 0.0 => self.time_max_ms = Some(value),
            ("time_max_ms", raw) => {
                return Err(format!(
                    "{at}: time_max_ms is a number of milliseconds above 0, not {}",
                    raw.shown()
                ));
            }
            ("no_new_issues", Raw::Bool(value)) => self.no_new_issues = Some(value),
            ("no_errors", Raw::Bool(value)) => self.no_errors = Some(value),
            ("no_new_issues" | "no_errors", raw) => {
                return Err(format!("{at}: {key} is true or false, not {}", raw.shown()));
            }
            _ => {
                return Err(format!(
                    "{at}: unknown key {key}; a rule takes {}",
                    KEYS.join(", ")
                ));
            }
        }
        Ok(())
    }

    /// The rules a tool call gives, as JSON: `{"sql_max": 10, "no_errors": true}`.
    pub fn from_json(rules: &Value) -> Result<Self, String> {
        let object = rules
            .as_object()
            .ok_or_else(|| format!("rules is an object of {}, not {rules}", KEYS.join(", ")))?;
        let mut limits = Self::default();
        for (key, value) in object {
            let raw = match value {
                Value::Bool(value) => Raw::Bool(*value),
                Value::Number(number) => number
                    .as_i64()
                    .map(Raw::Int)
                    .or_else(|| number.as_f64().map(Raw::Float))
                    .unwrap_or_else(|| Raw::Other(number.to_string())),
                other => Raw::Other(other.to_string()),
            };
            limits.set(key, raw, "rules")?;
        }
        Ok(limits)
    }

    fn from_toml(table: &dyn TableLike, at: &str) -> Result<Self, String> {
        let mut limits = Self::default();
        for (key, item) in table.iter() {
            limits.set(key, toml_raw(item), at)?;
        }
        Ok(limits)
    }
}

fn toml_raw(item: &Item) -> Raw {
    match item.as_value() {
        Some(toml_edit::Value::Integer(value)) => Raw::Int(*value.value()),
        Some(toml_edit::Value::Float(value)) => Raw::Float(*value.value()),
        Some(toml_edit::Value::Boolean(value)) => Raw::Bool(*value.value()),
        Some(value) => Raw::Other(value.to_string().trim().to_owned()),
        None => Raw::Other("a table".into()),
    }
}

/// What a pattern matches.
#[derive(Clone, Debug, PartialEq)]
enum Matcher {
    /// Everything.
    Any,
    /// HTTP requests by method (any without one) and route or path.
    Http {
        method: Option<String>,
        path: String,
    },
    /// Tasks, commands… by name.
    Kind { kind: String, name: String },
}

/// What is checked, as a pattern sees it.
pub(crate) struct Target<'a> {
    pub kind: &'a str,
    pub method: &'a str,
    pub route: &'a str,
    pub path: &'a str,
    pub name: &'a str,
}

/// `*` is any run of characters.
fn glob(pattern: &str, text: &str) -> bool {
    let (pattern, text): (Vec<char>, Vec<char>) =
        (pattern.chars().collect(), text.chars().collect());
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, t));
            p += 1;
        } else if p < pattern.len() && pattern[p] == text[t] {
            p += 1;
            t += 1;
        } else if let Some((at, from)) = star {
            p = at + 1;
            t = from + 1;
            star = Some((at, from + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|char| *char == '*')
}

impl Matcher {
    fn parse(pattern: &str, at: &str) -> Result<Self, String> {
        let pattern = pattern.trim();
        if pattern == "*" {
            return Ok(Self::Any);
        }
        if pattern.starts_with('/') {
            return Ok(Self::Http {
                method: None,
                path: pattern.to_owned(),
            });
        }
        if let Some((first, rest)) = pattern.split_once(' ') {
            let rest = rest.trim();
            if (METHODS.contains(&first) || first == "*") && (rest.starts_with('/') || rest == "*")
            {
                return Ok(Self::Http {
                    method: (first != "*").then(|| first.to_owned()),
                    path: rest.to_owned(),
                });
            }
            if KINDS.contains(&first) && !rest.is_empty() {
                return Ok(Self::Kind {
                    kind: first.to_owned(),
                    name: rest.to_owned(),
                });
            }
        }
        Err(format!(
            "{at}: a budget's pattern is `METHOD /path`, `/path`, a kind ({}) and a name, or `*`; * matches \
             anything, e.g. \"GET /api/*\" or \"task shop.tasks.*\"",
            KINDS.join(", ")
        ))
    }

    fn matches(&self, target: &Target) -> bool {
        match self {
            Self::Any => true,
            Self::Http { method, path } => {
                target.kind == "http"
                    && method
                        .as_deref()
                        .is_none_or(|method| method == target.method)
                    && [target.route, target.path]
                        .iter()
                        .any(|candidate| !candidate.is_empty() && glob(path, candidate))
            }
            Self::Kind { kind, name } => target.kind == kind && glob(name, target.name),
        }
    }

    /// How much of the pattern is not a wildcard: the more, the more specific.
    fn specificity(&self) -> usize {
        let fixed = |text: &str| text.chars().filter(|char| *char != '*').count();
        match self {
            Self::Any => 0,
            Self::Http { method, path } => fixed(path) + method.as_ref().map_or(0, |_| 1),
            Self::Kind { name, .. } => fixed(name) + 1,
        }
    }
}

/// The rules one thing is held to, each limit with where it came from.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rules {
    pub sql_max: Option<(i64, String)>,
    pub time_max_ms: Option<(f64, String)>,
    pub no_new_issues: bool,
    pub no_errors: bool,
}

impl Default for Rules {
    /// No errors and no new issues: what a check holds anything to unless told otherwise.
    fn default() -> Self {
        Self {
            sql_max: None,
            time_max_ms: None,
            no_new_issues: true,
            no_errors: true,
        }
    }
}

impl Rules {
    /// The rules after `limits`, from `source`, over these.
    pub(crate) fn with(mut self, limits: &Limits, source: &str) -> Self {
        if let Some(value) = limits.sql_max {
            self.sql_max = Some((value, source.to_owned()));
        }
        if let Some(value) = limits.time_max_ms {
            self.time_max_ms = Some((value, source.to_owned()));
        }
        self.no_new_issues = limits.no_new_issues.unwrap_or(self.no_new_issues);
        self.no_errors = limits.no_errors.unwrap_or(self.no_errors);
        self
    }
}

/// The budgets of a project, as its file says them.
#[derive(Debug)]
pub struct Budgets {
    pub file: PathBuf,
    /// Where in the file: `[budgets]`, or `[tool.tracepanel.budgets]`.
    pub section: String,
    all: Limits,
    patterns: Vec<(String, Matcher, Limits)>,
}

impl Budgets {
    /// The budgets in `text`, the file at `file`; none when it has no section for them.
    pub fn parse(file: &Path, text: &str) -> Result<Option<Self>, String> {
        let name = file.display();
        let doc: DocumentMut = text.parse().map_err(|error: toml_edit::TomlError| {
            format!("{name}: {}", error.to_string().trim_end())
        })?;
        let pyproject = file
            .file_name()
            .is_some_and(|name| name == "pyproject.toml");
        let (item, section) = if pyproject {
            (
                doc.get("tool")
                    .and_then(|tool| tool.get("tracepanel"))
                    .and_then(|tracepanel| tracepanel.get("budgets")),
                "tool.tracepanel.budgets",
            )
        } else {
            (doc.get("budgets"), "budgets")
        };
        let Some(item) = item else {
            return Ok(None);
        };
        let table = item
            .as_table_like()
            .ok_or_else(|| format!("{name}: {section} is a table: [{section}]"))?;
        let mut all = Limits::default();
        let mut patterns = Vec::new();
        for (key, item) in table.iter() {
            match item.as_table_like() {
                Some(rule) => {
                    let at = format!("{name} [{section}.\"{key}\"]");
                    let matcher = Matcher::parse(key, &at)?;
                    patterns.push((key.to_owned(), matcher, Limits::from_toml(rule, &at)?));
                }
                None => all.set(key, toml_raw(item), &format!("{name} [{section}]"))?,
            }
        }
        Ok(Some(Self {
            file: file.to_owned(),
            section: format!("[{section}]"),
            all,
            patterns,
        }))
    }

    /// The project's budgets, looked for from `start` up; none without a file or a section.
    pub fn find(start: &Path) -> Result<Option<Self>, String> {
        for directory in start.ancestors() {
            for file in ["tracepanel.toml", "pyproject.toml"] {
                let path = directory.join(file);
                if !path.is_file() {
                    continue;
                }
                let text = std::fs::read_to_string(&path)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
                if file == "pyproject.toml" && !has_tracepanel_section(&text) {
                    // A project's boundary, as the SDK's settings have it.
                    return Ok(None);
                }
                return Self::parse(&path, &text);
            }
        }
        Ok(None)
    }

    /// The rules `target` is held to: the defaults, the section's own keys, then each pattern that matches, the more
    /// specific ones last (in the file's order where they tie).
    pub(crate) fn rules(&self, target: &Target) -> Rules {
        let mut rules = Rules::default().with(&self.all, "budget");
        let mut matching: Vec<(usize, &(String, Matcher, Limits))> = self
            .patterns
            .iter()
            .filter(|(_, matcher, _)| matcher.matches(target))
            .enumerate()
            .collect();
        matching.sort_by_key(|(at, (_, matcher, _))| (matcher.specificity(), *at));
        for (_, (pattern, _, limits)) in matching {
            rules = rules.with(limits, &format!("budget {pattern}"));
        }
        rules
    }
}

fn has_tracepanel_section(text: &str) -> bool {
    text.parse::<DocumentMut>()
        .map(|doc| {
            doc.get("tool")
                .and_then(|tool| tool.get("tracepanel"))
                .is_some()
        })
        // A pyproject.toml that can't be read: say so when the budgets are read.
        .unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budgets(text: &str) -> Result<Option<Budgets>, String> {
        Budgets::parse(Path::new("tracepanel.toml"), text)
    }

    fn http<'a>(method: &'a str, route: &'a str) -> Target<'a> {
        Target {
            kind: "http",
            method,
            route,
            path: route,
            name: "",
        }
    }

    #[test]
    fn rules_by_pattern_the_more_specific_last() {
        let budgets = Budgets::parse(
            Path::new("tracepanel.toml"),
            "[budgets]
sql_max = 50
\"*\" = { no_errors = false }

[budgets.\"/api/*\"]
sql_max = 20
time_max_ms = 300

[budgets.\"GET /api/catalog/*\"]
sql_max = 10
no_new_issues = false

[budgets.\"task shop.tasks.*\"]
time_max_ms = 5000.5
",
        )
        .unwrap()
        .unwrap();

        assert_eq!(
            budgets.rules(&http("GET", "/api/catalog/products")),
            Rules {
                sql_max: Some((10, "budget GET /api/catalog/*".into())),
                time_max_ms: Some((300.0, "budget /api/*".into())),
                no_new_issues: false,
                no_errors: false,
            }
        );
        assert_eq!(
            budgets.rules(&http("POST", "/api/catalog/products")),
            Rules {
                sql_max: Some((20, "budget /api/*".into())),
                time_max_ms: Some((300.0, "budget /api/*".into())),
                no_new_issues: true,
                no_errors: false,
            }
        );
        assert_eq!(
            budgets.rules(&Target {
                kind: "task",
                method: "",
                route: "",
                path: "",
                name: "shop.tasks.send_digest",
            }),
            Rules {
                sql_max: Some((50, "budget".into())),
                time_max_ms: Some((5000.5, "budget task shop.tasks.*".into())),
                no_new_issues: true,
                no_errors: false,
            }
        );
    }

    #[test]
    fn a_bad_file_says_where_and_what() {
        assert_eq!(
            budgets("[budgets.\"GET /api/*\"]\nsql_limit = 10\n").unwrap_err(),
            "tracepanel.toml [budgets.\"GET /api/*\"]: unknown key sql_limit; a rule takes sql_max, time_max_ms, \
             no_new_issues, no_errors"
        );
        assert_eq!(
            budgets("[budgets.\"GET /api/*\"]\nsql_max = \"ten\"\n").unwrap_err(),
            "tracepanel.toml [budgets.\"GET /api/*\"]: sql_max is a whole number of queries, not \"ten\""
        );
        assert_eq!(
            budgets("[budgets]\ntime_max_ms = 0\n").unwrap_err(),
            "tracepanel.toml [budgets]: time_max_ms is a number of milliseconds above 0, not 0"
        );
        assert_eq!(
            budgets("[budgets]\nno_errors = \"yes\"\n").unwrap_err(),
            "tracepanel.toml [budgets]: no_errors is true or false, not \"yes\""
        );
        assert_eq!(
            budgets("[budgets.\"orders\"]\nsql_max = 1\n").unwrap_err(),
            "tracepanel.toml [budgets.\"orders\"]: a budget's pattern is `METHOD /path`, `/path`, a kind (task, \
             command, websocket, rpc, page) and a name, or `*`; * matches anything, e.g. \"GET /api/*\" or \
             \"task shop.tasks.*\""
        );
        assert_eq!(
            budgets("budgets = 3\n").unwrap_err(),
            "tracepanel.toml: budgets is a table: [budgets]"
        );
        assert_eq!(
            budgets("[budgets]\nsql_max = 1\n[budgets]\n").unwrap_err(),
            "tracepanel.toml: TOML parse error at line 3, column 2
  |
3 | [budgets]
  |  ^^^^^^^
duplicate key"
        );
        assert!(budgets("service = \"shop\"\n").unwrap().is_none());
    }

    #[test]
    fn rules_from_a_tool_call() {
        assert_eq!(
            Limits::from_json(
                &serde_json::json!({"sql_max": 10, "time_max_ms": 2.5, "no_errors": false})
            ),
            Ok(Limits {
                sql_max: Some(10),
                time_max_ms: Some(2.5),
                no_new_issues: None,
                no_errors: Some(false),
            })
        );
        assert_eq!(
            Limits::from_json(&serde_json::json!({"sql_max": -1})),
            Err("rules: sql_max is a whole number of queries, not -1".into())
        );
        assert_eq!(
            Limits::from_json(&serde_json::json!([1])),
            Err(
                "rules is an object of sql_max, time_max_ms, no_new_issues, no_errors, not [1]"
                    .into()
            )
        );
    }

    #[test]
    fn found_as_the_sdk_finds_its_settings() {
        let root = std::env::temp_dir().join(format!("tracepanel-budgets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let app = root.join("app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(root.join("tracepanel.toml"), "[budgets]\nsql_max = 5\n").unwrap();

        let found = Budgets::find(&app).unwrap().unwrap();
        assert_eq!(
            (found.file, found.section),
            (root.join("tracepanel.toml"), "[budgets]".into())
        );

        // A pyproject.toml without [tool.tracepanel] is the project's boundary.
        std::fs::write(app.join("pyproject.toml"), "[project]\nname = \"app\"\n").unwrap();
        assert!(Budgets::find(&app).unwrap().is_none());

        std::fs::write(
            app.join("pyproject.toml"),
            "[tool.tracepanel]\nservice = \"app\"\n\n[tool.tracepanel.budgets.\"GET /*\"]\nsql_max = 3\n",
        )
        .unwrap();
        let found = Budgets::find(&app).unwrap().unwrap();
        assert_eq!(found.section, "[tool.tracepanel.budgets]");
        assert_eq!(
            found.rules(&http("GET", "/")).sql_max,
            Some((3, "budget GET /*".into()))
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn wildcards() {
        assert!(glob("/api/*", "/api/orders/1"));
        assert!(glob("*/items", "/api/cart/items"));
        assert!(!glob("/api/*", "/admin/"));
        assert!(glob("/a*c*e", "/abcde"));
        assert!(!glob("/a*c*e", "/abcdf"));
    }
}
