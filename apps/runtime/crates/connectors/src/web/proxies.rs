//! The proxy a request goes by, as Node's `fetch` reads it from the environment (`--use-env-proxy`; undici's
//! `EnvHttpProxyAgent`): the small-letter names first, HTTP's for HTTPS where that has none of its own, and the hosts that
//! go direct, each with everything under it.

use std::fmt;

use althar_kit::js::is_space;
use url::Url;

use crate::http::{NoReply, UNANSWERED};

/// The proxies requests go by. Printed, it says which there are, never their addresses, which may carry a password.
#[derive(Clone, Default)]
pub struct Proxies {
    http: Option<Proxy>,
    https: Option<Proxy>,
    direct: Direct,
}

/// A proxy's address, or that what names it is none.
#[derive(Clone)]
enum Proxy {
    At(Url),
    Unreadable,
}

/// The hosts that go direct.
#[derive(Clone, Default)]
struct Direct {
    all: bool,
    hosts: Vec<(String, Option<u16>)>,
}

impl fmt::Debug for Proxies {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Proxies")
            .field("http", &self.http.is_some())
            .field("https", &self.https.is_some())
            .finish_non_exhaustive()
    }
}

impl Proxies {
    /// None: every request goes direct.
    pub fn none() -> Self {
        Self::default()
    }

    /// Those an environment names, each variable by its name.
    pub fn of(env: impl Fn(&str) -> Option<String>) -> Self {
        // The first that is set, as `??` takes it: one set to nothing is none, and the other isn't looked at.
        let named = |small: &str, large: &str| env(small).or_else(|| env(large));
        let proxy = |said: Option<String>| {
            let said = said.filter(|said| !said.is_empty())?;
            Some(match Url::parse(&said) {
                Ok(url) if matches!(url.scheme(), "http" | "https") => Proxy::At(url),
                _ => Proxy::Unreadable,
            })
        };
        let direct = named("no_proxy", "NO_PROXY").unwrap_or_default();
        Self {
            http: proxy(named("http_proxy", "HTTP_PROXY")),
            https: proxy(named("https_proxy", "HTTPS_PROXY")),
            direct: Direct::read(&direct),
        }
    }

    /// The proxy an address is reached by: none where it goes direct, and a refusal where the one named can't be used.
    pub(super) fn to(&self, url: &Url) -> Result<Option<Url>, NoReply> {
        let https = url.scheme() == "https";
        let proxy = if https { self.https.as_ref() } else { None };
        let Some(proxy) = proxy.or(self.http.as_ref()) else {
            return Ok(None);
        };
        let host = url.host_str().unwrap_or_default().to_lowercase();
        let port = url.port_or_known_default().unwrap_or_default();
        if self.direct.takes(&host, port) {
            return Ok(None);
        }
        match proxy {
            Proxy::At(url) => Ok(Some(url.clone())),
            Proxy::Unreadable => Err(UNANSWERED),
        }
    }
}

impl Direct {
    fn read(said: &str) -> Self {
        let mut hosts = Vec::new();
        for entry in said.split(|c| c == ',' || is_space(c)) {
            if entry.is_empty() {
                continue;
            }
            let ported = entry.rsplit_once(':').and_then(|(host, port)| {
                let plain = !host.is_empty() && !port.is_empty();
                let digits = port.bytes().all(|byte| byte.is_ascii_digit());
                // A port past the last is none a host has.
                (plain && digits).then(|| (host, Some(port.parse().unwrap_or(u16::MAX))))
            });
            let (host, port) = ported.unwrap_or((entry, None));
            let host = host
                .strip_prefix('*')
                .filter(|rest| rest.starts_with('.'))
                .unwrap_or(host);
            let host = host.strip_prefix('.').unwrap_or(host);
            hosts.push((host.to_lowercase(), port.filter(|port| *port != 0)));
        }
        Self {
            all: said == "*",
            hosts,
        }
    }

    fn takes(&self, host: &str, port: u16) -> bool {
        self.all
            || self.hosts.iter().any(|(direct, at)| {
                let under = host
                    .strip_suffix(direct.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'));
                under && at.is_none_or(|at| at == port)
            })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn proxies(env: &[(&str, &str)]) -> Proxies {
        let env: HashMap<_, _> = env.iter().copied().collect();
        Proxies::of(|name| env.get(name).map(|&value| value.to_owned()))
    }

    /// Where an address goes by: `direct`, `refused` or the proxy.
    fn way(env: &[(&str, &str)], to: &str) -> String {
        match proxies(env).to(&Url::parse(to).expect("a URL")) {
            Ok(None) => "direct".to_owned(),
            Ok(Some(url)) => url.to_string(),
            Err(_) => "refused".to_owned(),
        }
    }

    const S: &str = "https://api.example.com/x";
    const P: &str = "http://api.example.com/x";

    #[test]
    fn goes_by_the_proxy_node_would() {
        let (a, b) = ("http://a:1", "http://b:2");
        assert_eq!(way(&[], S), "direct");
        assert_eq!(
            way(&[("https_proxy", a), ("HTTPS_PROXY", b)], S),
            "http://a:1/"
        );
        assert_eq!(way(&[("https_proxy", ""), ("HTTPS_PROXY", b)], S), "direct");
        assert_eq!(way(&[("HTTP_PROXY", a)], S), "http://a:1/");
        assert_eq!(way(&[("HTTPS_PROXY", a)], P), "direct");
        assert_eq!(
            way(&[("HTTPS_PROXY", a), ("http_proxy", b)], P),
            "http://b:2/"
        );
    }

    #[test]
    fn a_host_that_goes_direct_takes_all_under_it() {
        let by = |direct: &str, to: &str| {
            way(&[("HTTPS_PROXY", "http://a:1"), ("NO_PROXY", direct)], to)
        };
        for direct in [
            "*",
            "example.com",
            ".example.com",
            "*.example.com",
            "other, API.example.com",
            "api.example.com:443",
        ] {
            assert_eq!(by(direct, S), "direct", "{direct}");
        }
        for direct in [
            "",
            "ample.com",
            "api.example.com:80",
            "*,",
            "x.api.example.com",
        ] {
            assert_eq!(by(direct, S), "http://a:1/", "{direct}");
        }
        assert_eq!(by("[::1]", "https://[::1]/"), "direct");
    }

    #[test]
    fn a_proxy_that_cant_be_read_is_never_gone_past() {
        for odd in ["proxy", "socks5://a:1", "a:1"] {
            assert_eq!(way(&[("HTTPS_PROXY", odd)], S), "refused", "{odd}");
        }
        let said = proxies(&[("HTTPS_PROXY", "http://me:made-up@a:1")]);
        assert!(!format!("{said:?}").contains("made-up"));
    }
}
