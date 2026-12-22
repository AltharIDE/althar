//! The app's own HTTPS, as Chromium's network was Electron main's: what updates, crash reports, usage data and a
//! report's delivery send and fetch. Through the proxy the runtime's network goes through (runtime/proxy.rs: GSettings'
//! where a GNOME desktop says one, else the environment's), and trusting the system's own certificates, as Chromium
//! did. Blocking: each caller is a thread of the shell's own, never one that answers the person.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ureq::tls::{Certificate, RootCerts, TlsConfig};
use ureq::{Agent, Proxy};

use crate::runtime::proxy::{self, Proxy as Found};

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

/// The proxy found for the app, read once: the system's where it says one, else the environment's.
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

/// The proxies a page's connection to `url` goes through, tried in turn, as Chromium took them: what the system says for
/// it now (`system/proxies`), else the one found for the app. None is direct. Blocking, as a script may be run. On Linux
/// what the desktop says is `system::proxies::linux`'s to tell, which may be a script the caller runs.
pub fn ways_for(url: &str) -> Vec<String> {
    #[cfg(any(target_os = "macos", windows))]
    if let Some(ways) = crate::system::proxies::for_address(url) {
        return ways;
    }
    proxy_for(url, found()).into_iter().collect()
}

/// rustls on ring, which has no post-quantum key exchange (aws-lc has, at the cost of a C build): the classical ones,
/// which every server Althar asks offers.
#[allow(deprecated)]
fn ring() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// An agent for a request to `url`, waiting at most `timeout` for it whole; none for no limit.
pub fn agent_for(url: &str, timeout: Option<Duration>) -> Agent {
    let proxy = proxy_for(url, found()).and_then(|proxy| Proxy::new(&proxy).ok());
    agent_by(proxy, timeout)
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
