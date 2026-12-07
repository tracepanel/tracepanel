//! Which browsers' requests the agent's HTTP servers (the console, and anything else on its port) answer.
//!
//! The servers listen on this machine, so any page the developer opens may try them. Two ways in are closed here:
//!
//! - DNS rebinding: a site's name made to resolve to 127.0.0.1 turns its page into one of the console's own origin,
//!   free to read the traces and to call everything. Its requests carry that name in `Host`, so a `Host` must be one
//!   no outside site can own: `localhost` and its subdomains, an IP address, a name under `.internal` (a container's
//!   `host.docker.internal`), or a name the console was told to serve on.
//! - Cross-site requests: another site's page may still send what a browser sends without asking first (a form's
//!   POST, an image's GET). What changes something (any method but GET and HEAD, and EXPLAIN, which runs the query in
//!   the app) is refused when the browser says the page is another site's: its `Origin`, or `Sec-Fetch-Site`.
//!
//! Callers that are not browsers (the SDKs' console proxies, `curl`, other agents) send a local `Host` and no
//! `Origin`, and pass both.

/// Why a request is refused, and what it is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// `Host` is a name an outside site may own: a page of that site after DNS rebinding.
    Host,
    /// A request that changes something, from another site's page.
    CrossSite,
}

impl Refusal {
    pub fn reason(self) -> &'static str {
        match self {
            Self::Host => {
                "Forbidden: the Tracepanel agent answers a Host of localhost, 127.0.0.1, [::1] or another IP address \
                 (or the name given to --serve); this one may be another site's name pointed at this machine (DNS \
                 rebinding)"
            }
            Self::CrossSite => {
                "Forbidden: the Tracepanel agent takes no requests that change something from another site's page \
                 (Origin, Sec-Fetch-Site)"
            }
        }
    }
}

/// What the checks read of a request: its method, path and headers (`None`: not sent, or not text).
#[derive(Debug, Clone, Copy, Default)]
pub struct Request<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub host: Option<&'a str>,
    pub origin: Option<&'a str>,
    /// `Sec-Fetch-Site`: `same-origin`, `same-site`, `cross-site` or `none`, from the browser (pages can't set it).
    pub fetch_site: Option<&'a str>,
    pub content_type: Option<&'a str>,
    /// The header an SDK's console proxy puts on what it forwards (`Tracepanel-Console`).
    pub via_app: bool,
}

/// Both checks: `Host` (with `names`, the ones the console was told to serve on), then cross-site requests.
pub fn check(request: &Request, names: &[String]) -> Result<(), Refusal> {
    check_host(request.host, names)?;
    check_site(request)
}

/// Whether `host` (a `Host` header, `name[:port]`) is one no outside site can own. Without one, the caller is no
/// browser (every browser sends it).
pub fn check_host(host: Option<&str>, names: &[String]) -> Result<(), Refusal> {
    let Some(host) = host else {
        return Ok(());
    };
    let name = name_of(host);
    let named = |given: &String| {
        let given = given.trim_end_matches('.');
        !given.is_empty() && given.eq_ignore_ascii_case(name)
    };
    if local_name(name) || ip_address(name) || under(name, "internal") || names.iter().any(named) {
        Ok(())
    } else {
        Err(Refusal::Host)
    }
}

/// Whether a request that changes something comes from another site's page. One that changes nothing passes: a page
/// of another site can't read the answer (the console allows only local pages to, `local_origin`).
pub fn check_site(request: &Request) -> Result<(), Refusal> {
    if !changes(request.method, request.path) {
        return Ok(());
    }
    let cross = request
        .fetch_site
        .is_some_and(|site| site.trim().eq_ignore_ascii_case("cross-site"));
    let Some(origin) = request.origin else {
        // No Origin: not a browser, or a GET (an image, a link) that says where it comes from in Sec-Fetch-Site only.
        return if cross {
            Err(Refusal::CrossSite)
        } else {
            Ok(())
        };
    };
    if local_origin(origin) || request.host.is_some_and(|host| same_origin(origin, host)) {
        return Ok(());
    }
    // Another origin, on what a browser sends only after a CORS preflight, which the agent never allows: this page
    // didn't send it to the agent but to its own app, whose console proxy forwards it (with the page's Origin, to the
    // agent's Host). Unless the browser says it came from another site.
    if needs_preflight(request) && !cross {
        return Ok(());
    }
    Err(Refusal::CrossSite)
}

/// A page on this machine: `http(s)://` and a host of `localhost` (or a subdomain of it), `127.0.0.1` or `[::1]`, with
/// a port or without. Browsers resolve these to this machine themselves: no site can own them.
pub fn local_origin(origin: &str) -> bool {
    origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        .is_some_and(|rest| local_name(name_of(rest)))
}

/// `localhost`, a subdomain of it, `127.0.0.1` or `[::1]`, any case, with a final dot or without.
pub fn local_name(name: &str) -> bool {
    let name = name.trim_end_matches('.');
    matches!(name, "127.0.0.1" | "[::1]")
        || name.eq_ignore_ascii_case("localhost")
        || under(name, "localhost")
}

/// What changes something: any method but GET, HEAD and OPTIONS (a preflight, which the agent never allows), and
/// EXPLAIN, a GET that runs the query in the app (ANALYZE executes it).
fn changes(method: &str, path: &str) -> bool {
    let read = ["GET", "HEAD", "OPTIONS"]
        .iter()
        .any(|safe| method.eq_ignore_ascii_case(safe));
    !read || path.trim_end_matches('/') == "/api/explain"
}

/// What a page of another site can't send without a preflight: another method than GET, HEAD and POST, a body that
/// isn't a form's or text, or a header of the SDKs' own.
fn needs_preflight(request: &Request) -> bool {
    let simple_method = ["GET", "HEAD", "POST"]
        .iter()
        .any(|simple| request.method.eq_ignore_ascii_case(simple));
    let simple_body = request.content_type.is_none_or(|value| {
        let essence = value.split(';').next().unwrap_or("").trim();
        [
            "application/x-www-form-urlencoded",
            "multipart/form-data",
            "text/plain",
        ]
        .iter()
        .any(|simple| essence.eq_ignore_ascii_case(simple))
    });
    !simple_method || !simple_body || request.via_app
}

/// `origin` is `http(s)://` + `host`: the page is the console's own (on an address the Host check allowed).
fn same_origin(origin: &str, host: &str) -> bool {
    origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        .is_some_and(|rest| rest.eq_ignore_ascii_case(host))
}

/// The name in `name[:port]` (an IPv6 address keeps its brackets).
fn name_of(host: &str) -> &str {
    let host = host.trim();
    match host.rsplit_once(':') {
        Some((name, port)) if !name.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    }
}

/// An IP address, as browsers write one in `Host`: dotted IPv4, or IPv6 in brackets. Reached without DNS: no
/// rebinding.
fn ip_address(name: &str) -> bool {
    match name
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    {
        Some(v6) => v6.parse::<std::net::Ipv6Addr>().is_ok(),
        None => name.parse::<std::net::Ipv4Addr>().is_ok(),
    }
}

/// `name` is a subdomain of `domain` (`a.localhost`), any case, with a final dot or without.
fn under(name: &str, domain: &str) -> bool {
    let name = name.trim_end_matches('.');
    name.len() > domain.len() + 1
        && name.as_bytes()[name.len() - domain.len() - 1] == b'.'
        && name[name.len() - domain.len()..].eq_ignore_ascii_case(domain)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(host: &str) -> Result<(), Refusal> {
        check_host(Some(host), &["devbox.lan".into()])
    }

    #[test]
    fn hosts_no_outside_site_can_own() {
        for given in [
            "localhost",
            "localhost:7702",
            "LOCALHOST:7702",
            "localhost.:7702",
            "app.localhost:7702",
            "127.0.0.1:7702",
            "127.0.0.1",
            "[::1]:7702",
            "[::1]",
            "192.168.1.20:7702",
            "[fd00::5]:7702",
            "host.docker.internal:7702",
            "host.containers.internal",
            "devbox.lan:7702",
            "DEVBOX.LAN",
        ] {
            assert_eq!(host(given), Ok(()), "{given}");
        }
        assert_eq!(check_host(None, &[]), Ok(()));
    }

    #[test]
    fn names_a_site_may_own_are_refused() {
        for given in [
            "evil.example:7702",
            "evil.example",
            "127.0.0.1.nip.io:7702",
            "localhost.evil.example",
            "evillocalhost:7702",
            "internal",
            "2130706433:7702",
            "[::1",
            "",
            "devbox.lan.evil.example",
        ] {
            assert_eq!(host(given), Err(Refusal::Host), "{given}");
        }
        assert_eq!(
            check_host(Some("myapp.test:7702"), &[String::new()]),
            Err(Refusal::Host)
        );
    }

    fn request<'a>(method: &'a str, origin: Option<&'a str>) -> Request<'a> {
        Request {
            method,
            path: "/api/store",
            host: Some("127.0.0.1:7702"),
            origin,
            ..Request::default()
        }
    }

    #[test]
    fn writes_from_this_machines_pages_and_other_callers() {
        // curl, an SDK's proxy, another agent: no Origin.
        assert_eq!(check_site(&request("DELETE", None)), Ok(()));
        // The console's own page, and other local pages.
        for origin in [
            "http://127.0.0.1:7702",
            "http://localhost:5173",
            "https://app.localhost",
            "http://[::1]:7702",
        ] {
            assert_eq!(
                check_site(&request("POST", Some(origin))),
                Ok(()),
                "{origin}"
            );
        }
        // The console on another address the Host check allowed: its own origin.
        let lan = Request {
            host: Some("192.168.1.20:7702"),
            ..request("POST", Some("http://192.168.1.20:7702"))
        };
        assert_eq!(check_site(&lan), Ok(()));
        // A local page whose request the browser calls cross-site (localhost to 127.0.0.1).
        let local = Request {
            fetch_site: Some("cross-site"),
            ..request("DELETE", Some("http://localhost:5173"))
        };
        assert_eq!(check_site(&local), Ok(()));
    }

    #[test]
    fn writes_forwarded_by_an_apps_console_proxy() {
        // A page of the app on a name of its own: its proxy forwards the page's Origin, to the agent's Host. A
        // DELETE, a JSON body or the SDKs' header: no other site's page could have sent it.
        let clear = request("DELETE", Some("http://myapp.test:5173"));
        assert_eq!(check_site(&clear), Ok(()));
        let ingest = Request {
            path: "/api/ingest",
            content_type: Some("application/json"),
            ..request("POST", Some("http://myapp.test:5173"))
        };
        assert_eq!(check_site(&ingest), Ok(()));
        let via = Request {
            via_app: true,
            ..request("POST", Some("http://myapp.test:8000"))
        };
        assert_eq!(check_site(&via), Ok(()));
        let same = Request {
            fetch_site: Some("same-origin"),
            ..clear
        };
        assert_eq!(check_site(&same), Ok(()));
    }

    #[test]
    fn writes_from_other_sites_are_refused() {
        // A form's POST, a text body: sent without a preflight.
        for content_type in [
            None,
            Some("text/plain"),
            Some("application/x-www-form-urlencoded"),
            Some("multipart/form-data; boundary=x"),
            Some("TEXT/PLAIN;charset=UTF-8"),
        ] {
            let post = Request {
                path: "/api/snapshot/01ARZ3NDEKTSV4RRFFQ69G5FAV",
                content_type,
                ..request("POST", Some("https://evil.example"))
            };
            assert_eq!(
                check_site(&post),
                Err(Refusal::CrossSite),
                "{content_type:?}"
            );
        }
        for origin in [
            "null",
            "http://127.0.0.1.nip.io",
            "https://203.0.113.5",
            "file://",
        ] {
            assert_eq!(
                check_site(&request("POST", Some(origin))),
                Err(Refusal::CrossSite),
                "{origin}"
            );
        }
        // The browser says it is another site's, whatever the request.
        let said = Request {
            fetch_site: Some("cross-site"),
            content_type: Some("application/json"),
            ..request("DELETE", Some("https://evil.example"))
        };
        assert_eq!(check_site(&said), Err(Refusal::CrossSite));
        let no_origin = Request {
            fetch_site: Some("cross-site"),
            ..request("POST", None)
        };
        assert_eq!(check_site(&no_origin), Err(Refusal::CrossSite));
    }

    #[test]
    fn explain_runs_the_query_so_it_is_a_write() {
        let explain = |fetch_site, origin| Request {
            method: "GET",
            path: "/api/explain",
            host: Some("127.0.0.1:7702"),
            origin,
            fetch_site,
            ..Request::default()
        };
        // An image or a no-cors fetch from another site.
        assert_eq!(
            check_site(&explain(Some("cross-site"), None)),
            Err(Refusal::CrossSite)
        );
        assert_eq!(
            check_site(&explain(None, Some("https://evil.example"))),
            Err(Refusal::CrossSite)
        );
        assert_eq!(check_site(&explain(Some("same-origin"), None)), Ok(()));
        assert_eq!(check_site(&explain(None, None)), Ok(()));

        // Reads aren't checked: another site's page can't read the answers.
        let read = Request {
            path: "/api/traces",
            ..explain(Some("cross-site"), Some("https://evil.example"))
        };
        assert_eq!(check_site(&read), Ok(()));
    }

    #[test]
    fn both_checks() {
        let rebound = Request {
            host: Some("evil.example:7702"),
            ..request("GET", None)
        };
        assert_eq!(check(&rebound, &[]), Err(Refusal::Host));
        assert_eq!(check(&request("GET", None), &[]), Ok(()));
        assert_eq!(
            check(&request("POST", Some("https://evil.example")), &[]),
            Err(Refusal::CrossSite)
        );
    }

    #[test]
    fn local_origins() {
        for origin in [
            "http://localhost",
            "http://localhost:3000",
            "https://a.b.localhost:1",
            "http://127.0.0.1:8000",
            "http://[::1]:8000",
        ] {
            assert!(local_origin(origin), "{origin}");
        }
        for origin in [
            "https://evil.example",
            "http://localhost.evil.example",
            "http://192.168.1.20",
            "null",
            "localhost:3000",
        ] {
            assert!(!local_origin(origin), "{origin}");
        }
    }
}
