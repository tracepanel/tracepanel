//! Who may use the agent: this machine always, other machines only with the store's token.
//!
//! An app in a container reaches the agent on the host only when the agent listens on an address other machines reach
//! too (`--listen tcp:0.0.0.0:PORT`, `--serve 0.0.0.0:PORT`). Its connections then come from another address than
//! loopback, as any other machine's. Those callers bring the token: in the hello on the SDKs' connection, as
//! `Authorization: Bearer` (or the console's cookie) over HTTP. Callers on loopback and on the unix socket need none.
//!
//! The token is `TRACEPANEL_AGENT_TOKEN` in the agent's environment, else `<dir>/agent.token`, made the first time it
//! is needed (readable by its owner only) and kept across restarts.

use std::collections::HashSet;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The token's file in the store's directory.
pub const TOKEN_FILE: &str = "agent.token";

/// The token itself, in the agent's environment (and the SDKs'), over the file.
pub const TOKEN_ENV: &str = "TRACEPANEL_AGENT_TOKEN";

/// Who may call: loopback only, or other machines too with the token.
#[derive(Clone, Default)]
pub struct Access {
    token: Option<Arc<str>>,
    /// The refusals said already, so an SDK that retries doesn't fill the log.
    said: Arc<Mutex<HashSet<(IpAddr, Refusal)>>>,
}

/// Why a caller from another machine is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Refusal {
    /// The agent listens for this machine only: it has no token to take.
    LocalOnly,
    NoToken,
    WrongToken,
}

impl Refusal {
    /// What the caller is told: what to set, never the token.
    pub fn reason(self) -> &'static str {
        match self {
            Self::LocalOnly => "this agent takes calls from this machine only",
            Self::NoToken => {
                "this agent takes calls from other machines only with its token: set TRACEPANEL_AGENT_TOKEN in the \
                 app's environment to the token in agent.token in the agent's store directory"
            }
            Self::WrongToken => {
                "the token (TRACEPANEL_AGENT_TOKEN) is not this agent's: use the one in agent.token in the agent's \
                 store directory"
            }
        }
    }
}

impl Access {
    /// Other machines may call, with `token`.
    pub fn with_token(token: &str) -> Self {
        Self {
            token: Some(token.into()),
            said: Arc::default(),
        }
    }

    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    /// Whether a caller from `peer` (none: the unix socket) that brings `given` may go on.
    pub fn check(&self, peer: Option<IpAddr>, given: Option<&str>) -> Result<(), Refusal> {
        if peer.is_none_or(is_local) {
            return Ok(());
        }
        let Some(token) = self.token.as_deref() else {
            return Err(Refusal::LocalOnly);
        };
        match given.map(str::trim).filter(|given| !given.is_empty()) {
            None => Err(Refusal::NoToken),
            Some(given) if same(given.as_bytes(), token.as_bytes()) => Ok(()),
            Some(_) => Err(Refusal::WrongToken),
        }
    }

    /// Whether `refusal` of `peer` is new: the agent says each one once.
    pub fn first(&self, peer: IpAddr, refusal: Refusal) -> bool {
        self.said
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert((peer, refusal))
    }
}

/// Loopback: this machine (`::ffff:127.0.0.1` too).
pub fn is_local(peer: IpAddr) -> bool {
    peer.to_canonical().is_loopback()
}

/// Whether other machines reach `HOST:PORT` (a bind address): any host but a loopback address or `localhost`.
pub fn reaches_others(address: &str) -> bool {
    let host = address
        .rsplit_once(':')
        .map_or(address, |(host, _)| host)
        .trim_start_matches('[')
        .trim_end_matches(']');
    if host.eq_ignore_ascii_case("localhost") {
        return false;
    }
    host.parse::<IpAddr>().map_or(true, |ip| !is_local(ip))
}

/// Equal, in a time that says nothing of where they differ.
pub fn same(given: &[u8], token: &[u8]) -> bool {
    given.len() == token.len() && given.iter().zip(token).fold(0, |all, (a, b)| all | (a ^ b)) == 0
}

/// Where the token came from.
#[derive(Debug, PartialEq, Eq)]
pub enum Source {
    Env,
    File(PathBuf),
}

/// The token: `env` (`TRACEPANEL_AGENT_TOKEN`) when set, else the store's `agent.token`, made the first time: 256
/// random bits from the system, readable by its owner only.
pub fn token(dir: &Path, env: Option<&str>) -> std::io::Result<(String, Source)> {
    if let Some(env) = env.map(str::trim).filter(|env| !env.is_empty()) {
        return Ok((env.to_owned(), Source::Env));
    }
    let file = dir.join(TOKEN_FILE);
    let kept = std::fs::read_to_string(&file).unwrap_or_default();
    if kept.trim().len() >= 32 {
        return Ok((kept.trim().to_owned(), Source::File(file)));
    }
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
    let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(&file)?, format!("{token}\n").as_bytes())?;
    Ok((token, Source::File(file)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OTHER: Option<IpAddr> = Some(IpAddr::V4(std::net::Ipv4Addr::new(172, 17, 0, 5)));

    #[test]
    fn this_machine_needs_no_token() {
        let access = Access::with_token("secret-token");
        for peer in [
            None,
            Some("127.0.0.1"),
            Some("127.8.0.1"),
            Some("::1"),
            Some("::ffff:127.0.0.1"),
        ] {
            let peer = peer.map(|peer| peer.parse().unwrap());
            assert_eq!(access.check(peer, None), Ok(()), "{peer:?}");
            assert_eq!(Access::default().check(peer, None), Ok(()), "{peer:?}");
        }
    }

    #[test]
    fn other_machines_need_the_token() {
        let access = Access::with_token("secret-token");
        assert_eq!(access.check(OTHER, Some("secret-token")), Ok(()));
        assert_eq!(access.check(OTHER, Some(" secret-token\n")), Ok(()));

        assert_eq!(access.check(OTHER, None), Err(Refusal::NoToken));
        assert_eq!(access.check(OTHER, Some("")), Err(Refusal::NoToken));
        assert_eq!(
            access.check(OTHER, Some("secret-tokem")),
            Err(Refusal::WrongToken)
        );
        assert_eq!(
            access.check(OTHER, Some("secret")),
            Err(Refusal::WrongToken)
        );
        let v6 = Some("fd00::5".parse().unwrap());
        assert_eq!(access.check(v6, None), Err(Refusal::NoToken));

        assert_eq!(
            Access::default().check(OTHER, Some("secret-token")),
            Err(Refusal::LocalOnly)
        );
    }

    #[test]
    fn each_refusal_is_said_once() {
        let access = Access::with_token("secret-token");
        let peer = OTHER.unwrap();
        assert!(access.first(peer, Refusal::NoToken));
        assert!(!access.first(peer, Refusal::NoToken));
        assert!(access.first(peer, Refusal::WrongToken));
        assert!(!access.clone().first(peer, Refusal::WrongToken));
    }

    #[test]
    fn addresses_other_machines_reach() {
        for address in [
            "0.0.0.0:7701",
            "[::]:7701",
            "192.168.1.20:7701",
            "172.17.0.1:0",
            "host.docker.internal:1",
        ] {
            assert!(reaches_others(address), "{address}");
        }
        for address in [
            "127.0.0.1:7701",
            "127.0.0.1:0",
            "[::1]:7701",
            "localhost:7701",
            "LOCALHOST:1",
        ] {
            assert!(!reaches_others(address), "{address}");
        }
    }

    #[test]
    fn the_token_from_the_environment_else_the_stores_file_made_once() {
        let dir = std::env::temp_dir().join(format!("tracepanel-access-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(TOKEN_FILE);

        assert_eq!(
            token(&dir, Some(" from-env ")).unwrap(),
            ("from-env".into(), Source::Env)
        );
        assert!(!file.exists());

        let (made, source) = token(&dir, None).unwrap();
        assert_eq!(source, Source::File(file.clone()));
        assert_eq!(made.len(), 64);
        assert!(made.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{made}\n"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }

        assert_eq!(
            token(&dir, Some("")).unwrap(),
            (made.clone(), Source::File(file.clone()))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
