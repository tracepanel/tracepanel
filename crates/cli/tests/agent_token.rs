//! The real agent where other machines reach it (`--listen tcp:0.0.0.0:PORT`, for an app in a container): it makes the
//! store's token, readable by its owner only and the same across restarts, and names the file. This machine sends
//! without it; another address of this machine's counts as another machine, and needs it.

use std::io::{BufRead, BufReader, Write};
use std::net::{IpAddr, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn store(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tracepanel-token-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

/// An agent on the store, listening for SDKs on `listen`; its first output lines, up to the one that says how to stop it.
fn start(dir: &Path, listen: &str) -> (Child, Vec<String>) {
    let mut agent = Command::new(env!("CARGO_BIN_EXE_tracepanel-agent"))
        .arg("--dir")
        .arg(dir)
        .args(["--listen", listen, "--otlp", "off"])
        .env("TRACEPANEL_CACHE_DIR", dir.join("cache"))
        .env_remove("TRACEPANEL_API_KEY")
        .env_remove("TRACEPANEL_AGENT_TOKEN")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut lines = Vec::new();
    let mut out = BufReader::new(agent.stdout.take().unwrap());
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        let mut line = String::new();
        if out.read_line(&mut line).unwrap() == 0 {
            break;
        }
        let stop = line.starts_with("Ctrl-C");
        lines.push(line.trim_end().to_owned());
        if stop {
            break;
        }
    }
    (agent, lines)
}

fn port(dir: &Path) -> u16 {
    let addr = std::fs::read_to_string(dir.join("agent.addr")).unwrap();
    addr.trim().rsplit_once(':').unwrap().1.parse().unwrap()
}

/// The agent's answer to a hello sent to `ip:port`.
fn hello(ip: IpAddr, port: u16, hello: &serde_json::Value) -> serde_json::Value {
    let mut stream = TcpStream::connect((ip, port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream.write_all(format!("{hello}\n").as_bytes()).unwrap();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

/// An address of this machine's other than loopback, where it has one (a route out: nothing is sent).
fn own_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

#[test]
fn where_other_machines_reach_it_they_need_the_stores_token() {
    let dir = store("open");
    let file = dir.join("agent.token");
    let (mut agent, lines) = start(&dir, "tcp:0.0.0.0:0");
    let port = port(&dir);
    let token = std::fs::read_to_string(&file).unwrap().trim().to_owned();

    assert_eq!(token.len(), 64);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    // The file, never the token.
    assert!(
        lines.contains(&format!(
            "  token    {} (other machines reach 0.0.0.0:0: they send it)",
            file.display()
        )),
        "{lines:?}"
    );
    assert!(!lines.iter().any(|line| line.contains(&token)));

    // This machine, as an SDK from before the token.
    let plain = serde_json::json!({"protocol": 1});
    assert_eq!(
        hello("127.0.0.1".parse().unwrap(), port, &plain),
        serde_json::json!({"ok": true})
    );

    if let Some(own) = own_address() {
        assert_eq!(hello(own, port, &plain)["ok"], false);
        let with_token = serde_json::json!({"protocol": 1, "token": token});
        assert_eq!(
            hello(own, port, &with_token),
            serde_json::json!({"ok": true})
        );
    }

    agent.kill().unwrap();
    agent.wait().unwrap();

    // Restarted, the same token: the containers keep theirs.
    let (mut agent, _) = start(&dir, "tcp:0.0.0.0:0");
    assert_eq!(std::fs::read_to_string(&file).unwrap().trim(), token);
    agent.kill().unwrap();
    agent.wait().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn for_this_machine_only_there_is_no_token() {
    let dir = store("local");
    let (mut agent, lines) = start(&dir, "tcp:127.0.0.1:0");

    assert!(!dir.join("agent.token").exists());
    assert!(
        !lines.iter().any(|line| line.starts_with("  token")),
        "{lines:?}"
    );

    agent.kill().unwrap();
    agent.wait().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
