//! Who may use the console: this machine as before, other machines only with the store's token
//! (`tracepanel_protocol::access`).
//!
//! An app's own console that forwards here (Django's `/__tracepanel__/` in a container) and `curl` send it as
//! `Authorization: Bearer`. A browser on another machine opens any console address once with `?token=`: the answer
//! takes it out of the address (a 303 to the same one without it, so it stays out of the history and of `Referer`)
//! and sets a cookie for this console's port that carries it from then on, sent to this console only.

use axum::Router;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;
use std::net::SocketAddr;
use tracepanel_protocol::access::{Access, Refusal, same};

/// Set on a request from another machine that sent the token: `check_browser` leaves its `Host` alone.
#[derive(Clone, Copy)]
pub struct WithToken;

#[derive(Clone)]
struct Guard {
    access: Access,
    /// `tracepanel_token_<port>`: cookies don't keep ports apart, and two agents on one host have two tokens.
    cookie: String,
}

/// `router` with the access check, for the console served on `port`. A request whose peer isn't known (no
/// `ConnectInfo`) counts as another machine's.
pub fn guarded(router: Router, access: Access, port: u16) -> Router {
    let guard = Guard {
        access,
        cookie: format!("tracepanel_token_{port}"),
    };
    router.layer(axum::middleware::from_fn_with_state(guard, check))
}

async fn check(State(guard): State<Guard>, mut request: Request, next: Next) -> Response {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map_or(
            std::net::Ipv4Addr::UNSPECIFIED.into(),
            |ConnectInfo(addr)| addr.ip(),
        );
    // The one-time link: a page opened with `?token=`, from wherever.
    if let Some(token) = guard.access.token()
        && request.method() == Method::GET
        && let Some((linked, rest)) = from_query(request.uri().query())
        && same(linked.as_bytes(), token.as_bytes())
        && let Some(response) = link(&guard.cookie, token, request.uri().path(), &rest)
    {
        return response;
    }
    let headers = request.headers();
    let given = bearer(headers).or_else(|| cookie(headers, &guard.cookie));
    let refused = match guard.access.check(Some(peer), given) {
        Ok(()) => {
            if !tracepanel_protocol::access::is_local(peer) {
                request.extensions_mut().insert(WithToken);
            }
            return next.run(request).await;
        }
        Err(refused) => refused,
    };
    if guard.access.first(peer, refused) {
        eprintln!(
            "tracepanel-agent: refused the console to {peer}: {}",
            refused.reason()
        );
    }
    refusal(request.uri().path(), refused)
}

/// The answer to the one-time link: the same address without the token, and the cookie that carries it from now on.
fn link(name: &str, token: &str, path: &str, rest: &str) -> Option<Response> {
    let location = if rest.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{rest}")
    };
    let cookie = format!("{name}={token}; Path=/; HttpOnly; SameSite=Strict");
    let mut response = StatusCode::SEE_OTHER.into_response();
    let headers = response.headers_mut();
    headers.insert(header::LOCATION, HeaderValue::from_str(&location).ok()?);
    headers.insert(header::SET_COOKIE, HeaderValue::from_str(&cookie).ok()?);
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Some(response)
}

/// What a refused caller gets: a 401 that asks for the token (a 403 where the agent takes none), JSON for the API.
/// The console's pages and API are told how a browser or `curl` sends the token, `/mcp` how an MCP client does.
fn refusal(path: &str, refused: Refusal) -> Response {
    let (what, how) = if path == "/mcp" || path.starts_with("/mcp/") {
        ("MCP server", "send Authorization: Bearer <token>")
    } else {
        (
            "console",
            "open this address once with ?token=<token>, or send Authorization: Bearer <token>",
        )
    };
    let (status, text) = match refused {
        Refusal::LocalOnly => (
            StatusCode::FORBIDDEN,
            format!("This Tracepanel {what} answers this machine only."),
        ),
        Refusal::NoToken => (
            StatusCode::UNAUTHORIZED,
            format!(
                "This Tracepanel {what} answers other machines only with the agent's token, the one in \
                 agent.token in its store directory: {how}."
            ),
        ),
        Refusal::WrongToken => (
            StatusCode::UNAUTHORIZED,
            format!(
                "The token sent is not this agent's: this Tracepanel {what} takes the one in agent.token in its \
                 store directory ({how})."
            ),
        ),
    };
    let mut response = if path.starts_with("/api/") {
        (
            status,
            [(header::CONTENT_TYPE, "application/json")],
            json!({"error": text}).to_string(),
        )
            .into_response()
    } else {
        (status, text).into_response()
    };
    if status == StatusCode::UNAUTHORIZED {
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    }
    response
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
}

fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find_map(|(key, value)| (key == name).then_some(value))
}

/// `token` from a query, and the query without it.
fn from_query(query: Option<&str>) -> Option<(&str, String)> {
    let mut token = None;
    let mut rest = Vec::new();
    for pair in query?.split('&').filter(|pair| !pair.is_empty()) {
        match pair.strip_prefix("token=") {
            Some(value) if token.is_none() => token = Some(value),
            _ => rest.push(pair),
        }
    }
    Some((token?, rest.join("&")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_out_of_the_query() {
        assert_eq!(from_query(Some("token=abc")), Some(("abc", String::new())));
        assert_eq!(
            from_query(Some("trace=01J&token=abc&tab=sql")),
            Some(("abc", "trace=01J&tab=sql".to_owned()))
        );
        assert_eq!(from_query(Some("trace=01J")), None);
        assert_eq!(from_query(None), None);
    }

    #[test]
    fn the_cookie_of_this_console() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("a=1; tracepanel_token_7702=abc; tracepanel_token_7703=def"),
        );
        assert_eq!(cookie(&headers, "tracepanel_token_7702"), Some("abc"));
        assert_eq!(cookie(&headers, "tracepanel_token_7703"), Some("def"));
        assert_eq!(cookie(&headers, "tracepanel_token_1"), None);
    }
}
