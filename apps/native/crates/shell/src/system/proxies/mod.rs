//! The proxies the system's own settings say for an address, as Chromium asked them of it under Electron: macOS' network
//! settings ([`mac`]) and Windows' internet settings ([`windows`]), each with its proxy script (PAC), found by itself
//! (WPAD) or by its address, run by the system; and a Linux desktop's ([`linux`]), whose script the app runs, as no system
//! does there.
//!
//! Each is a list tried in turn: `http://host:port` for one that tunnels, `socks5://host:port`, or [`DIRECT`]. Blocking:
//! a script is fetched and run. Signing in to a proxy as the system's own account (NTLM, Kerberos) isn't done.

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod windows;

/// No proxy.
pub const DIRECT: &str = "direct://";

/// What the system says for `address`, an http or https URL; none where it can't be asked.
#[cfg(target_os = "macos")]
pub fn for_address(address: &str) -> Option<Vec<String>> {
    remembered(address, mac::for_address)
}

/// What the system says for `address`, an http or https URL; none where it can't be asked.
#[cfg(windows)]
pub fn for_address(address: &str) -> Option<Vec<String>> {
    remembered(address, windows::for_address)
}

/// An answer kept a little while: a page asks for one address many times over, and a script is run for each.
pub fn remembered(address: &str, ask: impl Fn(&str) -> Option<Vec<String>>) -> Option<Vec<String>> {
    use std::collections::HashMap;
    use std::sync::{Mutex, PoisonError};
    use std::time::{Duration, Instant};

    /// Changed settings are followed within this.
    const KEPT: Duration = Duration::from_secs(20);
    type Answers = HashMap<String, (Instant, Option<Vec<String>>)>;
    static ANSWERS: Mutex<Option<Answers>> = Mutex::new(None);

    let answers = || ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((at, answer)) = answers().as_ref().and_then(|all| all.get(address))
        && at.elapsed() < KEPT
    {
        return answer.clone();
    }
    let answer = ask(address);
    let mut answers = answers();
    let all = answers.get_or_insert_default();
    all.retain(|_, (at, _)| at.elapsed() < KEPT);
    all.insert(address.to_owned(), (Instant::now(), answer.clone()));
    answer
}

/// A list of proxies as Windows writes one, for a scheme: `proxy:8080` for every scheme, or `http=a:80;https=b:443;socks=c`,
/// one of which may be several in turn. None names the scheme: nothing.
#[cfg(any(windows, test))]
fn listed(list: &str, scheme: &str) -> Vec<String> {
    let named = |wanted: &str| -> Vec<&str> {
        words(list)
            .filter_map(|word| word.split_once('='))
            .filter(|(name, _)| name.trim().eq_ignore_ascii_case(wanted))
            .map(|(_, proxy)| proxy.trim())
            .collect()
    };
    let http = |proxy: &str| {
        let host = proxy.split_once("://").map_or(proxy, |(_, host)| host);
        let host = host.trim_end_matches('/');
        // Windows' own port for a proxy named without one.
        let ported = (host.rsplit_once(':')).is_some_and(|(_, port)| port.parse::<u16>().is_ok());
        format!("http://{host}{}", if ported { "" } else { ":80" })
    };
    let socks = |proxy: &str| {
        let host = proxy.split_once("://").map_or(proxy, |(_, host)| host);
        let ported = (host.rsplit_once(':')).is_some_and(|(_, port)| port.parse::<u16>().is_ok());
        format!("socks5://{host}{}", if ported { "" } else { ":1080" })
    };
    if !list.contains('=') {
        return words(list).map(http).collect();
    }
    let own = named(scheme);
    if own.is_empty() {
        return named("socks").into_iter().map(socks).collect();
    }
    own.into_iter().map(http).collect()
}

#[cfg(any(target_os = "linux", windows, test))]
fn words(list: &str) -> impl Iterator<Item = &str> {
    list.split([';', ' ', '\t', '\r', '\n'])
        .filter(|word| !word.is_empty())
}

/// Whether Windows' list of what goes direct has a host: by a pattern (`*.corp.example`, `10.*`), with a scheme or a port
/// where one is said, or `<local>`, every name with no dot in it.
#[cfg(any(windows, test))]
fn passed_over(list: &str, address: &url::Url) -> bool {
    let host = address.host_str().unwrap_or_default().to_ascii_lowercase();
    words(list).any(|entry| {
        let entry = entry.to_ascii_lowercase();
        if entry == "<local>" {
            return !host.contains(['.', ':']);
        }
        let entry = match entry.split_once("://") {
            Some((scheme, _)) if scheme != address.scheme() => return false,
            Some((_, rest)) => rest,
            None => &entry,
        };
        let (pattern, port) = match entry.rsplit_once(':') {
            Some((pattern, port)) if !port.contains(']') => match port.parse::<u16>() {
                Ok(port) => (pattern, Some(port)),
                Err(_) => (entry, None),
            },
            _ => (entry, None),
        };
        port.is_none_or(|port| address.port_or_known_default() == Some(port))
            && matches(pattern, &host)
    })
}

/// Whether a pattern whose `*`s are any letters is a host.
#[cfg(any(target_os = "linux", windows, test))]
fn matches(pattern: &str, host: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == host,
        Some((before, after)) => host.strip_prefix(before).is_some_and(|rest| {
            (0..=rest.len())
                .filter(|at| rest.is_char_boundary(*at))
                .any(|at| matches(after, &rest[at..]))
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_lists_name_one_for_every_scheme_or_each_its_own() {
        assert_eq!(listed("proxy:8080", "https"), ["http://proxy:8080"]);
        assert_eq!(listed("proxy", "http"), ["http://proxy:80"]);
        assert_eq!(
            listed("a:8080; b:81", "http"),
            ["http://a:8080", "http://b:81"]
        );
        let each = "http=a:80;https=http://b:443/ socks=c";
        assert_eq!(listed(each, "http"), ["http://a:80"]);
        assert_eq!(listed(each, "https"), ["http://b:443"]);
        // A SOCKS proxy is for what none is named for.
        assert_eq!(listed("ftp=a:21;socks=c", "https"), ["socks5://c:1080"]);
        assert!(listed("ftp=a:21", "https").is_empty());
        assert!(listed("", "https").is_empty());
    }

    #[test]
    fn windows_bypasses_are_patterns_and_local_names() {
        let over =
            |list: &str, address: &str| passed_over(list, &url::Url::parse(address).unwrap());
        let list = "*.corp.example;10.*;<local>;https://only.example;ported.example:8443";
        assert!(over(list, "https://a.b.corp.example/"));
        assert!(!over(list, "https://corp.example/"));
        assert!(over(list, "http://10.1.2.3/"));
        assert!(over(list, "https://intranet/"));
        assert!(!over(list, "https://cdn.example/"));
        assert!(over(list, "https://only.example/"));
        assert!(!over(list, "http://only.example/"));
        assert!(over(list, "https://ported.example:8443/"));
        assert!(!over(list, "https://ported.example/"));
        assert!(!over(list, "http://[2001:db8::1]/"));
    }

    #[test]
    fn an_answer_is_kept_for_its_address_alone() {
        let asked = std::cell::Cell::new(0);
        let ask = |address: &str| {
            asked.set(asked.get() + 1);
            Some(vec![address.to_owned()])
        };
        for _ in 0..2 {
            assert_eq!(remembered("kept:a", ask), Some(vec!["kept:a".into()]));
            assert_eq!(remembered("kept:b", ask), Some(vec!["kept:b".into()]));
        }
        assert_eq!(asked.get(), 2);
    }

    /// A proxy script served on this computer, as an office serves one.
    #[cfg(any(target_os = "macos", windows))]
    pub(super) fn script() -> String {
        use std::io::{Read as _, Write as _};

        const SCRIPT: &str = "function FindProxyForURL(url, host) {\n\
            if (host === 'inside.example') return 'DIRECT'\n\
            return 'PROXY proxy.example:3128; PROXY second.example:3129'\n}\n";
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let _ = stream.read(&mut [0; 2048]);
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/x-ns-proxy-autoconfig\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{SCRIPT}",
                    SCRIPT.len()
                );
            }
        });
        format!("http://127.0.0.1:{port}/proxy.pac")
    }

    /// The system answers for its settings, whatever they are here: at least one way, each of a kind the gate goes by.
    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn the_system_says_how_an_address_is_reached() {
        let said = for_address("https://example.com/").unwrap();
        eprintln!("this system reaches https://example.com/ by {said:?}");
        assert!(!said.is_empty());
        for one in said {
            assert!(
                one == DIRECT || one.starts_with("http://") || one.starts_with("socks5://"),
                "{one}"
            );
        }
    }
}
