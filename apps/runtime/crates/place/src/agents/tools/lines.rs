//! A server as Settings shows it in each of the person's agents' own files (packages/runtime/src/agents/tools/mcpLines.ts):
//! what isn't a reference to a variable in its environment or headers is masked, and so is a secret in what it runs or
//! calls: a value given to a flag that names one, what looks like a credential, and a URL's user and password and its
//! query's secrets. So a token written out in a file never shows, in this computer's window or on a socket's.

use althar_agents::json::Texts;
use althar_agents::servers::{ServerSpec, is_reference};
use althar_kit::js::patterns;
use althar_rt_store::redact::redact;

const MASK: &str = "••••";

patterns! {
    BEARER = any_case(r"^(Bearer\s+)(.*)$");
    /// A name that says its value is a secret, a flag's or a query's: one with `api-key`, `access-key`, `token`, `secret`,
    /// `password` or `credential` in it (`--client-secret`, `apiKey`, `access_token`), or a part between dashes, underscores
    /// or dots that is `key`, `pat`, `auth`, `pwd` or `sig` (`--key`, `--pat`, `--auth`, `x-auth-key`), not `--path` or
    /// `--author`.
    SECRET_NAME = any_case(r"api[-_]?key|access[-_]?key|token|secret|passw(?:or)?d|credential|(?:^|[-_.])(?:key|pat|auth|pwd|sig|signature)(?:$|[-_.])");
    REDACTED = new(r"\[REDACTED(?: PRIVATE KEY)?\]");
    USER = any_case(r"([a-z][\w+.-]*:\/\/)([^\s\/?#]+)@");
    QUERY = new(r"([?&])([^=&#\s]+)=([^&#\s]*)");
    GIVEN = new(r"^(--?[\w.-]+)=([\s\S]*)$");
    FLAG = new(r"^--?[\w.-]+$");
}

/// A value that names a variable stays; one written out is masked, its `Bearer ` kept.
fn masked(value: &str) -> String {
    if let Some([_, Some(before), Some(token)]) = BEARER.exec::<3>(value) {
        return if is_reference(token) {
            value.to_owned()
        } else {
            format!("{before}{MASK}")
        };
    }
    if is_reference(value) {
        value.to_owned()
    } else {
        MASK.to_owned()
    }
}

fn all_masked(values: &Texts) -> Texts {
    let each = values.iter().map(|(name, value)| (name, masked(value)));
    each.collect()
}

fn names_secret(name: &str) -> bool {
    SECRET_NAME.test(name.trim_start_matches('-'))
}

/// What `redact` takes out of a value, masked as the rest is.
fn masking(value: &str) -> String {
    REDACTED.replace_all(&redact(value), MASK)
}

/// A query's value as it reads (`decodeURIComponent`), or as written where it doesn't decode.
fn decoded(value: &str) -> String {
    let mut out = Vec::with_capacity(value.len());
    let mut bytes = value.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let mut digit = || char::from(bytes.next()?).to_digit(16);
        let (Some(high), Some(low)) = (digit(), digit()) else {
            return value.to_owned();
        };
        out.push((high * 16 + low) as u8);
    }
    String::from_utf8(out).unwrap_or_else(|_| value.to_owned())
}

/// Text with the user and password masked of any address in it, `https://` or a database's (`postgresql://admin:pw@db`),
/// but a password that names a variable; its query's secrets, by their names; and what looks like a credential, as
/// `redact` reads it. A value that names a variable stays.
fn mask_text(text: &str) -> String {
    let (base, rest) = text.split_at(text.find(['?', '#']).unwrap_or(text.len()));
    let users = USER.replace_each(base, |found: [_; 3]| {
        let [_, scheme, user] = found.map(Option::unwrap_or_default);
        let names_variable = user
            .split_once(':')
            .is_some_and(|(_, password)| is_reference(&decoded(password)));
        let shown = if names_variable { user } else { MASK };
        format!("{scheme}{shown}@")
    });
    let query = QUERY.replace_each(rest, |found: [_; 4]| {
        let [pair, before, name, value] = found.map(Option::unwrap_or_default);
        if is_reference(&decoded(value)) {
            pair.to_owned()
        } else if names_secret(name) {
            format!("{before}{name}={MASK}")
        } else {
            format!("{before}{name}={}", masking(value))
        }
    });
    masking(&users) + &query
}

/// Its arguments: a value given to a flag that names a secret, as `--flag value` or `--flag=value`, masked, and secrets in
/// the rest.
fn mask_args(args: &[String]) -> Vec<String> {
    let before = std::iter::once(None).chain(args.iter().map(Some));
    let each = args.iter().zip(before).map(|(arg, before)| {
        if is_reference(arg) {
            return arg.clone();
        }
        if let Some([_, Some(flag), Some(value)]) = GIVEN.exec::<3>(arg)
            && names_secret(flag)
        {
            return if is_reference(value) {
                arg.clone()
            } else {
                format!("{flag}={MASK}")
            };
        }
        let asked = before.is_some_and(|flag| FLAG.test(flag) && names_secret(flag));
        if asked && !arg.starts_with('-') {
            return MASK.to_owned();
        }
        mask_text(arg)
    });
    each.collect()
}

/// A server with the values of its environment and headers masked, where they aren't references, and the secrets in its
/// arguments and its address.
pub fn mask(spec: &ServerSpec) -> ServerSpec {
    ServerSpec {
        env: spec.env.as_ref().map(all_masked),
        headers: spec.headers.as_ref().map(all_masked),
        args: spec.args.as_deref().map(mask_args),
        url: spec.url.as_deref().map(mask_text),
        ..spec.clone()
    }
}
