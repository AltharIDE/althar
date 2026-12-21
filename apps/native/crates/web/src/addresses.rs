//! What the browser beside a conversation may load (ADR-100): only web pages, `http:` and `https:`; a typed
//! address, a link, a redirect, a frame or a pop-up that would go anywhere else is refused, and the page stays where
//! it was. Sign-in pages of the services Althar connects to (Claude, GitHub, GitLab, Linear) open in the person's own
//! browser instead: Althar never collects or passes on those credentials (DEV-79, DEV-75).
//!
//! Ports `apps/desktop/src/main/browser/addresses.ts`. Pure; addresses are read with the `url` crate, which follows
//! the same WHATWG rules as Electron's `URL`.

use url::Url;

/// Why an address doesn't load beside the conversation: a file on this computer, another scheme, or not an address at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    File,
    Scheme,
    Address,
}

impl Refusal {
    /// The word the window knows it by (`'file'`, `'scheme'`, `'address'`).
    pub fn as_str(self) -> &'static str {
        match self {
            Refusal::File => "file",
            Refusal::Scheme => "scheme",
            Refusal::Address => "address",
        }
    }
}

/// The services whose sign-in stays in the person's browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignInService {
    Claude,
    GitHub,
    GitLab,
    Linear,
}

impl SignInService {
    /// The service's name, as it is said to the person.
    pub fn as_str(self) -> &'static str {
        match self {
            SignInService::Claude => "Claude",
            SignInService::GitHub => "GitHub",
            SignInService::GitLab => "GitLab",
            SignInService::Linear => "Linear",
        }
    }
}

/// Where a navigation starts: the page itself, or a frame inside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameKind {
    Top,
    Frame,
}

fn is_web(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
}

/// Inside a page, frames of these load as the page's own content, never a place of their own: a blank frame a script
/// fills, a frame's inline document, its own pictures and blobs. At the top they are refused like any other scheme.
fn is_frame_only(url: &Url) -> bool {
    matches!(url.scheme(), "about" | "data" | "blob")
}

fn parse(address: &str) -> Option<Url> {
    Url::parse(address).ok()
}

/// Whitespace as JavaScript's `trim` and `\s` read it.
fn is_js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

/// Why an address can't load, or `None` where it can: only `http:` and `https:` at the top, and those or a page's own in a frame.
pub fn refusal_of(address: &str, at: FrameKind) -> Option<Refusal> {
    let Some(url) = parse(address) else {
        return Some(Refusal::Address);
    };
    if is_web(&url) {
        return None;
    }
    if at == FrameKind::Frame && is_frame_only(&url) {
        return None;
    }
    Some(if url.scheme() == "file" {
        Refusal::File
    } else {
        Refusal::Scheme
    })
}

/// What a page hands to the person's browser (its own address, a download it was refused, a sign-in): any web page's
/// address, plain `http:` off this computer too, as the page was on it already; nothing else.
pub fn outside_of(address: &str) -> Option<String> {
    parse(address).filter(is_web).map(|url| url.to_string())
}

/// A host on this computer: localhost and its names, and the loopback addresses.
pub fn is_local_host(host: &str) -> bool {
    host == "localhost"
        || host.ends_with(".localhost")
        || host == "127.0.0.1"
        || host == "0.0.0.0"
        || host == "[::1]"
        || host == "::1"
        || is_loopback_v4(host)
}

/// `127.` and three more dotted groups of one to three digits.
fn is_loopback_v4(host: &str) -> bool {
    let Some(rest) = host.strip_prefix("127.") else {
        return false;
    };
    let groups: Vec<&str> = rest.split('.').collect();
    groups.len() == 3
        && groups
            .iter()
            .all(|g| (1..=3).contains(&g.len()) && g.bytes().all(|b| b.is_ascii_digit()))
}

/// A scheme as a URL begins with one (`^[a-z][a-z0-9+.-]*:`); `localhost:5173` begins with a host and its port instead.
fn begins_with_scheme(text: &str) -> bool {
    let mut chars = text.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    for c in chars {
        if c == ':' {
            return true;
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')) {
            return false;
        }
    }
    false
}

/// A host and a port at the start (`^[^\s/:?#]+:\d{1,5}(?:[/?#]|$)`).
fn begins_with_host_and_port(text: &str) -> bool {
    let Some(colon) = text.find(|c: char| is_js_space(c) || matches!(c, '/' | ':' | '?' | '#'))
    else {
        return false;
    };
    if colon == 0 || !text[colon..].starts_with(':') {
        return false;
    }
    let after = &text[colon + 1..];
    let digits = after.bytes().take_while(u8::is_ascii_digit).count();
    (1..=5).contains(&digits)
        && matches!(after[digits..].chars().next(), None | Some('/' | '?' | '#'))
}

/// What the person typed in the address field, as an address to load: as it is where it says its scheme, else on
/// `http:` for this computer and `https:` for anywhere else. `None` where it isn't an address (words with spaces,
/// nothing). It is checked like any other address after.
pub fn typed_address(typed: &str) -> Option<String> {
    let text = typed.trim_matches(is_js_space);
    if text.is_empty() || text.chars().any(is_js_space) {
        return None;
    }
    if begins_with_scheme(text) && !begins_with_host_and_port(text) {
        return parse(text).map(|url| url.to_string());
    }
    let bare = text.strip_prefix("//").unwrap_or(text);
    let host = bare.split(['/', '?', '#']).next().unwrap_or("");
    let host = match host.rfind(':') {
        Some(at) if host.len() > at + 1 && host[at + 1..].bytes().all(|b| b.is_ascii_digit()) => {
            &host[..at]
        }
        _ => host,
    };
    let name = host.to_lowercase();
    if name.is_empty() || (!name.contains('.') && !is_local_host(&name) && !name.starts_with('[')) {
        return None;
    }
    let scheme = if is_local_host(&name) {
        "http"
    } else {
        "https"
    };
    parse(&format!("{scheme}://{bare}")).map(|url| url.to_string())
}

struct SignIn {
    service: SignInService,
    hosts: &'static [&'static str],
    /// Paths where signing in, signing up or granting an app happens: each the whole first segments, or those and more.
    paths: &'static [&'static str],
}

const SIGN_INS: &[SignIn] = &[
    SignIn {
        service: SignInService::Claude,
        hosts: &[
            "claude.ai",
            "claude.com",
            "console.anthropic.com",
            "platform.claude.com",
        ],
        paths: &[
            "/login",
            "/logout",
            "/signup",
            "/sign-up",
            "/oauth",
            "/magic-link",
            "/auth",
            "/sso",
        ],
    },
    SignIn {
        service: SignInService::GitHub,
        hosts: &["github.com"],
        paths: &[
            "/login",
            "/logout",
            "/session",
            "/sessions",
            "/signup",
            "/join",
            "/password_reset",
        ],
    },
    SignIn {
        service: SignInService::GitLab,
        hosts: &["gitlab.com"],
        paths: &[
            "/users/sign_in",
            "/users/sign_up",
            "/users/sign_out",
            "/users/auth",
            "/users/password",
            "/oauth",
        ],
    },
    SignIn {
        service: SignInService::Linear,
        hosts: &["linear.app"],
        paths: &["/login", "/logout", "/signup", "/oauth", "/auth"],
    },
];

fn on_host(host: &str, hosts: &[&str]) -> bool {
    hosts
        .iter()
        .any(|one| host == *one || host.strip_prefix("www.") == Some(*one))
}

fn on_path(path: &str, paths: &[&str]) -> bool {
    paths.iter().any(|one| {
        path == *one
            || path
                .strip_prefix(one)
                .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('?'))
    })
}

/// The service an address signs in to, where it is one whose sign-in stays in the person's browser; `None` for any other.
pub fn sign_in_of(address: &str) -> Option<SignInService> {
    let url = parse(address).filter(is_web)?;
    let host = url.host_str().unwrap_or("").to_lowercase();
    let path = url.path().to_lowercase();
    SIGN_INS
        .iter()
        .find(|one| on_host(&host, one.hosts) && on_path(&path, one.paths))
        .map(|one| one.service)
}

/// An address as the bar shows it: the host and what follows, without `https://` or a lone `/`.
pub fn shown_address(address: &str) -> String {
    let Some(url) = parse(address).filter(is_web) else {
        return address.to_string();
    };
    let path = if url.path() == "/" { "" } else { url.path() };
    let search = url
        .query()
        .filter(|q| !q.is_empty())
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    let hash = url
        .fragment()
        .filter(|f| !f.is_empty())
        .map(|f| format!("#{f}"))
        .unwrap_or_default();
    let host = url.host_str().unwrap_or("");
    let shown_host = match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    };
    let scheme = if url.scheme() == "http" && !is_local_host(host) {
        "http://"
    } else {
        ""
    };
    format!("{scheme}{shown_host}{path}{search}{hash}")
}
