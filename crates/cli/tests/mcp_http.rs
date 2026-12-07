//! The agent's console serves the MCP server at `/mcp`: to this machine, and with `TRACEPANEL_MCP_REMOTE=1` to others
//! with the agent's token in the store's `agent.token`, the same across restarts.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn store(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("tracepanel-mcp-http-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

/// An agent this test started: killed when dropped, so a failed assertion doesn't leave it running.
struct Agent(Child);

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The agent serving a console on a free port, with `TRACEPANEL_MCP_REMOTE` as given: it and the console's address.
fn start(dir: &Path, remote: bool) -> (Agent, String) {
    let _ = std::fs::remove_file(dir.join("console.addr"));
    let mut command = Command::new(env!("CARGO_BIN_EXE_tracepanel-agent"));
    command
        .arg("--dir")
        .arg(dir)
        .args(["--serve", "127.0.0.1:0", "--otlp", "off"])
        .env("TRACEPANEL_CACHE_DIR", dir.join("cache"))
        .env_remove("TRACEPANEL_API_KEY")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if remote {
        command.env("TRACEPANEL_MCP_REMOTE", "1");
    } else {
        command.env_remove("TRACEPANEL_MCP_REMOTE");
    }
    let agent = Agent(command.spawn().unwrap());
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        let text = std::fs::read_to_string(dir.join("console.addr")).unwrap_or_default();
        if let Some(address) = text.trim().strip_prefix("http://") {
            return (agent, address.trim_end_matches('/').to_owned());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("no console.addr");
}

/// An `initialize` POSTed to `/mcp` with `headers`: the response's status line.
fn initialize(address: &str, headers: &[&str]) -> String {
    let body = r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#;
    let mut stream = std::net::TcpStream::connect(address).unwrap();
    let mut request = format!(
        "POST /mcp HTTP/1.1\r\nConnection: close\r\nContent-Type: application/json\r\n\
         Accept: application/json, text/event-stream\r\nContent-Length: {}\r\n",
        body.len()
    );
    if !headers.iter().any(|header| header.starts_with("Host:")) {
        request += &format!("Host: {address}\r\n");
    }
    for header in headers {
        request += &format!("{header}\r\n");
    }
    request += "\r\n";
    request += body;
    stream.write_all(request.as_bytes()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response.lines().next().unwrap_or_default().to_owned()
}

#[test]
fn this_machine_always_others_with_the_opt_in_and_its_token() {
    let dir = store("remote");

    let (agent, address) = start(&dir, false);
    assert_eq!(initialize(&address, &[]), "HTTP/1.1 200 OK");
    assert_eq!(
        initialize(&address, &["Origin: https://evil.example"]),
        "HTTP/1.1 403 Forbidden"
    );
    assert_eq!(
        initialize(&address, &["Host: dev.example"]),
        "HTTP/1.1 403 Forbidden"
    );
    assert!(!dir.join("agent.token").exists());
    drop(agent);

    let (agent, address) = start(&dir, true);
    let token = std::fs::read_to_string(dir.join("agent.token")).unwrap();
    let token = token.trim().to_owned();
    assert_eq!(token.len(), 64);
    assert!(token.bytes().all(|byte| byte.is_ascii_hexdigit()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join("agent.token"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let bearer = format!("Authorization: Bearer {token}");
    // The token lets other machines in (their Host is theirs to name); from this machine a site's name stays
    // refused (DNS rebinding), token or not.
    assert_eq!(
        initialize(&address, &["Host: dev.example:8765", &bearer]),
        "HTTP/1.1 403 Forbidden"
    );
    assert_eq!(initialize(&address, &[&bearer]), "HTTP/1.1 200 OK");
    assert_eq!(
        initialize(&address, &["Authorization: Bearer guess"]),
        "HTTP/1.1 401 Unauthorized"
    );
    assert_eq!(initialize(&address, &[]), "HTTP/1.1 200 OK");
    drop(agent);

    // Restarted: the same token.
    let (agent, address) = start(&dir, true);
    assert_eq!(
        std::fs::read_to_string(dir.join("agent.token"))
            .unwrap()
            .trim(),
        token
    );
    assert_eq!(initialize(&address, &[&bearer]), "HTTP/1.1 200 OK");
    drop(agent);

    // Without the opt-in the token lets nobody in.
    let (agent, address) = start(&dir, false);
    assert_eq!(
        initialize(&address, &["Host: dev.example:8765", &bearer]),
        "HTTP/1.1 403 Forbidden"
    );
    drop(agent);
    std::fs::remove_dir_all(dir).unwrap();
}
