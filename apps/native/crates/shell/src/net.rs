//! The app's own HTTPS, as Chromium's network was Electron main's: what updates, crash reports, usage data and a
//! report's delivery send and fetch. Through the proxy the person's system says for each address, as pages go
//! (`system/proxies`), and trusting the system's own certificates, as Chromium
//! did; signed in to a proxy that asks as the system's own account ([`crate::net_sign_in`]). Blocking: each caller is a thread of the shell's own, never one that answers the person.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs as _};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use ureq::config::ConfigBuilder;
use ureq::tls::{Certificate, RootCerts, TlsConfig};
use ureq::typestate::AgentScope;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{
    ConnectionDetails, Connector, DefaultConnector, NextTimeout, RustlsConnector, Transport,
};
use ureq::{Agent, Proxy, ProxyProtocol};

use crate::net_sign_in::ThroughProxy;

#[cfg(not(target_os = "linux"))]
use crate::runtime::proxy;
use crate::runtime::proxy::Proxy as Found;

/// How long a request may take, whole: a download of the app's update takes as long as it takes.
pub const QUICK: Duration = Duration::from_secs(30);

/// The system's certificates, read once.
fn roots() -> RootCerts {
    static ROOTS: OnceLock<Arc<Vec<Certificate<'static>>>> = OnceLock::new();
    let roots = ROOTS.get_or_init(|| {
        let found = rustls_native_certs::load_native_certs();
        Arc::new(
            found
                .certs
                .iter()
                .map(|cert| Certificate::from_der(cert.as_ref()).to_owned())
                .collect(),
        )
    });
    RootCerts::Specific(roots.clone())
}

/// The proxy the environment says, read once, for where the system can't be asked.
#[cfg(not(target_os = "linux"))]
fn found() -> &'static Found {
    static FOUND: OnceLock<Found> = OnceLock::new();
    FOUND.get_or_init(|| {
        let env = |name: &str| std::env::var(name).ok();
        proxy::found(&env, proxy::system(&env))
    })
}

/// Whether `host` goes direct, as `no_proxy` lists it: by name, a domain's suffix, or `*`.
fn bypassed(host: &str, bypass: &[String]) -> bool {
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1")
        || bypass.iter().any(|entry| {
            let entry = entry.trim().trim_start_matches('*').to_ascii_lowercase();
            let entry = entry.split(':').next().unwrap_or_default();
            entry.is_empty() && !host.is_empty()
                || host == entry.trim_start_matches('.')
                || (entry.starts_with('.') && host.ends_with(entry))
                || (!entry.starts_with('.') && host.ends_with(&format!(".{entry}")))
        })
}

/// The proxy a request to `url` goes through; none for direct.
pub fn proxy_for(url: &str, found: &Found) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = if host.starts_with('[') {
        host.split_inclusive(']').next().unwrap_or(host)
    } else {
        host.split(':').next().unwrap_or(host)
    };
    if bypassed(host, &found.bypass) {
        return None;
    }
    if scheme.eq_ignore_ascii_case("https") {
        found.https.clone()
    } else {
        found.http.clone()
    }
}

/// An agent that goes through no proxy, for what says which there is.
#[cfg(target_os = "linux")]
pub(crate) fn directly(timeout: Duration) -> Agent {
    agent_by(None, Some(timeout))
}

/// Runs a desktop's proxy script for an address: the proxies it says, or none where it can't be run.
type RunsScript = Box<dyn Fn(&str, &str) -> Option<Vec<String>> + Send + Sync>;
static RUNS_SCRIPT: OnceLock<RunsScript> = OnceLock::new();

/// What runs a Linux desktop's proxy script, as no system does there: the app's engine, once it is there. Until then a
/// desktop with a script has no proxy.
pub fn run_scripts_by(runs: impl Fn(&str, &str) -> Option<Vec<String>> + Send + Sync + 'static) {
    let _ = RUNS_SCRIPT.set(Box::new(runs));
}

/// The proxies a connection to `url` goes through, tried in turn, as Chromium took them: what the system says for it now
/// (`system/proxies`), else the environment's. None is direct, as this computer's own addresses are. Blocking, as a
/// script may be run.
pub fn ways_for(url: &str) -> Vec<String> {
    let host = url::Url::parse(url).ok();
    let host = host.as_ref().and_then(|url| url.host_str());
    if host.is_some_and(|host| bypassed(host, &[])) {
        return Vec::new();
    }
    #[cfg(target_os = "linux")]
    {
        use crate::system::proxies::linux::{Said, for_address};
        let ways = crate::system::proxies::remembered(url, |url| match for_address(url) {
            Said::Ways(ways) => Some(ways),
            // One that can't be run is no proxy, as Chromium goes on.
            Said::Script(script) => RUNS_SCRIPT.get().and_then(|runs| runs(&script, url)),
        });
        ways.unwrap_or_default()
    }
    #[cfg(any(target_os = "macos", windows))]
    if let Some(ways) = crate::system::proxies::for_address(url) {
        return ways;
    }
    #[cfg(not(target_os = "linux"))]
    proxy_for(url, found()).into_iter().collect()
}

/// How long an answer may bring nothing before it is taken to have stopped, as after the computer slept.
const STALLED: Duration = Duration::from_secs(60);
/// How long a connection may take to be made.
const CONNECTS: Duration = Duration::from_secs(15);
/// How long a proxy has to answer before the next said is tried.
const ANSWERS: Duration = Duration::from_secs(5);
/// How long one that didn't answer is tried last, as Chromium had it.
const LAST_FOR: Duration = Duration::from_secs(5 * 60);

/// The proxies that didn't answer, and when.
#[derive(Default)]
struct Silent(Mutex<HashMap<String, Instant>>);

impl Silent {
    /// The ways said, those silent lately after the others.
    fn last<'a>(&self, ways: &'a [String], now: Instant) -> Vec<&'a String> {
        let mut silent = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        silent.retain(|_, at| now.saturating_duration_since(*at) < LAST_FOR);
        let (after, first): (Vec<_>, Vec<_>) =
            ways.iter().partition(|way| silent.contains_key(*way));
        first.into_iter().chain(after).collect()
    }

    fn was(&self, way: &str, now: Instant) {
        let mut silent = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        silent.insert(way.to_owned(), now);
    }
}

/// Whether a proxy can be connected to.
fn answers(way: &str) -> bool {
    let port = |scheme: &str| match scheme {
        "https" => 443,
        "http" => 80,
        _ => 1080,
    };
    let Some(at) = url::Url::parse(way)
        .ok()
        .and_then(|way| way.socket_addrs(|| Some(port(way.scheme()))).ok())
    else {
        return false;
    };
    at.iter()
        .any(|at| TcpStream::connect_timeout(at, ANSWERS).is_ok())
}

/// The proxy a request takes of those said: the first that answers, or none where that is no proxy; where none does, the
/// first it can go through, whose refusal is then said.
fn taken(ways: &[String], silent: &Silent, answers: impl Fn(&str) -> bool) -> Option<String> {
    let now = Instant::now();
    let direct = |way: &String| way == crate::system::proxies::DIRECT;
    let usable: Vec<&String> = (silent.last(ways, now).into_iter())
        .filter(|way| direct(way) || Proxy::new(way).is_ok())
        .collect();
    // One alone isn't asked first: the request finds out.
    if usable.len() > 1 {
        for way in &usable {
            if direct(way) || answers(way) {
                return Some((*way).clone()).filter(|way| !direct(way));
            }
            silent.was(way, now);
        }
    }
    usable
        .first()
        .map(|way| (*way).clone())
        .filter(|way| !direct(way))
}

/// rustls on ring, which has no post-quantum key exchange (aws-lc has, at the cost of a C build): the classical ones,
/// which every server Althar asks offers.
#[allow(deprecated)]
fn ring() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// The proxy a request to `url` goes through now; none for direct.
fn way_now(url: &str) -> Option<Proxy> {
    way_for(url).and_then(|way| Proxy::new(&way).ok())
}

fn way_for(url: &str) -> Option<String> {
    static SILENT: OnceLock<Silent> = OnceLock::new();
    taken(&ways_for(url), SILENT.get_or_init(Silent::default), answers)
}

/// An agent for a request to `url`, waiting at most `timeout` for it whole; none for no limit.
pub fn agent_for(url: &str, timeout: Option<Duration>) -> Agent {
    agent_by(way_now(url), timeout)
}

/// Agents that answer as `fetch` does, for the runtime's calls ([`crate::runtime`]): any status is an answer, and a
/// redirect the caller's to follow. One for each proxy, so calls to a host share its connections.
pub(crate) struct Agents(Mutex<Pool>);

struct Pool {
    agents: Vec<(Option<String>, Agent)>,
    /// When one was last asked for, by the clock that stops as the computer sleeps, where it does, and by the one that
    /// doesn't.
    asked: Option<(Instant, SystemTime)>,
}

/// Whether the computer slept between two moments, by how much further its clock went than the time it was awake. A clock
/// set forward reads the same, and costs a connection made anew.
fn slept(awake: Duration, clock: Duration) -> bool {
    clock > awake + Duration::from_secs(5)
}

impl Agents {
    pub(crate) const fn new() -> Agents {
        Agents(Mutex::new(Pool {
            agents: Vec::new(),
            asked: None,
        }))
    }

    /// The agent for a request to `url`, by the way the system says now.
    pub(crate) fn for_url(&self, url: &str) -> Agent {
        let way = way_for(url);
        let mut pool = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (now, clock) = (Instant::now(), SystemTime::now());
        if let Some((was, clock_was)) = pool.asked.replace((now, clock))
            && slept(
                now - was,
                clock.duration_since(clock_was).unwrap_or_default(),
            )
        {
            // The connections kept have gone meanwhile, though nothing has said so.
            pool.agents.clear();
        }
        if let Some((_, agent)) = pool.agents.iter().find(|(by, _)| *by == way) {
            return agent.clone();
        }
        let proxy = way.as_ref().and_then(|way| Proxy::new(way).ok());
        let config = |config: ConfigBuilder<AgentScope>| {
            config
                .http_status_as_error(false)
                // One called off waits no longer than this for a server that says nothing.
                .timeout_per_read(Some(STALLED))
                .max_redirects(0)
                .max_redirects_will_error(false)
                .allow_non_standard_methods(true)
        };
        let agent = agent_with(proxy, None, config);
        pool.agents.push((way, agent.clone()));
        agent
    }
}

fn agent_by(proxy: Option<Proxy>, timeout: Option<Duration>) -> Agent {
    // A download takes as long as it takes, but for one whose other end has gone: nothing else would say so.
    agent_with(proxy, timeout, |config| {
        config.timeout_per_read(Some(STALLED))
    })
}

fn agent_with(
    proxy: Option<Proxy>,
    timeout: Option<Duration>,
    more: impl FnOnce(ConfigBuilder<AgentScope>) -> ConfigBuilder<AgentScope>,
) -> Agent {
    let tls = TlsConfig::builder()
        .root_certs(roots())
        .unversioned_rustls_crypto_provider(ring())
        .build();
    // A proxy with no name or password of its own may ask for the system's account, which ureq can't give.
    let signs = proxy.as_ref().filter(|proxy| {
        let tunnels = matches!(proxy.protocol(), ProxyProtocol::Http | ProxyProtocol::Https);
        tunnels && proxy.username().is_none()
    });
    let through = signs.map(through);
    let config = more(Agent::config_builder())
        .tls_config(tls)
        .proxy(proxy.filter(|_| through.is_none()))
        .timeout_global(timeout)
        .timeout_connect(Some(CONNECTS))
        .user_agent(format!("Althar/{}", crate::VERSION))
        .build();
    match through {
        // The proxy finds where it goes: a name only it knows isn't looked up here.
        Some(through) => Agent::with_parts(
            config,
            through.chain(RustlsConnector::default()).chain(Wanted),
            LeftToTheProxy,
        ),
        None => Agent::with_parts(
            config,
            DefaultConnector::new().chain(Wanted),
            DefaultResolver::default(),
        ),
    }
}

/// The way through `proxy`, signed in to as the system's account where it asks.
fn through(proxy: &Proxy) -> ThroughProxy {
    let (host, port) = (proxy.host().to_owned(), proxy.port());
    let sealed = proxy.protocol() == ProxyProtocol::Https;
    let name = host.clone();
    ThroughProxy {
        host,
        connect: Box::new(move || {
            let bare = name.trim_start_matches('[').trim_end_matches(']');
            let mut why = io::Error::other("the proxy has no address");
            for at in (bare, port).to_socket_addrs()? {
                match TcpStream::connect_timeout(&at, CONNECTS) {
                    Ok(there) if sealed => return over_tls(there, &name),
                    Ok(there) => return Ok(there),
                    Err(error) => why = error,
                }
            }
            Err(why)
        }),
    }
}

thread_local! {
    /// Whether what this thread asks is still wanted, while it asks.
    static WANTED: RefCell<Option<Box<dyn Fn() -> bool>>> = const { RefCell::new(None) };
}

/// Does `asks`, whose request isn't sent where `wanted` says no once its connection is made: finding a proxy, connecting and
/// signing in may take longer than whoever asked waits.
pub(crate) fn while_wanted<T>(wanted: impl Fn() -> bool + 'static, asks: impl FnOnce() -> T) -> T {
    WANTED.set(Some(Box::new(wanted)));
    let done = asks();
    WANTED.set(None);
    done
}

/// The last thing before a request goes: whether it is wanted still.
#[derive(Debug)]
struct Wanted;

impl<In: Transport> Connector<In> for Wanted {
    type Out = In;

    fn connect(
        &self,
        _: &ConnectionDetails,
        chained: Option<In>,
    ) -> Result<Option<In>, ureq::Error> {
        let wanted = WANTED.with_borrow(|wanted| wanted.as_ref().is_none_or(|wanted| wanted()));
        match wanted {
            true => Ok(chained),
            false => Err(io::Error::from(io::ErrorKind::Interrupted).into()),
        }
    }
}

/// Names looked up by the proxy a request goes through: ureq is given an address that stands for none.
#[derive(Debug)]
struct LeftToTheProxy;

impl Resolver for LeftToTheProxy {
    fn resolve(
        &self,
        _: &ureq::http::Uri,
        _: &ureq::config::Config,
        _: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let mut none = self.empty();
        none.push(SocketAddr::from(([0, 0, 0, 0], 0)));
        Ok(none)
    }
}

/// Speaks TLS on a connection to a proxy, trusting what the system trusts: [`crate::net_tls::over_tls`].
pub fn over_tls(there: TcpStream, name: &str) -> io::Result<TcpStream> {
    static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    let config = CONFIG.get_or_init(|| {
        let mut trusted = rustls::RootCertStore::empty();
        trusted.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
        let config = rustls::ClientConfig::builder_with_provider(ring())
            .with_safe_default_protocol_versions()
            .expect("ring speaks both versions of TLS")
            .with_root_certificates(trusted)
            .with_no_client_auth();
        Arc::new(config)
    });
    crate::net_tls::over_tls(config.clone(), there, name)
}

/// Why a request failed, for a log or the update's line: the status where the server answered.
pub fn why(error: &ureq::Error) -> String {
    match error {
        ureq::Error::StatusCode(status) => format!("HTTP {status}"),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_not_wanted_once_its_connection_is_made_never_goes() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/merge", server.local_addr().unwrap());
        let asked = while_wanted(
            || false,
            || Agents::new().for_url(&url).post(&url).send("now"),
        );
        assert!(asked.is_err());
        let (mut came, _) = server.accept().unwrap();
        let mut said = Vec::new();
        std::io::Read::read_to_end(&mut came, &mut said).unwrap();
        assert!(said.is_empty(), "{}", String::from_utf8_lossy(&said));
    }

    #[test]
    fn waits_no_longer_than_a_moment_for_a_server_that_says_nothing() {
        let agent = Agents::new().for_url("http://127.0.0.1:9");
        assert_eq!(agent.config().timeout_per_read(), Some(STALLED));
    }

    #[test]
    fn takes_the_first_way_it_can_go_and_none_to_this_computer() {
        let taken = |ways: &[&str]| {
            let ways: Vec<String> = ways.iter().map(|way| (*way).to_owned()).collect();
            taken(&ways, &Silent::default(), |_| true)
                .map(|way| Proxy::new(&way).unwrap())
                .map(|proxy| format!("{} {}", proxy.host(), proxy.port()))
        };
        assert_eq!(
            taken(&["http://proxy:3128", "direct://"]).as_deref(),
            Some("proxy 3128")
        );
        assert_eq!(taken(&["socks5://s:1080"]).as_deref(), Some("s 1080"));
        assert_eq!(taken(&["direct://", "http://proxy:3128"]), None);
        assert_eq!(taken(&[]), None);
        for here in [
            "http://localhost:4000/",
            "http://127.0.0.1/",
            "https://[::1]:1/",
        ] {
            assert!(ways_for(here).is_empty(), "{here}");
        }
    }

    #[test]
    fn a_connection_kept_through_sleep_isnt_used_again() {
        let secs = Duration::from_secs;
        assert!(slept(secs(3), secs(3_600)));
        assert!(!slept(secs(14), secs(14)) && !slept(secs(14), secs(0)));
    }

    #[test]
    fn goes_on_to_the_next_where_one_doesnt_answer_and_tries_that_last_for_a_while() {
        let ways = ["http://gone:1", "http://there:2", "direct://"].map(str::to_owned);
        let silent = Silent::default();
        let asked = std::cell::RefCell::new(Vec::new());
        let take = |ways: &[String], up: &str| {
            taken(ways, &silent, |way| {
                asked.borrow_mut().push(way.to_owned());
                way.contains(up)
            })
            .map(|way| Proxy::new(&way).unwrap().host().to_owned())
        };
        assert_eq!(take(&ways, "there").as_deref(), Some("there"));
        assert_eq!(take(&ways, "there").as_deref(), Some("there"));
        // The one gone isn't waited for again.
        assert_eq!(
            asked.take(),
            ["http://gone:1", "http://there:2", "http://there:2"]
        );
        // None answers: as the system says, none is needed.
        assert_eq!(take(&ways, "nothing"), None);
        // Nor is there a way without one: the first is taken, whose refusal is said.
        assert_eq!(take(&ways[..2], "nothing").as_deref(), Some("gone"));
        // One alone is asked by the request itself.
        asked.take();
        assert_eq!(take(&ways[..1], "nothing").as_deref(), Some("gone"));
        assert!(asked.take().is_empty());
    }

    #[test]
    fn goes_through_the_proxy_for_its_scheme_unless_the_host_goes_direct() {
        let found = Found {
            http: Some("http://proxy:3128".into()),
            https: Some("http://proxy:3129".into()),
            bypass: vec![".internal".into(), "example.org".into()],
        };
        assert_eq!(
            proxy_for("https://github.com/AltharIDE/althar", &found).as_deref(),
            Some("http://proxy:3129")
        );
        assert_eq!(
            proxy_for("http://us.i.posthog.com/batch/", &found).as_deref(),
            Some("http://proxy:3128")
        );
        assert_eq!(proxy_for("https://api.example.org/x", &found), None);
        assert_eq!(proxy_for("https://example.org", &found), None);
        assert_eq!(proxy_for("https://build.internal:8443/x", &found), None);
        assert_eq!(proxy_for("http://127.0.0.1:4100/feed", &found), None);
        assert_eq!(proxy_for("http://[::1]:4100/feed", &found), None);
        let all = Found {
            bypass: vec!["*".into()],
            ..found
        };
        assert_eq!(proxy_for("https://github.com", &all), None);
    }
}
