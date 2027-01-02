//! `tracepanel-agent mcp install` and `mcp uninstall` run in a project: what they write, what they say, and that a
//! second run and an uninstall leave the project as it was.

use std::path::{Path, PathBuf};
use std::process::Command;

fn project(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("tracepanel-install-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

/// The agent run in `dir` with nothing on PATH: (exit code, stdout).
fn agent(dir: &Path, args: &[&str]) -> (i32, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_tracepanel-agent"))
        .args(args)
        .current_dir(dir)
        .env("PATH", "")
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
    (
        output.status.code().unwrap(),
        String::from_utf8(output.stdout).unwrap(),
    )
}

fn read(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap()
}

#[test]
fn no_client_files_sets_up_claude_code() {
    let dir = project("none");
    let exe = Path::new(env!("CARGO_BIN_EXE_tracepanel-agent"));
    let command = serde_json::Value::from(exe.display().to_string());

    let (code, out) = agent(&dir, &["mcp", "install"]);

    assert_eq!(code, 0);
    assert_eq!(
        out,
        format!(
            "Command: {} mcp (no Python, JavaScript or Go project with Tracepanel here; tracepanel-agent isn't on PATH: the full path to this one)
No coding agent's files here: setting up Claude Code. For others: {} mcp install --client cursor, vscode, codex or all
.mcp.json: added for Claude Code
  \"mcpServers\": {{ \"tracepanel\": {{\"type\": \"stdio\", \"command\": {command}, \"args\": [\"mcp\"]}} }}
AGENTS.md: added the instructions, between <!-- tracepanel:start --> and <!-- tracepanel:end -->
Claude Code asks to approve the servers in .mcp.json the first time it starts here.
",
            exe.display(),
            exe.display()
        )
    );
    assert_eq!(
        read(&dir, ".mcp.json"),
        format!(
            "{{
  \"mcpServers\": {{
    \"tracepanel\": {{
      \"type\": \"stdio\",
      \"command\": {command},
      \"args\": [\"mcp\"]
    }}
  }}
}}
"
        )
    );
    assert!(read(&dir, "AGENTS.md").starts_with("<!-- tracepanel:start -->\n## Tracepanel\n"));

    // Again: the AGENTS.md it wrote isn't a sign of Codex, and every file stays byte for byte.
    let files = |dir: &Path| {
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| {
                let path = entry.unwrap().path();
                let text = std::fs::read(&path).unwrap_or_default();
                (path, text)
            })
            .collect();
        files.sort();
        files
    };
    let before = files(&dir);

    let (code, out) = agent(&dir, &["mcp", "install"]);

    assert_eq!(code, 0);
    assert_eq!(
        out,
        format!(
            "Command: {} mcp (no Python, JavaScript or Go project with Tracepanel here; tracepanel-agent isn't on PATH: the full path to this one)
Found: Claude Code (.mcp.json)
.mcp.json: already set up for Claude Code
AGENTS.md: the instructions are up to date
Claude Code asks to approve the servers in .mcp.json the first time it starts here.
",
            exe.display()
        )
    );

    assert_eq!(files(&dir), before);

    let (code, out) = agent(&dir, &["mcp", "uninstall"]);

    assert_eq!(code, 0);
    assert_eq!(
        out,
        ".mcp.json: removed \"tracepanel\"; nothing else was left, so the file too
AGENTS.md: removed the instructions; nothing else was left, so the file too
"
    );
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_project_gets_its_sdks_command() {
    let dir = project("python");
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::create_dir_all(dir.join("shop")).unwrap();
    std::fs::write(
        dir.join("pyproject.toml"),
        "[project]\nname = \"shop\"\ndependencies = [\"django-tracepanel>=0.17\"]\n",
    )
    .unwrap();
    std::fs::write(dir.join("uv.lock"), "").unwrap();
    let shop = dir.join("shop");

    let (code, out) = agent(
        &shop,
        &[
            "mcp",
            "install",
            "--no-instructions",
            "--dir",
            ".tp",
            "--values",
            "--apps",
            // As the SDK's CLI passes it: the hint names the command that was run.
            "--invoked-as",
            "uv run tracepanel mcp install",
        ],
    );

    assert_eq!(code, 0);
    assert_eq!(
        out,
        "Command: uv run tracepanel mcp --dir .tp --values --apps (pyproject.toml, uv.lock: a Python project with uv)
No coding agent's files here: setting up Claude Code. For others: uv run tracepanel mcp install --client cursor, vscode, codex or all
.mcp.json: added for Claude Code
  \"mcpServers\": { \"tracepanel\": {\"type\": \"stdio\", \"command\": \"uv\", \"args\": [\"run\", \"tracepanel\", \"mcp\", \"--dir\", \".tp\", \"--values\", \"--apps\"]} }
Claude Code asks to approve the servers in .mcp.json the first time it starts here.
"
    );

    // With a JavaScript project there too: Python's, and the other said.
    std::fs::remove_file(shop.join(".mcp.json")).unwrap();
    std::fs::write(
        dir.join("package.json"),
        "{\"devDependencies\": {\"@tracepanel/js\": \"^0.17.0\"}}",
    )
    .unwrap();
    std::fs::write(dir.join("pnpm-lock.yaml"), "").unwrap();

    let (code, out) = agent(&dir, &["mcp", "install", "--no-instructions"]);

    assert_eq!(code, 0);
    assert!(out.starts_with(
        "Command: uv run tracepanel mcp (pyproject.toml, uv.lock: a Python project with uv)
Also a JavaScript project (package.json): --command \"pnpm exec tracepanel mcp\" writes its command
"
    ));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn every_client_next_to_what_is_there() {
    let dir = project("all");
    let files = [
        (
            ".vscode/mcp.json",
            "{\n\t// Ours.\n\t\"servers\": {\n\t\t\"github\": {\"type\": \"http\", \"url\": \"https://api.githubcopilot.com/mcp/\"},\n\t\t\"tracepanel\": {\"type\": \"stdio\", \"command\": \"uv\", \"args\": [\"run\", \"tracepanel\", \"mcp\"]}\n\t}\n}\n",
        ),
        (
            ".cursor/mcp.json",
            "{\"mcpServers\": {\"tracepanel\": {\"command\": \"tracepanel-agent\", \"args\": [\"mcp\"]}}}\n",
        ),
        (".codex/config.toml", "model = \"gpt-5\"\n"),
        ("CLAUDE.md", "# Project\n"),
        ("AGENTS.md", "# Agents\n"),
    ];
    for (file, text) in files {
        std::fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
        std::fs::write(dir.join(file), text).unwrap();
    }
    let install = [
        "mcp",
        "install",
        "--client",
        "all",
        "--command",
        "uv run tracepanel mcp",
    ];

    let (code, out) = agent(&dir, &install);

    assert_eq!(code, 1);
    assert_eq!(
        out,
        "Command: uv run tracepanel mcp (as given)
.mcp.json: added for Claude Code and VS Code
  \"mcpServers\": { \"tracepanel\": {\"type\": \"stdio\", \"command\": \"uv\", \"args\": [\"run\", \"tracepanel\", \"mcp\"]} }
.cursor/mcp.json: left as is: its \"tracepanel\" runs `tracepanel-agent mcp`, not `uv run tracepanel mcp`; --force replaces it
.codex/config.toml: added for Codex
  [mcp_servers.tracepanel] command = \"uv\", args = [\"run\", \"tracepanel\", \"mcp\"]
.vscode/mcp.json: removed \"tracepanel\", which VS Code now reads from .mcp.json
AGENTS.md: added the instructions, between <!-- tracepanel:start --> and <!-- tracepanel:end -->
CLAUDE.md: added the instructions, between <!-- tracepanel:start --> and <!-- tracepanel:end -->
Claude Code asks to approve the servers in .mcp.json the first time it starts here.
VS Code's Copilot reads .mcp.json in a trusted workspace.
Codex reads .codex/config.toml only in a project you trust.
"
    );
    let vscode = "{\n\t// Ours.\n\t\"servers\": {\n\t\t\"github\": {\"type\": \"http\", \"url\": \"https://api.githubcopilot.com/mcp/\"}\n\t}\n}\n";
    assert_eq!(read(&dir, ".vscode/mcp.json"), vscode);
    assert_eq!(
        read(&dir, ".codex/config.toml"),
        "model = \"gpt-5\"\n\n[mcp_servers.tracepanel]\ncommand = \"uv\"\nargs = [\"run\", \"tracepanel\", \"mcp\"]\n"
    );
    assert_eq!(read(&dir, ".cursor/mcp.json"), files[1].1);

    let mut forced = install.to_vec();
    forced.push("--force");
    let (code, out) = agent(&dir, &forced);

    assert_eq!(code, 0);
    assert!(out.contains(".cursor/mcp.json: replaced \"tracepanel\" for Cursor (--force)\n"));

    let snapshot: Vec<String> = files.iter().map(|(file, _)| read(&dir, file)).collect();
    let (code, out) = agent(&dir, &install);

    assert_eq!(code, 0);
    assert_eq!(
        out,
        "Command: uv run tracepanel mcp (as given)
.mcp.json: already set up for Claude Code and VS Code
.cursor/mcp.json: already set up for Cursor
.codex/config.toml: already set up for Codex
AGENTS.md: the instructions are up to date
CLAUDE.md: the instructions are up to date
Claude Code asks to approve the servers in .mcp.json the first time it starts here.
VS Code's Copilot reads .mcp.json in a trusted workspace.
Codex reads .codex/config.toml only in a project you trust.
"
    );
    let again: Vec<String> = files.iter().map(|(file, _)| read(&dir, file)).collect();
    assert_eq!(again, snapshot);

    let (code, _) = agent(&dir, &["mcp", "uninstall"]);

    assert_eq!(code, 0);
    assert!(!dir.join(".mcp.json").exists());
    assert!(!dir.join(".cursor").exists());
    for (file, text) in &files[2..] {
        assert_eq!(read(&dir, file), *text, "{file}");
    }
    assert_eq!(read(&dir, files[0].0), vscode);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_file_that_isnt_json_is_left_as_is() {
    let dir = project("broken");
    std::fs::write(dir.join(".mcp.json"), "{\"mcpServers\": {").unwrap();

    let (code, out) = agent(
        &dir,
        &[
            "mcp",
            "install",
            "--no-instructions",
            "--command",
            "tracepanel mcp",
        ],
    );

    assert_eq!(code, 1);
    assert_eq!(
        out,
        "Command: tracepanel mcp (as given)
Found: Claude Code (.mcp.json)
.mcp.json: left as is: not valid JSON at line 1, column 17: a key or } expected
Claude Code asks to approve the servers in .mcp.json the first time it starts here.
"
    );
    assert_eq!(read(&dir, ".mcp.json"), "{\"mcpServers\": {");
    assert!(!dir.join("AGENTS.md").exists());

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn http_configs_name_the_consoles_url() {
    let dir = project("http");
    std::fs::create_dir_all(dir.join(".tracepanel")).unwrap();
    std::fs::write(
        dir.join(".tracepanel/console.addr"),
        "http://127.0.0.1:8765/\n",
    )
    .unwrap();

    let (code, out) = agent(
        &dir,
        &[
            "mcp",
            "install",
            "--http",
            "--values",
            "--client",
            "all",
            "--no-instructions",
        ],
    );

    assert_eq!(code, 0, "{out}");
    assert_eq!(
        out,
        "URL: http://127.0.0.1:8765/mcp?values=1 (the console's /mcp, this machine only. Its port is the console's: \
         an agent an SDK starts serves it on any free one, which changes when the agent restarts, and the configs \
         then point nowhere. Give the console a fixed port (`tracepanel-agent --serve 127.0.0.1:8765`) or keep \
         stdio, the default; HTTP is for clients that reach the agent only over the network (a devcontainer, \
         another machine))
.mcp.json: added for Claude Code and VS Code
  \"mcpServers\": { \"tracepanel\": {\"type\": \"http\", \"url\": \"http://127.0.0.1:8765/mcp?values=1\"} }
.cursor/mcp.json: added for Cursor
  \"mcpServers\": { \"tracepanel\": {\"url\": \"http://127.0.0.1:8765/mcp?values=1\"} }
.codex/config.toml: added for Codex
  [mcp_servers.tracepanel] url = \"http://127.0.0.1:8765/mcp?values=1\"
Claude Code asks to approve the servers in .mcp.json the first time it starts here.
VS Code's Copilot reads .mcp.json in a trusted workspace.
Codex reads .codex/config.toml only in a project you trust.
"
    );
    let json = |file| serde_json::from_str::<serde_json::Value>(&read(&dir, file)).unwrap();
    let url = "http://127.0.0.1:8765/mcp?values=1";
    assert_eq!(
        json(".mcp.json"),
        serde_json::json!({"mcpServers": {"tracepanel": {"type": "http", "url": url}}})
    );
    assert_eq!(
        json(".cursor/mcp.json"),
        serde_json::json!({"mcpServers": {"tracepanel": {"url": url}}})
    );
    assert!(!dir.join(".vscode").exists());
    assert_eq!(
        read(&dir, ".codex/config.toml"),
        format!("[mcp_servers.tracepanel]\nurl = \"{url}\"\n")
    );

    // Again: nothing changes.
    let (code, out) = agent(
        &dir,
        &[
            "mcp",
            "install",
            "--http",
            "--values",
            "--client",
            "claude",
            "--no-instructions",
        ],
    );
    assert_eq!(code, 0);
    assert!(
        out.contains(".mcp.json: already set up for Claude Code"),
        "{out}"
    );

    // No console running: nothing written.
    std::fs::remove_file(dir.join(".tracepanel/console.addr")).unwrap();
    std::fs::remove_file(dir.join(".mcp.json")).unwrap();
    let (code, out) = agent(&dir, &["mcp", "install", "--http"]);
    assert_eq!(code, 1);
    assert_eq!(
        out,
        format!(
            "no console runs for {}: start the app (the agent it starts serves one) or \
             `tracepanel-agent --serve 127.0.0.1:8765`, then run this again\n",
            dir.join(".tracepanel").display()
        )
    );
    assert!(!dir.join(".mcp.json").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_older_vscode_server_runs_from_mcp_json() {
    let dir = project("vscode");
    std::fs::create_dir_all(dir.join(".vscode")).unwrap();
    std::fs::write(
        dir.join(".vscode/mcp.json"),
        "{\"servers\": {\"tracepanel\": {\"type\": \"stdio\", \"command\": \"tracepanel-agent\", \"args\": [\"mcp\"]}}}\n",
    )
    .unwrap();
    let install = [
        "mcp",
        "install",
        "--client",
        "vscode",
        "--no-instructions",
        "--command",
        "uv run tracepanel mcp",
    ];

    let (code, out) = agent(&dir, &install);

    assert_eq!(code, 1);
    assert_eq!(
        out,
        "Command: uv run tracepanel mcp (as given)
.mcp.json: added for VS Code
  \"mcpServers\": { \"tracepanel\": {\"type\": \"stdio\", \"command\": \"uv\", \"args\": [\"run\", \"tracepanel\", \"mcp\"]} }
.vscode/mcp.json: left as is: its \"tracepanel\" runs `tracepanel-agent mcp`, not `uv run tracepanel mcp`; VS Code runs the one in .mcp.json too, --force removes it
VS Code's Copilot reads .mcp.json in a trusted workspace.
"
    );

    let mut forced = install.to_vec();
    forced.push("--force");
    let (code, out) = agent(&dir, &forced);

    assert_eq!(code, 0);
    assert_eq!(
        out,
        "Command: uv run tracepanel mcp (as given)
.mcp.json: already set up for VS Code
.vscode/mcp.json: removed \"tracepanel\", which VS Code now reads from .mcp.json
VS Code's Copilot reads .mcp.json in a trusted workspace.
"
    );
    assert!(!dir.join(".vscode").exists());

    let (code, out) = agent(&dir, &["mcp", "uninstall", "--client", "vscode"]);

    assert_eq!(code, 0);
    assert_eq!(
        out,
        ".mcp.json: removed \"tracepanel\"; nothing else was left, so the file too\n"
    );
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);

    std::fs::remove_dir_all(&dir).unwrap();
}
