// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! Live link checking. Report-only: prints findings, never edits anything.

use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, OnceLock};
use std::time::Duration;

use regex::Regex;

use crate::builder::{self, render_generated};
use crate::error::Fail;
use crate::net::{is_global, port_number, urlsplit};
use crate::py::{self, PyPath};

static URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r#"https://[^{})"<>]+"#,
        py::class_body(crate::pyunicode::SPACE)
    ))
    .expect("pattern")
});
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) drdebits-linkcheck";

// HTTP statuses that indicate definitive link rot rather than a network or
// CDN hiccup. Everything else (403/429/5xx, timeouts, TLS errors, resets,
// transient DNS failures) is merely unreachable from this network and must
// not be reported as dead.
const DEAD_HTTP_STATUSES: [u16; 2] = [404, 410];

// Hosts that time out on GitHub's runners because they block cloud address
// ranges, and two ATO pages that answer the runners 403 while the rest of
// their host answers. From a residential connection on 29 September 2026 every
// one resolved (issue 113). The advice-and-guidance page answered the
// 18 October 2026 run "UNREACHABLE 403" (run 39174483634, issue 134) and
// answered 200 with its own title from a residential connection on
// 19 October 2026. The OAIC host answered the 12 November 2026 run 403
// (run 43211724201, issue 134) and, on 13 November 2026, answered a
// residential connection with a Cloudflare challenge page, so no automated
// client can confirm its links. The Attorney-General's Department host timed
// out on both of the runners' attempts in the 12 November 2026 runs
// 43211724201 and 43315310696 (issue 134), each attempt allowed 20 seconds,
// and answered a residential connection 200 within a second on 13 November
// 2026. An unreachable link here is listed for checking by hand instead of
// making the check incomplete; a dead answer still fails. Three pages of the
// Australian Signals Directorate's cyber.gov.au timed out from the runners on
// 30 November 2026 (run 46399355578, issue 134) and answered 200 within a
// second from a residential connection; they are listed by URL, so a new
// cyber.gov.au link still fails the check when it times out.
const MANUAL_HOSTS: [&str; 4] = [
    "www.tpb.gov.au",
    "www.austrac.gov.au",
    "www.oaic.gov.au",
    "www.ag.gov.au",
];
const MANUAL_URLS: [&str; 5] = [
    "https://www.ato.gov.au/law/view/document?docid=PSR%2FPS20125%2FNAT%2FATO%2F00001",
    "https://www.ato.gov.au/about-ato/ato-advice-and-guidance/how-our-advice-and-guidance-protects-you",
    "https://www.cyber.gov.au/ism",
    "https://www.cyber.gov.au/publication/careful-adoption-of-agentic-ai-services",
    "https://www.cyber.gov.au/publication/agentic-ai-harnesses",
];

const MAX_REPEATS: usize = 4;
const MAX_REDIRECTIONS: usize = 10;

#[derive(clap::Args)]
pub struct Args {
    /// Seconds to wait on each connection and read.
    #[arg(long, default_value_t = 20)]
    timeout: u64,
}

pub fn needs_manual_check(url: &str) -> bool {
    MANUAL_URLS.contains(&url)
        || urlsplit(url)
            .and_then(|s| s.hostname)
            .is_some_and(|h| MANUAL_HOSTS.contains(&h.as_str()))
}

/// Whether `url` names a host RFC 2606 reserves for documentation: the
/// `.example` top-level domain or example.com, example.net or example.org.
/// Such a link, like the synthetic portal in a behaviour-test prompt, only
/// illustrates a format and can never be live. A fully qualified name's
/// trailing dot names the same host.
pub fn is_documentation_example(url: &str) -> bool {
    urlsplit(url).and_then(|s| s.hostname).is_some_and(|h| {
        let h = h.strip_suffix('.').unwrap_or(&h);
        ["example", "example.com", "example.net", "example.org"]
            .iter()
            .any(|d| h == *d || h.ends_with(&format!(".{d}")))
    })
}

pub fn collect_urls(root: &PyPath) -> Result<Vec<String>, Fail> {
    let s = builder::load_sources(root)?;
    let mut texts: Vec<String> = render_generated(&s).into_iter().map(|(_, t)| t).collect();
    for rel in ["README.md", "MAINTENANCE.md"] {
        let p = root.join(rel);
        if p.fs().is_file() {
            texts.push(builder::read_text(&p)?);
        }
    }
    let mut seen: HashSet<&str> = HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for text in &texts {
        for m in URL_RE.find_iter(text) {
            let url = m.as_str().trim_end_matches(['.', ',', ';']);
            if seen.insert(url) {
                out.push(url.to_string());
            }
        }
    }
    Ok(out)
}

/// Why a name did not resolve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DnsError {
    /// NXDOMAIN or no address records: definitive name rot.
    NoName,
    /// A transient resolver condition.
    Other,
}

/// Why one request failed. The detail is always a status, a fixed label or
/// an exception class name, never server-supplied text, because these lines
/// flow into issue bodies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetError {
    Blocked(&'static str),
    Dns(DnsError),
    Timeout,
    Other(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub location: Option<String>,
}

/// The network as the checker sees it; the tests supply a fake.
pub trait Network: Sync {
    fn resolve(&self, host: &str, port: u16) -> Result<Vec<IpAddr>, DnsError>;
    /// One GET of `url`, following no redirect.
    fn get(&self, url: &str, timeout: Duration) -> Result<Reply, GetError>;
}

/// Why `url` must not be requested, or None when it may be.
///
/// Only public https destinations are allowed. Anything resolving to a
/// loopback, private, link-local, shared or otherwise reserved address is
/// refused, so a linked site cannot point this checker at a service on the
/// runner or inside its network. A name that does not resolve is left to the
/// request itself, which distinguishes definitive name rot from a transient
/// resolver failure. The request's own resolver repeats the address check on
/// the answer the connection actually uses.
pub fn destination_problem(network: &dyn Network, url: &str) -> Option<&'static str> {
    let Some(parts) = urlsplit(url) else {
        return Some("unparsable-url");
    };
    if parts.scheme != "https" {
        return Some("non-https");
    }
    let Ok(port) = port_number(parts.port.as_deref()) else {
        return Some("unparsable-url");
    };
    let Some(host) = parts.hostname else {
        return Some("no-host");
    };
    let port = port.filter(|p| *p != 0).unwrap_or(443);
    match network.resolve(&host, port) {
        Ok(addresses) if addresses.iter().any(|ip| !is_global(*ip)) => Some("non-public-address"),
        _ => None,
    }
}

fn classify(error: &GetError) -> (&'static str, String) {
    match error {
        GetError::Blocked(detail) => ("unreachable", detail.to_string()),
        GetError::Dns(DnsError::NoName) => ("dead", "gaierror".into()),
        GetError::Dns(DnsError::Other) => ("unreachable", "gaierror".into()),
        GetError::Timeout => ("unreachable", "timeout".into()),
        GetError::Other(name) => ("unreachable", name.to_string()),
    }
}

fn http_error(status: u16) -> (&'static str, String) {
    if DEAD_HTTP_STATUSES.contains(&status) {
        ("dead", status.to_string())
    } else {
        ("unreachable", status.to_string())
    }
}

fn attempt(network: &dyn Network, url: &str, timeout: Duration) -> (&'static str, String) {
    // collect_urls only yields https URLs, but the fetch stays pinned to a
    // public https destination here too.
    if let Some(problem) = destination_problem(network, url) {
        return ("unreachable", problem.into());
    }
    let mut current = url.to_string();
    let mut visited: Vec<(String, usize)> = Vec::new();
    loop {
        let reply = match network.get(&current, timeout) {
            Ok(reply) => reply,
            Err(e) => return classify(&e),
        };
        if (200..300).contains(&reply.status) {
            if !current.starts_with("https://") {
                return ("unreachable", "non-https-redirect".into());
            }
            return ("ok", reply.status.to_string());
        }
        let Some(location) = reply
            .location
            .filter(|_| [301, 302, 303, 307, 308].contains(&reply.status))
        else {
            return http_error(reply.status);
        };
        // For security reasons urllib follows only http, https and ftp.
        let scheme = urlsplit(&location).map(|s| s.scheme).unwrap_or_default();
        if !["http", "https", "ftp", ""].contains(&scheme.as_str()) {
            return http_error(reply.status);
        }
        let Some(next) = url::Url::parse(&current)
            .and_then(|base| base.join(&location.replace(' ', "%20")))
            .ok()
        else {
            return ("unreachable", "unparsable-url".into());
        };
        let next = next.to_string();
        // Checked before the request that would follow it.
        if let Some(problem) = destination_problem(network, &next) {
            return ("unreachable", problem.into());
        }
        let seen = visited
            .iter()
            .find(|(u, _)| *u == next)
            .map_or(0, |(_, n)| *n);
        if seen >= MAX_REPEATS || visited.len() >= MAX_REDIRECTIONS {
            return http_error(reply.status);
        }
        match visited.iter_mut().find(|(u, _)| *u == next) {
            Some(entry) => entry.1 += 1,
            None => visited.push((next.clone(), 1)),
        }
        current = next;
    }
}

/// Classify a URL as ("ok" | "dead" | "unreachable", detail).
///
/// Unreachable results get one retry with the same timeout before the
/// classification sticks, since a single blocked probe from this network
/// must not be reported as link rot.
pub fn check(network: &dyn Network, url: &str, timeout: Duration) -> (&'static str, String) {
    let first = attempt(network, url, timeout);
    if first.0 == "unreachable" {
        attempt(network, url, timeout)
    } else {
        first
    }
}

/// Run the checks ten at a time and report in URL order. Returns the exit code.
pub fn report(
    network: &dyn Network,
    urls: &[String],
    timeout: Duration,
    out: &mut dyn std::io::Write,
) -> u8 {
    let results: Vec<std::sync::Mutex<Option<(&'static str, String)>>> =
        urls.iter().map(|_| Default::default()).collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..10 {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    if i >= urls.len() {
                        break;
                    }
                    let result = check(network, &urls[i], timeout);
                    *results[i].lock().expect("unpoisoned") = Some(result);
                }
            });
        }
    });
    let (mut ok, mut dead, mut unreachable, mut manual) = (0, 0, 0, 0);
    for (url, result) in urls.iter().zip(results) {
        let (kind, detail) = result
            .into_inner()
            .expect("unpoisoned")
            .expect("every URL checked");
        if kind == "ok" {
            ok += 1;
        } else if kind == "dead" {
            dead += 1;
            let _ = writeln!(out, "DEAD {detail} {url}");
        } else if needs_manual_check(url) {
            manual += 1;
            let _ = writeln!(out, "MANUAL {detail} {url}");
        } else {
            unreachable += 1;
            let _ = writeln!(out, "UNREACHABLE {detail} {url}");
        }
    }
    let _ = writeln!(
        out,
        "checked {}: ok {ok}, dead {dead}, unreachable {unreachable}, manual {manual}",
        ok + dead + unreachable + manual
    );
    if dead > 0 {
        return 1;
    }
    if unreachable > 0 || urls.is_empty() {
        return 2;
    }
    // 3: every link that could be reached is live; the MANUAL ones need a person.
    if manual > 0 { 3 } else { 0 }
}

/// A name lookup: addresses for `host` and `port`, or why there are none.
pub type Lookup = fn(&str, u16) -> Result<Vec<SocketAddr>, DnsError>;

/// The real network: one resolution checked for public addresses and then
/// used for the connection, with no proxy, so the address checked is the
/// address connected to. Shares one `ureq::Agent` and cached TLS
/// platform-verifier config across requests sharing the first call's timeout;
/// bodyless responses (redirects, 204, 304) return to the pool, whilst
/// body-bearing responses are dropped unread without draining.
/// `PublicResolver` runs per request/hop before pool borrow so private or
/// rebound addresses stay blocked.
pub struct Live {
    lookup: Lookup,
    agent: OnceLock<(Duration, ureq::Agent)>,
}

impl Live {
    /// Create a live checker using `lookup` for DNS resolution.
    #[must_use]
    pub fn with_lookup(lookup: Lookup) -> Self {
        Live {
            lookup,
            agent: OnceLock::new(),
        }
    }

    fn agent(&self, timeout: Duration) -> &(Duration, ureq::Agent) {
        self.agent.get_or_init(|| {
            let resolver = PublicResolver {
                lookup: self.lookup,
            };
            let agent = ureq::Agent::with_parts(
                agent_config(timeout),
                ureq::unversioned::transport::DefaultConnector::new(),
                resolver,
            );
            (timeout, agent)
        })
    }
}

impl Default for Live {
    fn default() -> Self {
        Self::with_lookup(system_lookup)
    }
}

/// `getaddrinfo` for a stream socket, as the Python checker called it.
pub fn system_lookup(host: &str, port: u16) -> Result<Vec<SocketAddr>, DnsError> {
    let hints = dns_lookup::AddrInfoHints {
        socktype: dns_lookup::SockType::Stream.into(),
        ..Default::default()
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let infos = dns_lookup::getaddrinfo(Some(host), Some(&port.to_string()), Some(hints))
        .map_err(|e| dns_error(e.kind()))?;
    some_addresses(infos.filter_map(Result::ok).map(|i| i.sockaddr).collect())
}

/// NXDOMAIN and no-data answers are definitive; anything else may pass.
fn dns_error(kind: dns_lookup::LookupErrorKind) -> DnsError {
    match kind {
        dns_lookup::LookupErrorKind::NoName | dns_lookup::LookupErrorKind::NoData => {
            DnsError::NoName
        }
        _ => DnsError::Other,
    }
}

/// An answer with no usable address is no answer.
fn some_addresses(addrs: Vec<SocketAddr>) -> Result<Vec<SocketAddr>, DnsError> {
    if addrs.is_empty() {
        Err(DnsError::NoName)
    } else {
        Ok(addrs)
    }
}

/// Resolve once and refuse any non-public answer; the connection then uses
/// exactly these addresses, so a name cannot answer public for the check and
/// private for the connection.
pub fn resolve_public(lookup: Lookup, host: &str, port: u16) -> Result<Vec<SocketAddr>, GetError> {
    let addrs = lookup(host, port).map_err(GetError::Dns)?;
    if addrs.iter().any(|a| !is_global(a.ip())) {
        return Err(GetError::Blocked("non-public-address"));
    }
    Ok(addrs)
}

#[derive(Debug)]
struct Refusal(GetError);

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

impl std::error::Error for Refusal {}

#[derive(Debug)]
struct PublicResolver {
    lookup: Lookup,
}

impl ureq::unversioned::resolver::Resolver for PublicResolver {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        _config: &ureq::config::Config,
        _timeout: ureq::unversioned::transport::NextTimeout,
    ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        let host = uri.host().unwrap_or_default();
        let port = uri.port_u16().unwrap_or(443);
        let addrs = resolve_public(self.lookup, host, port)
            .map_err(|e| ureq::Error::Io(std::io::Error::other(Refusal(e))))?;
        let mut out = self.empty();
        for addr in addrs.into_iter().take(16) {
            out.push(addr);
        }
        Ok(out)
    }
}

fn io_error_name(e: &std::io::Error) -> GetError {
    use std::io::ErrorKind;
    if let Some(refusal) = e
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<Refusal>())
    {
        return refusal.0.clone();
    }
    match e.kind() {
        ErrorKind::TimedOut | ErrorKind::WouldBlock => GetError::Timeout,
        ErrorKind::ConnectionRefused => GetError::Other("ConnectionRefusedError"),
        ErrorKind::ConnectionReset => GetError::Other("ConnectionResetError"),
        ErrorKind::ConnectionAborted => GetError::Other("ConnectionAbortedError"),
        ErrorKind::UnexpectedEof => GetError::Other("RemoteDisconnected"),
        ErrorKind::InvalidData if e.to_string().to_lowercase().contains("certificate") => {
            GetError::Other("SSLCertVerificationError")
        }
        ErrorKind::InvalidData => GetError::Other("SSLError"),
        _ => GetError::Other("OSError"),
    }
}

/// The request settings: no proxy (through one, the guard would check the
/// proxy's address, not the destination's), no automatic redirects (each hop
/// is checked first), and error statuses returned rather than raised.
pub fn agent_config(timeout: Duration) -> ureq::config::Config {
    ureq::Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .user_agent(UA)
        .timeout_connect(Some(timeout))
        .timeout_send_request(Some(timeout))
        .timeout_recv_response(Some(timeout))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
}

impl Network for Live {
    fn resolve(&self, host: &str, port: u16) -> Result<Vec<IpAddr>, DnsError> {
        (self.lookup)(host, port).map(|addrs| addrs.into_iter().map(|a| a.ip()).collect())
    }

    fn get(&self, url: &str, timeout: Duration) -> Result<Reply, GetError> {
        let (cached_timeout, agent) = self.agent(timeout);
        // Only touch .config() when the timeout differs: in ureq 3.6, request-level
        // config disables caching the TLS PlatformVerifier on the connector.
        let call = if *cached_timeout == timeout {
            agent.get(url).call()
        } else {
            agent
                .get(url)
                .config()
                .timeout_connect(Some(timeout))
                .timeout_send_request(Some(timeout))
                .timeout_recv_response(Some(timeout))
                .build()
                .call()
        };
        outcome(call)
    }
}

/// One request's answer as the checker classifies it: the status and any
/// redirect target, or the failure's name.
fn outcome<B>(result: Result<ureq::http::Response<B>, ureq::Error>) -> Result<Reply, GetError> {
    match result {
        Ok(response) => Ok(Reply {
            status: response.status().as_u16(),
            location: response
                .headers()
                .get("location")
                .or_else(|| response.headers().get("uri"))
                .and_then(|v| v.to_str().ok())
                .map(str::to_string),
        }),
        Err(ureq::Error::Io(e)) => Err(io_error_name(&e)),
        Err(ureq::Error::Timeout(_)) => Err(GetError::Timeout),
        Err(ureq::Error::HostNotFound) => Err(GetError::Dns(DnsError::Other)),
        Err(ureq::Error::Tls(_)) => Err(GetError::Other("SSLError")),
        Err(_) => Err(GetError::Other("OSError")),
    }
}

pub fn main(root: Option<&str>, args: Args) -> u8 {
    run(
        root,
        &Live::default(),
        Duration::from_secs(args.timeout),
        &mut crate::PyText::stdout(),
    )
}

/// Check every URL the sources and hand-written files carry through
/// `network`, and return the exit code `report` gives. Documentation
/// examples are listed as EXAMPLE and never requested.
pub fn run(
    root: Option<&str>,
    network: &dyn Network,
    timeout: Duration,
    out: &mut dyn std::io::Write,
) -> u8 {
    let urls = match crate::root_for(root).and_then(|root| collect_urls(&root)) {
        Ok(urls) => urls,
        Err(e) => {
            errln!("linkcheck: {e}");
            return 1;
        }
    };
    let (examples, urls): (Vec<String>, Vec<String>) =
        urls.into_iter().partition(|u| is_documentation_example(u));
    for url in &examples {
        let _ = writeln!(out, "EXAMPLE {url}");
    }
    report(network, &urls, timeout, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Error as IoError, ErrorKind};
    use ureq::unversioned::resolver::Resolver as _;

    fn response(status: u16, headers: &[(&str, &str)]) -> ureq::http::Response<()> {
        let mut builder = ureq::http::Response::builder().status(status);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder.body(()).unwrap()
    }

    #[test]
    fn a_response_gives_its_status_and_redirect_target() {
        assert_eq!(
            outcome(Ok(response(200, &[]))),
            Ok(Reply {
                status: 200,
                location: None
            })
        );
        assert_eq!(
            outcome(Ok(response(301, &[("Location", "https://y.invalid/")]))),
            Ok(Reply {
                status: 301,
                location: Some("https://y.invalid/".into())
            })
        );
        // urllib also follows the obsolete URI header.
        assert_eq!(
            outcome(Ok(response(302, &[("uri", "/next")]))),
            Ok(Reply {
                status: 302,
                location: Some("/next".into())
            })
        );
    }

    #[test]
    fn a_failed_request_is_named_never_quoted() {
        let failures = [
            (
                ureq::Error::Timeout(ureq::Timeout::Global),
                GetError::Timeout,
            ),
            (ureq::Error::HostNotFound, GetError::Dns(DnsError::Other)),
            (
                ureq::Error::Tls("server said something"),
                GetError::Other("SSLError"),
            ),
            (ureq::Error::ConnectionFailed, GetError::Other("OSError")),
            (
                ureq::Error::Io(IoError::from(ErrorKind::ConnectionRefused)),
                GetError::Other("ConnectionRefusedError"),
            ),
        ];
        for (error, expected) in failures {
            assert_eq!(outcome::<()>(Err(error)), Err(expected));
        }
    }

    #[test]
    fn io_errors_take_python_exception_names() {
        let cases = [
            (IoError::from(ErrorKind::TimedOut), GetError::Timeout),
            (IoError::from(ErrorKind::WouldBlock), GetError::Timeout),
            (
                IoError::from(ErrorKind::ConnectionReset),
                GetError::Other("ConnectionResetError"),
            ),
            (
                IoError::from(ErrorKind::ConnectionAborted),
                GetError::Other("ConnectionAbortedError"),
            ),
            (
                IoError::from(ErrorKind::UnexpectedEof),
                GetError::Other("RemoteDisconnected"),
            ),
            (
                IoError::new(ErrorKind::InvalidData, "invalid peer Certificate: expired"),
                GetError::Other("SSLCertVerificationError"),
            ),
            (
                IoError::new(ErrorKind::InvalidData, "bad record mac"),
                GetError::Other("SSLError"),
            ),
            (
                IoError::from(ErrorKind::PermissionDenied),
                GetError::Other("OSError"),
            ),
            (
                IoError::other(Refusal(GetError::Blocked("non-public-address"))),
                GetError::Blocked("non-public-address"),
            ),
        ];
        for (error, expected) in cases {
            assert_eq!(io_error_name(&error), expected, "{error}");
        }
        assert_eq!(Refusal(GetError::Timeout).to_string(), "Timeout");
    }

    #[test]
    fn lookup_failures_are_definitive_only_for_no_name() {
        use dns_lookup::LookupErrorKind;
        assert_eq!(dns_error(LookupErrorKind::NoName), DnsError::NoName);
        assert_eq!(dns_error(LookupErrorKind::NoData), DnsError::NoName);
        assert_eq!(dns_error(LookupErrorKind::Again), DnsError::Other);
        assert_eq!(dns_error(LookupErrorKind::IO), DnsError::Other);
        assert_eq!(some_addresses(Vec::new()), Err(DnsError::NoName));
    }

    #[test]
    fn the_connection_resolver_yields_the_public_answer() {
        fn public(_: &str, port: u16) -> Result<Vec<SocketAddr>, DnsError> {
            Ok((1..=20)
                .map(|n| SocketAddr::new(IpAddr::from([93, 184, 216, n]), port))
                .collect())
        }
        let resolver = PublicResolver { lookup: public };
        let uri: ureq::http::Uri = "https://public.example:8443/x".parse().unwrap();
        let timeout = ureq::unversioned::transport::NextTimeout {
            after: Duration::from_secs(5).into(),
            reason: ureq::Timeout::Global,
            per_read: None,
            per_write: None,
        };
        let addrs = resolver
            .resolve(&uri, &agent_config(Duration::from_secs(5)), timeout)
            .unwrap();
        // ureq keeps at most 16 addresses.
        assert_eq!(addrs.len(), 16);
        assert_eq!(
            addrs[0],
            SocketAddr::new(IpAddr::from([93, 184, 216, 1]), 8443)
        );
    }

    #[test]
    fn live_reuses_its_agent_and_applies_changed_timeouts() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let url = format!("http://{addr}/");
        let server = std::thread::spawn(move || {
            for delay_ms in [0u64, 500] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut req = Vec::new();
                let mut byte = [0u8; 1];
                while !req.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) > 0 {
                    req.push(byte[0]);
                }
                if delay_ms > 0 {
                    std::thread::sleep(Duration::from_millis(delay_ms));
                }
                let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
            }
        });
        let default_live = Live::default();
        let cached = Duration::from_secs(2);
        assert!(std::ptr::eq(
            default_live.agent(cached),
            default_live.agent(Duration::from_millis(80))
        ));
        let agent: ureq::Agent = agent_config(cached).into();
        let live = Live {
            lookup: system_lookup,
            agent: OnceLock::from((cached, agent)),
        };
        let first = live.agent(cached);
        let second = live.agent(Duration::from_millis(80));
        assert!(std::ptr::eq(first, second));
        // Same-timeout path skips .config() and succeeds.
        assert_eq!(
            live.get(&url, cached),
            Ok(Reply {
                status: 204,
                location: None
            })
        );
        // Changed-timeout path uses .config() and enforces the shorter 80 ms limit.
        assert_eq!(
            live.get(&url, Duration::from_millis(80)),
            Err(GetError::Timeout)
        );
        server.join().unwrap();
    }
}
