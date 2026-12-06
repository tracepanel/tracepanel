//! The same server over MCP's Streamable HTTP transport, at `/mcp` on the console's port: for a client that takes only
//! a URL, or one outside the machine's shell (a devcontainer's, another machine's). rmcp serves the protocol (both its
//! eras, sessions for the earlier one); the tools and their answers are the stdio server's, byte for byte.
//!
//! The URL holds the options a client can't pass otherwise: `?values=1` (SQL parameters and variables' values, off
//! unless asked) and `?apps=1` (MCP Apps). Who may call: this machine only, as the console, with a `Host` of its own
//! (`localhost`, `127.0.0.1`, `[::1]`) and no `Origin` but a page on this machine's: another site's page (DNS
//! rebinding, a cross-site request) is refused. Other machines only with a token (`Authorization: Bearer`), which the
//! agent has only when `TRACEPANEL_MCP_REMOTE=1` started it.

use crate::{Handler, Server};
use axum::Router;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use tower_service::Service;

/// Where the console serves it.
pub const PATH: &str = "/mcp";

/// `TRACEPANEL_MCP_REMOTE=1`: other machines may call `/mcp`, with the token.
pub const REMOTE_ENV: &str = "TRACEPANEL_MCP_REMOTE";

/// The token's file in the store's directory.
pub const TOKEN_FILE: &str = "mcp.token";

type Mcp = StreamableHttpService<Handler, LocalSessionManager>;

/// One rmcp service per set of options a URL can ask for: each has its own sessions and its tools' list.
struct Services {
    /// By `values`, then `apps`.
    by_options: [[Mcp; 2]; 2],
    /// Other machines' token, when they may call.
    token: Option<String>,
}

/// `/mcp` for the store `server` reads, to merge into the console's router. `server` has its snapshot files and MCP
/// Apps set up as for stdio; a URL turns values and apps on. With `token`, other machines may call with it.
pub fn router(server: Server, token: Option<String>) -> Router {
    let service = |values: bool, apps: bool| {
        let mut server = server.clone();
        server.values = values;
        if !apps {
            server.apps = None;
        }
        let server = Arc::new(server);
        // Who may call is `access`'s: rmcp's checks of Host and Origin would refuse a remote client with the token.
        let config = StreamableHttpServerConfig::default()
            .disable_allowed_hosts()
            .disable_allowed_origins();
        StreamableHttpService::new(
            move || Ok(Handler(server.clone())),
            Arc::new(LocalSessionManager::default()),
            config,
        )
    };
    let services = Services {
        by_options: [
            [service(false, false), service(false, true)],
            [service(true, false), service(true, true)],
        ],
        token,
    };
    Router::new()
        .route(PATH, axum::routing::any(serve))
        .with_state(Arc::new(services))
}

async fn serve(State(services): State<Arc<Services>>, request: Request) -> Response {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip());
    if let Err(refused) = access(peer, request.headers(), services.token.as_deref()) {
        return refused.into_response();
    }
    let (values, apps) = match options(request.uri().query()) {
        Ok(options) => options,
        Err(error) => return (StatusCode::BAD_REQUEST, error).into_response(),
    };
    let mut service = services.by_options[usize::from(values)][usize::from(apps)].clone();
    match service.call(request).await {
        Ok(response) => response.map(axum::body::Body::new),
        Err(never) => match never {},
    }
}

/// `values` and `apps` from the URL's query: `1` or `true` turns one on, `0` or `false` leaves it off.
pub fn options(query: Option<&str>) -> Result<(bool, bool), String> {
    let (mut values, mut apps) = (false, false);
    for pair in query
        .unwrap_or("")
        .split('&')
        .filter(|pair| !pair.is_empty())
    {
        let (name, value) = pair.split_once('=').unwrap_or((pair, "1"));
        let on = match value {
            "1" | "true" => true,
            "0" | "false" => false,
            _ => return Err(format!("{name} takes 1 or 0, not {value}")),
        };
        match name {
            "values" => values = on,
            "apps" => apps = on,
            _ => return Err(format!("unknown option {name}: /mcp takes values and apps")),
        }
    }
    Ok((values, apps))
}

/// Why a call is refused: its status and what it says.
#[derive(Debug, PartialEq)]
pub struct Refused(pub StatusCode, pub &'static str);

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        let mut response = (self.0, self.1).into_response();
        if self.0 == StatusCode::UNAUTHORIZED {
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        response
    }
}

/// Whether a call from `peer` (unknown: another machine's) with `headers` may go on, when other machines may call with
/// `token`.
pub fn access(
    peer: Option<IpAddr>,
    headers: &HeaderMap,
    token: Option<&str>,
) -> Result<(), Refused> {
    let text = |name| {
        headers
            .get(name)
            .map(|value| value.to_str().unwrap_or("\u{0}"))
    };
    if let Some(origin) = text(header::ORIGIN)
        && !local_origin(origin)
    {
        return Err(Refused(
            StatusCode::FORBIDDEN,
            "Forbidden: /mcp takes no calls from other sites' pages (Origin)",
        ));
    }
    if let Some(authorization) = text(header::AUTHORIZATION) {
        let given = authorization.strip_prefix("Bearer ").unwrap_or("");
        return match token {
            Some(token) if same(given.trim().as_bytes(), token.as_bytes()) => Ok(()),
            _ => Err(Refused(
                StatusCode::UNAUTHORIZED,
                "Unauthorized: not the token",
            )),
        };
    }
    if !peer.is_some_and(|peer| peer.to_canonical().is_loopback()) {
        return Err(if token.is_some() {
            Refused(
                StatusCode::UNAUTHORIZED,
                "Unauthorized: from another machine, /mcp takes the token in the store's mcp.token \
                 (Authorization: Bearer)",
            )
        } else {
            Refused(
                StatusCode::FORBIDDEN,
                "Forbidden: /mcp answers this machine only; TRACEPANEL_MCP_REMOTE=1 on the agent opens it to \
                 others, with a token",
            )
        });
    }
    if !text(header::HOST).is_some_and(local_host) {
        return Err(Refused(
            StatusCode::FORBIDDEN,
            "Forbidden: /mcp answers a Host of localhost, 127.0.0.1 or [::1]",
        ));
    }
    Ok(())
}

/// `localhost`, `127.0.0.1` or `[::1]`, with a port or without.
fn local_host(host: &str) -> bool {
    let name = match host.rsplit_once(':') {
        Some((name, port)) if !name.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    matches!(name, "localhost" | "127.0.0.1" | "[::1]")
}

/// A page on this machine: `http(s)://` and a local host.
fn local_origin(origin: &str) -> bool {
    origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        .is_some_and(local_host)
}

/// Equal, in a time that says nothing of where they differ.
fn same(given: &[u8], token: &[u8]) -> bool {
    given.len() == token.len() && given.iter().zip(token).fold(0, |all, (a, b)| all | (a ^ b)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        pairs
            .iter()
            .map(|(name, value)| {
                (
                    header::HeaderName::from_static(name),
                    HeaderValue::from_static(value),
                )
            })
            .collect()
    }

    const LOCAL: Option<IpAddr> = Some(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
    const OTHER: Option<IpAddr> = Some(IpAddr::V4(std::net::Ipv4Addr::new(10, 0, 0, 5)));

    #[test]
    fn the_options_of_a_url() {
        assert_eq!(options(None), Ok((false, false)));
        assert_eq!(options(Some("values=1")), Ok((true, false)));
        assert_eq!(options(Some("apps=true&values=0")), Ok((false, true)));
        assert_eq!(options(Some("values&apps")), Ok((true, true)));
        assert_eq!(
            options(Some("value=1")),
            Err("unknown option value: /mcp takes values and apps".into())
        );
        assert_eq!(
            options(Some("values=yes")),
            Err("values takes 1 or 0, not yes".into())
        );
    }

    #[test]
    fn this_machine_with_its_own_host() {
        for host in [
            "127.0.0.1:8765",
            "localhost:8765",
            "[::1]:8765",
            "localhost",
        ] {
            assert_eq!(
                access(LOCAL, &headers(&[("host", host)]), None),
                Ok(()),
                "{host}"
            );
        }
        let v6 = Some("::1".parse().unwrap());
        assert_eq!(access(v6, &headers(&[("host", "[::1]:1")]), None), Ok(()));

        assert_eq!(
            access(LOCAL, &headers(&[("host", "evil.example:8765")]), None),
            Err(Refused(
                StatusCode::FORBIDDEN,
                "Forbidden: /mcp answers a Host of localhost, 127.0.0.1 or [::1]"
            ))
        );
    }

    #[test]
    fn pages_of_other_sites_are_refused() {
        let page = |origin| {
            access(
                LOCAL,
                &headers(&[("host", "127.0.0.1:1"), ("origin", origin)]),
                None,
            )
        };

        assert_eq!(page("http://localhost:6274"), Ok(()));
        assert_eq!(page("http://127.0.0.1:3000"), Ok(()));

        for origin in [
            "https://evil.example",
            "null",
            "http://127.0.0.1.evil.example",
            "file://",
        ] {
            assert_eq!(
                page(origin),
                Err(Refused(
                    StatusCode::FORBIDDEN,
                    "Forbidden: /mcp takes no calls from other sites' pages (Origin)"
                )),
                "{origin}"
            );
        }
    }

    #[test]
    fn other_machines_only_with_the_token() {
        let host = ("host", "dev.example:8765");

        assert_eq!(
            access(OTHER, &headers(&[host]), None),
            Err(Refused(
                StatusCode::FORBIDDEN,
                "Forbidden: /mcp answers this machine only; TRACEPANEL_MCP_REMOTE=1 on the agent opens it to \
                 others, with a token"
            ))
        );
        assert_eq!(
            access(None, &headers(&[("host", "127.0.0.1:1")]), None)
                .unwrap_err()
                .0,
            StatusCode::FORBIDDEN
        );

        assert_eq!(
            access(OTHER, &headers(&[host]), Some("s3cret")),
            Err(Refused(
                StatusCode::UNAUTHORIZED,
                "Unauthorized: from another machine, /mcp takes the token in the store's mcp.token \
                 (Authorization: Bearer)"
            ))
        );
        let wrong = Err(Refused(
            StatusCode::UNAUTHORIZED,
            "Unauthorized: not the token",
        ));
        assert_eq!(
            access(
                OTHER,
                &headers(&[host, ("authorization", "Bearer s3cre")]),
                Some("s3cret")
            ),
            wrong
        );
        assert_eq!(
            access(
                OTHER,
                &headers(&[host, ("authorization", "s3cret")]),
                Some("s3cret")
            ),
            wrong
        );
        // Without TRACEPANEL_MCP_REMOTE there is no token: none is right.
        assert_eq!(
            access(
                LOCAL,
                &headers(&[host, ("authorization", "Bearer s3cret")]),
                None
            ),
            wrong
        );

        assert_eq!(
            access(
                OTHER,
                &headers(&[host, ("authorization", "Bearer s3cret")]),
                Some("s3cret")
            ),
            Ok(())
        );
        // Still no other site's page.
        assert_eq!(
            access(
                OTHER,
                &headers(&[
                    host,
                    ("authorization", "Bearer s3cret"),
                    ("origin", "https://evil.example")
                ]),
                Some("s3cret")
            )
            .unwrap_err()
            .0,
            StatusCode::FORBIDDEN
        );
    }
}
