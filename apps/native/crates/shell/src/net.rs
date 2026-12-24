//! The app's own HTTPS, as Chromium's network was Electron main's: what updates, crash reports, usage data and a
//! report's delivery send and fetch. Through the proxy the person's system says for each address, as pages go
//! (`system/proxies`), and trusting the system's own certificates, as Chromium
//! did. Blocking: each caller is a thread of the shell's own, never one that answers the person.

use std::io;
use std::net::TcpStream;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ureq::tls::{Certificate, RootCerts, TlsConfig};
use ureq::{Agent, Proxy};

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

/// The way on for a connection of the app's own making: the proxies the system says for where it goes, one spoken to over
/// TLS trusted as the app's own HTTPS is.
pub(crate) fn onward() -> althar_ways::Onward {
    althar_ways::Onward {
        upstream: std::sync::Arc::new(ways_for),
        secures: Some(std::sync::Arc::new(over_tls)),
    }
}

/// The proxy a request takes of those said: the first it can go through; none where the first of those is no proxy.
fn taken(ways: &[String]) -> Option<Proxy> {
    ways.iter()
        .find_map(|way| {
            if way == crate::system::proxies::DIRECT {
                return Some(None);
            }
            Proxy::new(way).ok().map(Some)
        })
        .flatten()
}

/// rustls on ring, which has no post-quantum key exchange (aws-lc has, at the cost of a C build): the classical ones,
/// which every server Althar asks offers.
#[allow(deprecated)]
fn ring() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// An agent for a request to `url`, waiting at most `timeout` for it whole; none for no limit.
pub fn agent_for(url: &str, timeout: Option<Duration>) -> Agent {
    let ways = ways_for(url);
    // ureq takes one: of several, the app's relay tries each in turn.
    let relay = || crate::runtime::relay::address().and_then(|at| Proxy::new(at).ok());
    match ways.len() > 1 {
        true => agent_by(relay().or_else(|| taken(&ways)), timeout),
        false => agent_by(taken(&ways), timeout),
    }
}

fn agent_by(proxy: Option<Proxy>, timeout: Option<Duration>) -> Agent {
    let tls = TlsConfig::builder()
        .root_certs(roots())
        .unversioned_rustls_crypto_provider(ring())
        .build();
    Agent::config_builder()
        .tls_config(tls)
        .proxy(proxy)
        .timeout_global(timeout)
        .timeout_connect(Some(Duration::from_secs(15)))
        .user_agent(format!("Althar/{}", crate::VERSION))
        .build()
        .new_agent()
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
    fn takes_the_first_way_it_can_go_and_none_to_this_computer() {
        let taken = |ways: &[&str]| {
            let ways: Vec<String> = ways.iter().map(|way| (*way).to_owned()).collect();
            taken(&ways).map(|proxy| format!("{} {}", proxy.host(), proxy.port()))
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
