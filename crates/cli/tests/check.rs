//! `tracepanel-agent check` in CI: the verdict on the traces a test run left, its exit code, and GitHub's annotations.

use std::path::{Path, PathBuf};
use std::process::Command;
use tracepanel_protocol::{Batch, Thresholds};

fn example(name: &str) -> serde_json::Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/examples")
        .join(name);
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// A project with `tracepanel.toml` (when given) and a store of these examples, as the agent writes them.
fn project(name: &str, budgets: Option<&str>, examples: &[&str]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("tracepanel-check-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join(".tracepanel")).unwrap();
    let root = root.canonicalize().unwrap();
    if let Some(budgets) = budgets {
        std::fs::write(root.join("tracepanel.toml"), budgets).unwrap();
    }
    let docs: Vec<serde_json::Value> = examples.iter().map(|name| example(name)).collect();
    let mut store = tracepanel_store_local::Store::open(&tracepanel_store_local::path_in(
        &root.join(".tracepanel"),
    ))
    .unwrap();
    let batch = Batch {
        frame: serde_json::to_vec(&docs).unwrap(),
        max_traces: Some(1000),
        thresholds: Thresholds::default(),
    };
    let mut traces = batch.decode().unwrap();
    for trace in &mut traces {
        tracepanel_analysis::apply(trace, &batch.thresholds);
    }
    store.write(&traces).unwrap();
    root
}

/// The agent's check run in `root`: (exit code, stdout, stderr).
fn check(root: &Path, args: &[&str]) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_tracepanel-agent"))
        .arg("check")
        .args(args)
        .current_dir(root)
        .output()
        .unwrap();
    (
        output.status.code().unwrap(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[test]
fn within_the_budgets_it_passes() {
    let root = project(
        "pass",
        Some("[budgets.\"GET /fixed/\"]\nsql_max = 5\n"),
        &["python-django-fixed.json"],
    );

    assert_eq!(
        check(&root, &["--budgets"]),
        (
            0,
            String::from(
                "PASS  GET /fixed/: 3 rules hold

01M4GPC1ESW50X1ZHJJ3ZNP7VM  GET /fixed/ → 200 · 6 ms · 2 SQL (0.4 ms) · view blog.views.post_list_fixed
  ok   no errors
  ok   no new issues (0 fixed, 0 still there, vs no earlier trace)
  ok   sql 2 ≤ 5 (budget GET /fixed/)

rules: no errors, no new issues; budgets tracepanel.toml [budgets]
"
            ),
            String::new()
        )
    );
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn over_the_budgets_it_fails_with_annotations() {
    let root = project(
        "fail",
        Some("[budgets]\nsql_max = 10\n"),
        &["python-django-n-plus-one.json", "python-django-fixed.json"],
    );

    assert_eq!(
        check(&root, &["--budgets", "--format", "github", "--query", "kind:http"]),
        (
            1,
            String::from(
                "FAIL  1 of 2 endpoints broke their rules

01M4GPC1BHG83SW8X460V23TM0  GET / → 200 · 28 ms · 151 SQL (3 ms) · view blog.views.post_list
  ok   no errors
  FAIL new issue: N+1: 50 similar queries · SELECT auth_user at blog/post_list.html (rendered from blog/views.py:28 in post_list)
  FAIL new issue: N+1: 50 similar queries · SELECT blog_category at blog/post_list.html (rendered from blog/views.py:28 in post_list)
  FAIL new issue: N+1: 50 similar queries · SELECT blog_tag at blog/post_list.html (rendered from blog/views.py:28 in post_list)
  FAIL sql 151 > 10 (budget)

01M4GPC1ESW50X1ZHJJ3ZNP7VM  GET /fixed/ → 200 · 6 ms · 2 SQL (0.4 ms) · view blog.views.post_list_fixed
  ok   no errors
  ok   no new issues (0 fixed, 0 still there, vs no earlier trace)
  ok   sql 2 ≤ 10 (budget)

rules: no errors, no new issues; budgets tracepanel.toml [budgets]
::error file=blog/views.py,line=28,title=Tracepanel check%3A GET /::new issue: N+1: 50 similar queries · SELECT auth_user at blog/post_list.html (rendered from blog/views.py:28 in post_list)
::error file=blog/views.py,line=28,title=Tracepanel check%3A GET /::new issue: N+1: 50 similar queries · SELECT blog_category at blog/post_list.html (rendered from blog/views.py:28 in post_list)
::error file=blog/views.py,line=28,title=Tracepanel check%3A GET /::new issue: N+1: 50 similar queries · SELECT blog_tag at blog/post_list.html (rendered from blog/views.py:28 in post_list)
::error title=Tracepanel check%3A GET /::sql 151 > 10 (budget)
"
            ),
            String::new()
        )
    );
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn what_it_cant_check_exits_2() {
    let bad = project(
        "bad",
        Some("[budgets]\nsql_max = \"ten\"\n"),
        &["python-django-fixed.json"],
    );
    let none = project("none", None, &["python-django-fixed.json"]);

    assert_eq!(
        check(&bad, &[]),
        (
            2,
            String::new(),
            format!(
                "tracepanel-agent check: {} [budgets]: sql_max is a whole number of queries, not \"ten\"\n",
                bad.join("tracepanel.toml").display()
            )
        )
    );
    assert_eq!(
        check(&none, &["--budgets"]),
        (
            2,
            String::new(),
            format!(
                "tracepanel-agent check: No budgets: no [budgets] in tracepanel.toml (or [tool.tracepanel.budgets] in \
                 pyproject.toml) from {} up.\n",
                none.display()
            )
        )
    );
    assert_eq!(
        check(&none, &["--query", "route:/nowhere"]),
        (
            2,
            String::new(),
            "tracepanel-agent check: No traces match `route:/nowhere`: find_traces shows what was recorded.\n".into()
        )
    );
    std::fs::remove_dir_all(&bad).unwrap();
    std::fs::remove_dir_all(&none).unwrap();
}
