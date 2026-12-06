//! The SDK command `mcp install` writes without `--command`: the project's, found from the directory up to the
//! repository's root. A project that depends on Tracepanel's Python, JavaScript or Go SDK gets the command that SDK
//! runs the MCP server with (on the store it keeps); a Java project, or none, gets the agent itself.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sdk {
    Python,
    JavaScript,
    Go,
    Java,
}

impl Sdk {
    fn name(self) -> &'static str {
        match self {
            Sdk::Python => "Python",
            Sdk::JavaScript => "JavaScript",
            Sdk::Go => "Go",
            Sdk::Java => "Java",
        }
    }
}

/// A project found, and the file that told.
#[derive(Debug, PartialEq)]
pub struct Found {
    pub sdk: Sdk,
    pub dir: PathBuf,
    pub sign: String,
}

/// The command for a project: None for the agent's own (Java).
#[derive(Debug, PartialEq)]
pub struct Choice {
    pub command: Option<Vec<String>>,
    /// How it was chosen, as `uv.lock: a Python project`.
    pub why: String,
}

/// Where programs are looked for: PATH, and where `go install` puts them.
pub struct Programs {
    pub path: Vec<PathBuf>,
    pub go_bin: Option<PathBuf>,
}

impl Programs {
    pub fn from_env() -> Programs {
        let path = std::env::var_os("PATH")
            .map(|path| std::env::split_paths(&path).collect())
            .unwrap_or_default();
        let var = |name| std::env::var_os(name).filter(|value| !value.is_empty());
        let go_bin = var("GOBIN").map(PathBuf::from).or_else(|| {
            var("GOPATH")
                .and_then(|path| std::env::split_paths(&path).next())
                .or_else(|| {
                    var(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                        .map(|home| Path::new(&home).join("go"))
                })
                .map(|path| path.join("bin"))
        });
        Programs { path, go_bin }
    }

    /// The program `name` on PATH.
    pub fn which(&self, name: &str) -> Option<PathBuf> {
        let name = if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_owned()
        };
        self.path
            .iter()
            .map(|dir| dir.join(&name))
            .find(|file| executable(file))
    }
}

fn executable(file: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.metadata()
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    file.is_file()
}

fn read(file: &Path) -> String {
    std::fs::read_to_string(file).unwrap_or_default()
}

/// Whether `text` names the package `name` as a dependency: the name alone, after a quote, space or line's start and
/// before what can't go on a package's name (`tracepanel>=0.17`, not `tracepanel-example`).
fn names(text: &str, name: &str) -> bool {
    let is_name = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    text.match_indices(name).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + name.len()..].chars().next();
        before.is_none_or(|c| c.is_whitespace() || "\"'".contains(c))
            && after.is_none_or(|c| !is_name(c))
    })
}

fn python(dir: &Path) -> Option<String> {
    let uses = |text: &str| names(text, "tracepanel") || names(text, "django-tracepanel");
    let pyproject = read(&dir.join("pyproject.toml"));
    if uses(&pyproject) || pyproject.contains("[tool.tracepanel]") {
        return Some("pyproject.toml".into());
    }
    let mut requirements: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.starts_with("requirements") && name.ends_with(".txt"))
        .collect();
    requirements.sort();
    requirements.into_iter().find(|name| {
        read(&dir.join(name))
            .lines()
            .any(|line| uses(line.trim_start()))
    })
}

/// The projects in `dir`, in order: Python, JavaScript, Go, Java.
fn projects(dir: &Path) -> Vec<Found> {
    let mut found = Vec::new();
    let mut add = |sdk, sign: &str| {
        found.push(Found {
            sdk,
            dir: dir.to_owned(),
            sign: sign.into(),
        });
    };
    if let Some(sign) = python(dir) {
        add(Sdk::Python, &sign);
    }
    if read(&dir.join("package.json")).contains("\"@tracepanel/js\"") {
        add(Sdk::JavaScript, "package.json");
    }
    if read(&dir.join("go.mod")).contains("github.com/tracepanel/tracepanel-go") {
        add(Sdk::Go, "go.mod");
    }
    if let Some(sign) = ["pom.xml", "build.gradle.kts", "build.gradle"]
        .into_iter()
        .find(|file| read(&dir.join(file)).contains("tracepanel"))
    {
        add(Sdk::Java, sign);
    }
    found
}

/// `start` and the directories above it, up to the repository's root (the one with `.git`).
fn upward(start: &Path) -> impl Iterator<Item = &Path> {
    let mut done = false;
    start.ancestors().take_while(move |dir| {
        let take = !done;
        done = dir.join(".git").exists();
        take
    })
}

/// The projects in the nearest directory, from `start` up, that has one.
pub fn find(start: &Path) -> Vec<Found> {
    upward(start)
        .map(projects)
        .find(|found| !found.is_empty())
        .unwrap_or_default()
}

/// The first of `files` in `dir` or above it.
fn nearest(dir: &Path, files: &[&str]) -> Option<(PathBuf, String)> {
    upward(dir).find_map(|dir| {
        files
            .iter()
            .find(|file| dir.join(file).exists())
            .map(|file| (dir.to_owned(), (*file).to_owned()))
    })
}

fn words(line: &str) -> Vec<String> {
    line.split(' ').map(str::to_owned).collect()
}

/// The command for the project `found`, from `root` (where the configs go, and the coding agents run it).
pub fn choose(found: &Found, programs: &Programs) -> Choice {
    let sign = &found.sign;
    let name = found.sdk.name();
    match found.sdk {
        Sdk::Python => {
            if let Some((_, lock)) = nearest(&found.dir, &["uv.lock"]) {
                return Choice {
                    command: Some(words("uv run tracepanel mcp")),
                    why: format!("{sign}, {lock}: a Python project with uv"),
                };
            }
            let script = if cfg!(windows) {
                "Scripts/tracepanel.exe"
            } else {
                "bin/tracepanel"
            };
            if let Some(venv) = [".venv", "venv"]
                .into_iter()
                .find(|venv| executable(&found.dir.join(venv).join(script)))
            {
                return Choice {
                    command: Some(vec![
                        found.dir.join(venv).join(script).display().to_string(),
                        "mcp".into(),
                    ]),
                    why: format!("{sign}: a Python project; tracepanel from its {venv}"),
                };
            }
            match programs.which("tracepanel") {
                // In an activated virtualenv: the coding agent may not have it on PATH.
                Some(file)
                    if file
                        .parent()
                        .and_then(Path::parent)
                        .is_some_and(|venv| venv.join("pyvenv.cfg").is_file()) =>
                {
                    Choice {
                        command: Some(vec![file.display().to_string(), "mcp".into()]),
                        why: format!(
                            "{sign}: a Python project; tracepanel from the virtualenv on PATH"
                        ),
                    }
                }
                Some(_) => Choice {
                    command: Some(words("tracepanel mcp")),
                    why: format!("{sign}: a Python project; tracepanel is on PATH"),
                },
                None => Choice {
                    command: None,
                    why: format!(
                        "{sign}: a Python project, but no tracepanel command: pip install tracepanel"
                    ),
                },
            }
        }
        Sdk::JavaScript => {
            let lock = nearest(
                &found.dir,
                &[
                    "pnpm-lock.yaml",
                    "bun.lock",
                    "bun.lockb",
                    "yarn.lock",
                    "package-lock.json",
                ],
            );
            let line = match &lock {
                Some((_, lock)) if lock == "pnpm-lock.yaml" => "pnpm exec tracepanel mcp",
                Some((_, lock)) if lock.starts_with("bun.") => "bun run tracepanel mcp",
                // Yarn 1 says what it runs on stdout, where the MCP messages go, unless --silent.
                Some((dir, _)) if dir.join(".yarnrc.yml").is_file() => "yarn tracepanel mcp",
                Some((_, lock)) if lock == "yarn.lock" => "yarn --silent tracepanel mcp",
                _ => "npx @tracepanel/js mcp",
            };
            let sign = match lock {
                Some((_, lock)) => format!("{sign}, {lock}"),
                None => sign.clone(),
            };
            Choice {
                command: Some(words(line)),
                why: format!("{sign}: a {name} project"),
            }
        }
        Sdk::Go => {
            let installed = programs.which("tracepanel").filter(|file| {
                programs
                    .go_bin
                    .as_ref()
                    .is_some_and(|bin| file.parent() == Some(bin.as_path()))
            });
            match installed {
                Some(_) => Choice {
                    command: Some(words("tracepanel mcp")),
                    why: format!("{sign}: a Go project; tracepanel from go install is on PATH"),
                },
                None => Choice {
                    command: Some(words(
                        "go run github.com/tracepanel/tracepanel-go/cmd/tracepanel mcp",
                    )),
                    why: format!(
                        "{sign}: a Go project; the SDK's command, at the version go.mod requires"
                    ),
                },
            }
        }
        Sdk::Java => Choice {
            command: None,
            why: format!("{sign}: a Java project, served by the agent"),
        },
    }
}

/// The line on another project found beside the chosen one: its command, to give as `--command`.
pub fn also(found: &Found, programs: &Programs, agent: &str) -> String {
    let choice = choose(found, programs);
    let line = choice
        .command
        .map_or_else(|| format!("{agent} mcp"), |words| words.join(" "));
    format!(
        "Also a {} project ({}): --command \"{line}\" writes its command",
        found.sdk.name(),
        found.sign
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A new empty directory, a repository's root (`.git`) so the search stops there.
    fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("tracepanel-project-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        for (file, text) in files {
            let file = dir.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        dir
    }

    fn program(file: &Path) {
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn none() -> Programs {
        Programs {
            path: Vec::new(),
            go_bin: None,
        }
    }

    /// The command chosen in `dir`, as a line, and why.
    fn chosen(dir: &Path, programs: &Programs) -> (String, String) {
        let found = find(dir);
        let choice = choose(&found[0], programs);
        (
            choice
                .command
                .map_or("(agent)".into(), |words| words.join(" ")),
            choice.why,
        )
    }

    const PYPROJECT: &str =
        "[project]\nname = \"tracepanel-example\"\ndependencies = [\"tracepanel>=0.17\"]\n";

    #[test]
    fn package_names() {
        assert!(names("dependencies = [\"tracepanel>=0.17\"]", "tracepanel"));
        assert!(names("\"tracepanel[django]\"", "tracepanel"));
        assert!(names("tracepanel==0.17.0", "tracepanel"));
        assert!(names("tracepanel = \"^0.17\"", "tracepanel"));
        assert!(!names("name = \"tracepanel-example\"", "tracepanel"));
        assert!(!names("[tool.tracepanel]", "tracepanel"));
        assert!(!names("\"django-tracepanel\"", "tracepanel"));
        assert!(names("\"django-tracepanel\"", "django-tracepanel"));
    }

    #[test]
    fn python_with_uv() {
        let dir = project(
            "uv",
            &[
                ("pyproject.toml", PYPROJECT),
                ("uv.lock", ""),
                ("shop/views.py", ""),
            ],
        );
        assert_eq!(
            chosen(&dir, &none()),
            (
                "uv run tracepanel mcp".into(),
                "pyproject.toml, uv.lock: a Python project with uv".into()
            )
        );
        // From a directory inside the project, as the SDKs find their settings.
        assert_eq!(
            chosen(&dir.join("shop"), &none()).0,
            "uv run tracepanel mcp"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn python_without_uv() {
        let dir = project(
            "pip",
            &[("requirements-dev.txt", "pytest\ndjango-tracepanel>=0.17\n")],
        );
        let path = dir.join("tools");
        program(&path.join("tracepanel"));
        let programs = Programs {
            path: vec![path.clone()],
            go_bin: None,
        };
        assert_eq!(
            chosen(&dir, &programs),
            (
                "tracepanel mcp".into(),
                "requirements-dev.txt: a Python project; tracepanel is on PATH".into()
            )
        );

        // An activated virtualenv's: by its full path.
        std::fs::create_dir_all(dir.join("env")).unwrap();
        std::fs::write(dir.join("env/pyvenv.cfg"), "").unwrap();
        program(&dir.join("env/bin/tracepanel"));
        let venv = Programs {
            path: vec![dir.join("env/bin")],
            go_bin: None,
        };
        let script = dir.join("env/bin/tracepanel").display().to_string();
        assert_eq!(
            chosen(&dir, &venv),
            (
                format!("{script} mcp"),
                "requirements-dev.txt: a Python project; tracepanel from the virtualenv on PATH"
                    .into()
            )
        );

        // The project's .venv, first.
        program(&dir.join(".venv/bin/tracepanel"));
        let script = dir.join(".venv/bin/tracepanel").display().to_string();
        assert_eq!(
            chosen(&dir, &programs),
            (
                format!("{script} mcp"),
                "requirements-dev.txt: a Python project; tracepanel from its .venv".into()
            )
        );
        std::fs::remove_dir_all(&dir).unwrap();

        let dir = project(
            "bare",
            &[("pyproject.toml", "[tool.tracepanel]\ndir = \".tp\"\n")],
        );
        assert_eq!(
            chosen(&dir, &none()),
            (
                "(agent)".into(),
                "pyproject.toml: a Python project, but no tracepanel command: pip install tracepanel".into()
            )
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn javascript_by_its_lockfile() {
        let package = "{\"dependencies\": {\"@tracepanel/js\": \"^0.17.0\"}}";
        for (lock, line) in [
            (None, "npx @tracepanel/js mcp"),
            (Some("package-lock.json"), "npx @tracepanel/js mcp"),
            (Some("pnpm-lock.yaml"), "pnpm exec tracepanel mcp"),
            (Some("bun.lock"), "bun run tracepanel mcp"),
            (Some("bun.lockb"), "bun run tracepanel mcp"),
            (Some("yarn.lock"), "yarn --silent tracepanel mcp"),
        ] {
            let mut files = vec![("package.json", package)];
            files.extend(lock.map(|lock| (lock, "")));
            let dir = project("js", &files);
            let why = match lock {
                Some(lock) => format!("package.json, {lock}: a JavaScript project"),
                None => "package.json: a JavaScript project".into(),
            };
            assert_eq!(chosen(&dir, &none()), (line.into(), why));
            std::fs::remove_dir_all(dir).unwrap();
        }

        // Yarn 2 and later (.yarnrc.yml); the workspace's lockfile, above the package.
        let dir = project(
            "yarn",
            &[
                ("yarn.lock", ""),
                (".yarnrc.yml", ""),
                ("apps/web/package.json", package),
            ],
        );
        assert_eq!(
            chosen(&dir.join("apps/web"), &none()),
            (
                "yarn tracepanel mcp".into(),
                "package.json, yarn.lock: a JavaScript project".into()
            )
        );
        std::fs::remove_dir_all(dir).unwrap();

        // Without the SDK: not a project of it.
        let dir = project(
            "other",
            &[("package.json", "{\"name\": \"tracepanel-site\"}")],
        );
        assert_eq!(find(&dir), Vec::new());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn go_installed_or_go_run() {
        let dir = project(
            "go",
            &[(
                "go.mod",
                "module shop\n\nrequire github.com/tracepanel/tracepanel-go v0.17.0\n",
            )],
        );
        assert_eq!(
            chosen(&dir, &none()),
            (
                "go run github.com/tracepanel/tracepanel-go/cmd/tracepanel mcp".into(),
                "go.mod: a Go project; the SDK's command, at the version go.mod requires".into()
            )
        );

        let bin = dir.join("gopath/bin");
        program(&bin.join("tracepanel"));
        let programs = Programs {
            path: vec![bin.clone()],
            go_bin: Some(bin),
        };
        assert_eq!(
            chosen(&dir, &programs),
            (
                "tracepanel mcp".into(),
                "go.mod: a Go project; tracepanel from go install is on PATH".into()
            )
        );
        // Another tracepanel on PATH (the Python one): not the Go command.
        let programs = Programs {
            go_bin: Some(dir.join("go/bin")),
            ..programs
        };
        assert_eq!(
            chosen(&dir, &programs).0,
            "go run github.com/tracepanel/tracepanel-go/cmd/tracepanel mcp"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn java_runs_the_agent() {
        let dir = project(
            "java",
            &[(
                "build.gradle.kts",
                "implementation(\"dev.tracepanel:tracepanel-java:0.17.0\")\n",
            )],
        );
        assert_eq!(
            chosen(&dir, &none()),
            (
                "(agent)".into(),
                "build.gradle.kts: a Java project, served by the agent".into()
            )
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_nearest_directory_and_the_repository_root() {
        let package = "{\"devDependencies\": {\"@tracepanel/js\": \"0.17.0\"}}";
        let dir = project(
            "monorepo",
            &[
                ("package.json", package),
                ("pnpm-lock.yaml", ""),
                ("api/pyproject.toml", PYPROJECT),
                ("api/uv.lock", ""),
                ("api/app/main.py", ""),
            ],
        );
        assert_eq!(
            chosen(&dir.join("api/app"), &none()).0,
            "uv run tracepanel mcp"
        );
        assert_eq!(chosen(&dir, &none()).0, "pnpm exec tracepanel mcp");

        // Both in one directory: Python first, and the other said.
        std::fs::write(dir.join("pyproject.toml"), PYPROJECT).unwrap();
        let found = find(&dir);
        assert_eq!(
            found.iter().map(|found| found.sdk).collect::<Vec<_>>(),
            vec![Sdk::Python, Sdk::JavaScript]
        );
        assert_eq!(
            also(&found[1], &none(), "tracepanel-agent"),
            "Also a JavaScript project (package.json): --command \"pnpm exec tracepanel mcp\" writes its command"
        );

        // Not above the repository's root.
        let inner = dir.join("api/app");
        std::fs::create_dir_all(inner.join(".git")).unwrap();
        assert_eq!(find(&inner), Vec::new());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
