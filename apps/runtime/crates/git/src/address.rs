//! A remote's address, read without asking anyone: the host it names, its repository's place there, and the address
//! without the credentials it may carry (`redactUrl` and `hostNameOf` in packages/runtime/src/kit/git/git.ts, and
//! `parseRemote` in packages/connectors/src/products/links.ts, which the connectors' crate takes from here once it is).

use url::Url;

use crate::js;

/// Whether the text starts with a scheme and `://`, as `[a-z][a-z0-9+.-]*:\/\/` in any case: the text after it.
fn after_scheme(url: &str) -> Option<&str> {
    if !url.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let (_, rest) = js::run(url, |c| {
        c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')
    });
    rest.strip_prefix("://")
}

/// A remote URL without the credentials it may carry: `https://user:token@host/…` becomes `https://host/…`. The record
/// never holds a secret (docs/architecture/07). A password may have an `@` in it: they end at the last before the path.
pub fn redact_url(url: &str) -> String {
    let bare = after_scheme(url).and_then(|rest| {
        let scheme = url.get(..url.len() - rest.len())?;
        Some(format!("{scheme}{}", past_who(rest).next()?))
    });
    bare.unwrap_or_else(|| url.to_owned())
}

/// What follows each `@` of a URL before its path, from the last back: past who signs in.
pub(crate) fn past_who(rest: &str) -> impl Iterator<Item = &str> {
    let (authority, _) = js::run(rest, |c| c != '/');
    authority
        .rmatch_indices('@')
        .filter_map(|(at, _)| rest.get(at + 1..))
}

/// The host a remote URL names, as `gitlab.example.com`: of `https://…`, `ssh://git@…` or `git@host:path`; none where it
/// names none (a local path).
pub fn host_name_of(url: &str) -> Option<String> {
    let name = host_of_url(url)
        .or_else(|| host_of_scp(url))?
        .to_lowercase();
    // A single letter is a Windows drive (`C:\\code`), not a host.
    (js::length(&name) >= 2).then_some(name)
}

/// `^[a-z][a-z0-9+.-]*:\/\/(?:[^/]*@)?(\[[^\]]+\]|[^/:]+)`, in any case.
fn host_of_url(url: &str) -> Option<&str> {
    let rest = after_scheme(url)?;
    let host = |start: &'_ str| -> Option<usize> {
        let bracketed = start.strip_prefix('[').and_then(|inside| {
            let (address, after) = js::run(inside, |c| c != ']');
            (!address.is_empty() && after.starts_with(']')).then_some(address.len() + 2)
        });
        bracketed.or_else(|| {
            let (name, _) = js::run(start, |c| !matches!(c, '/' | ':'));
            (!name.is_empty()).then_some(name.len())
        })
    };
    past_who(rest)
        .chain([rest])
        .find_map(|start| start.get(..host(start)?))
}

/// `^(?:[^/@:\s]+@)?([^/@:\s]+):(?!\/\/)`.
fn host_of_scp(url: &str) -> Option<&str> {
    let part = |c: char| !js::is_space(c) && !matches!(c, '/' | '@' | ':');
    let (first, rest) = js::run(url, part);
    let (host, rest) = match rest.strip_prefix('@') {
        Some(after) if !first.is_empty() => js::run(after, part),
        _ => (first, rest),
    };
    let path = rest.strip_prefix(':')?;
    (!host.is_empty() && !path.starts_with("//")).then_some(host)
}

/// A repository's place: the host's name, and the path to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteRef {
    /// In lower case.
    pub host: String,
    /// The path's parts, two at least, without the last's `.git`.
    pub path: Vec<String>,
}

/// Reads a git remote: `git@host:owner/repo.git`, `ssh://git@host:22/owner/repo`, `https://host/owner/repo.git`, and
/// GitLab's nested groups. None for a local path or anything else without a host.
pub fn parse_remote(remote: &str) -> Option<RemoteRef> {
    let text = js::trim(remote);
    let (host, path) = if text.contains("://") {
        place_of_url(text)?
    } else {
        place_of_scp(text)?
    };
    let bare = path.strip_suffix('/').unwrap_or(&path);
    let bare = bare.strip_suffix(".git").unwrap_or(&path);
    let path: Vec<String> = bare
        .split('/')
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect();
    (path.len() >= 2).then(|| RemoteRef {
        host: host.to_lowercase(),
        path,
    })
}

/// scp's form, `[user@]host:path`: `^(?:[^@\s]+@)?([^:/\s]+):(.+)$`.
fn place_of_scp(text: &str) -> Option<(String, String)> {
    let place = |start: &str| {
        let (host, rest) = js::run(start, |c| !js::is_space(c) && !matches!(c, ':' | '/'));
        let path = rest.strip_prefix(':')?;
        let whole = !path.is_empty() && js::line(path) == path;
        (!host.is_empty() && whole).then(|| (host.to_owned(), path.to_owned()))
    };
    let (who, after) = js::run(text, |c| !js::is_space(c) && c != '@');
    let past_who = after.strip_prefix('@').filter(|_| !who.is_empty());
    past_who.and_then(place).or_else(|| place(text))
}

/// A URL's host and its path, its escapes read; a path whose escapes don't read is kept as it was written.
fn place_of_url(text: &str) -> Option<(String, String)> {
    let url = Url::parse(text).ok()?;
    if !matches!(url.scheme(), "https" | "http" | "ssh" | "git") {
        return None;
    }
    let host = url.host_str().filter(|host| !host.is_empty())?.to_owned();
    let path = url.path();
    Some((host, unescaped(path).unwrap_or_else(|| path.to_owned())))
}

/// `decodeURIComponent(text)`; none where it throws: an escape cut short, or one that isn't UTF-8.
fn unescaped(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let mut digit = || char::from(bytes.next()?).to_digit(16);
        let (high, low) = (digit()?, digit()?);
        out.push(u8::try_from(high * 16 + low).ok()?);
    }
    String::from_utf8(out).ok()
}
