//! What a window's link hands to the person's browser (apps/desktop/src/main/windows/externalLink.ts): an https page,
//! or a page on this computer over http; and from a thread's link, any http or https page, as Settings › Browser sends
//! the web out. Never a file, a script or another app's scheme, whatever the page asks.
//!
//! An address is read as WHATWG's URL reads the ones that pass: its scheme and host lowercased, `/` as the path of one
//! that has none. Anything this reader isn't sure of (no host, a space, a character the URL would escape) is refused,
//! which only ever opens less than Electron would.

/// An http or https address, read: its scheme, its host as the URL names it (`[::1]` with its brackets), and the
/// address as the URL writes it again.
fn web(address: &str) -> Option<(&'static str, String, String)> {
    if address.is_empty()
        || address.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || !c.is_ascii()
                || matches!(c, '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}')
        })
    {
        return None;
    }
    let (scheme, rest) = address.split_once("://")?;
    let scheme = match scheme.to_ascii_lowercase().as_str() {
        "https" => "https",
        "http" => "http",
        _ => return None,
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    // Credentials in a link are refused: they hide where it goes.
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let close = inner.find(']')?;
        let after = &inner[close + 1..];
        (format!("[{}]", &inner[..close]), after)
    } else {
        match authority.split_once(':') {
            Some((host, _)) => (host.to_owned(), &authority[host.len()..]),
            None => (authority.to_owned(), ""),
        }
    };
    if host.is_empty() || host == "[]" {
        return None;
    }
    if !port.is_empty() {
        let digits = port.strip_prefix(':')?;
        if !digits.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
    }
    let host = host.to_ascii_lowercase();
    let tail = if tail.is_empty() || tail.starts_with(['?', '#']) {
        format!("/{tail}")
    } else {
        tail.to_owned()
    };
    Some((
        scheme,
        host.clone(),
        format!("{scheme}://{host}{port}{tail}"),
    ))
}

/// Whether a host is this computer: `localhost` and its names, `127.0.0.1` or `[::1]` (contracts' `isLocalAddress`).
fn local(host: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host);
    host == "localhost" || host.ends_with(".localhost") || host == "127.0.0.1" || host == "[::1]"
}

/// What a window's navigation hands to the person's browser: https, or a local address over http.
pub fn outside_address(address: &str) -> Option<String> {
    let (scheme, host, written) = web(address)?;
    (scheme == "https" || local(&host)).then_some(written)
}

/// What a thread's link hands there: any http or https page.
pub fn thread_link_address(address: &str) -> Option<String> {
    web(address).map(|(_, _, written)| written)
}

/// What a link in the window of a workspace elsewhere hands there: an https page of a host the web reaches. An address on
/// this computer or its network names the workspace's own there, never this one's, so none is opened (`ipc/policy.ts`,
/// `remoteExternalUrl`).
pub fn remote_external_url(address: &str) -> Option<String> {
    let url = url::Url::parse(address).ok()?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let public = match url.host()? {
        url::Host::Domain(host) => {
            let host = host.strip_suffix('.').unwrap_or(host);
            host.contains('.') && !host.ends_with(".localhost") && !host.ends_with(".local")
        }
        url::Host::Ipv4(ip) => {
            let [a, ..] = ip.octets();
            !(a == 0 || ip.is_private() || ip.is_loopback() || ip.is_link_local())
        }
        url::Host::Ipv6(ip) => {
            let first = ip.segments()[0];
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.to_ipv4_mapped().is_some()
                || first & 0xfe00 == 0xfc00
                || first & 0xffc0 == 0xfe80)
        }
    };
    public.then(|| url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_from_a_workspace_elsewhere_never_opens_what_is_on_this_computer_or_its_network() {
        for address in [
            "file:///tmp/private",
            "http://example.test",
            "https://localhost",
            "https://localhost.",
            "https://127.1",
            "https://2130706433",
            "https://10.2.3.4",
            "https://192.168.0.1",
            "https://172.16.2.3",
            "https://169.254.1.1",
            "https://[::1]",
            "https://[::]",
            "https://[::ffff:127.0.0.1]",
            "https://[fd00::1]",
            "https://[fe80::1]",
            "https://printer",
            "https://private.local",
            "https://user:password@example.test",
        ] {
            assert_eq!(remote_external_url(address), None, "{address}");
        }
        assert_eq!(
            remote_external_url("https://github.com/AltharIDE/althar").as_deref(),
            Some("https://github.com/AltharIDE/althar")
        );
    }

    #[test]
    fn what_a_windows_navigation_hands_to_the_persons_browser() {
        for address in [
            "https://github.com/AltharIDE/althar",
            "http://localhost:5173/",
            "http://[::1]:3000/",
            "http://127.0.0.1:8080/",
        ] {
            assert_eq!(
                outside_address(address).as_deref(),
                Some(address),
                "{address} opens"
            );
        }
        for address in [
            "http://example.com/docs",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "vscode://open",
            "not an address",
            "",
        ] {
            assert_eq!(outside_address(address), None, "{address} does not");
        }
    }

    #[test]
    fn what_a_threads_link_hands_there() {
        for address in [
            "https://github.com/AltharIDE/althar",
            "http://example.com/docs",
            "http://localhost:5173/",
        ] {
            assert_eq!(
                thread_link_address(address).as_deref(),
                Some(address),
                "{address} opens"
            );
        }
        for address in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "vscode://open",
            "mailto:a@b.c",
            "not an address",
            "",
        ] {
            assert_eq!(thread_link_address(address), None, "{address} does not");
        }
    }

    #[test]
    fn writes_an_address_again_as_the_url_does() {
        assert_eq!(
            outside_address("HTTPS://GitHub.com").as_deref(),
            Some("https://github.com/")
        );
        assert_eq!(
            outside_address("http://app.localhost?x=1").as_deref(),
            Some("http://app.localhost/?x=1")
        );
        assert_eq!(outside_address("https://user@example.com/"), None);
        assert_eq!(outside_address("http://localhost:port/"), None);
    }
}
