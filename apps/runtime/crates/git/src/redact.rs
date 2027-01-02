//! Text with no secret left in it (`redacted` in packages/runtime/src/kit/git/gitSaid.ts). Fetches carry a token in an
//! `http.extraHeader`, which git may echo, and a remote's URL may hold credentials, so headers, URLs' credentials and
//! anything shaped like a token are blanked before git's words are shown or logged.
//!
//! Each blanking is a pattern of the TypeScript's, read by hand: some look behind and ahead, and what is blanked has to
//! be the same to the character. Each takes the text and a place in it, and says how far it matches from there and how
//! much of that stays.

use std::borrow::Cow;

use crate::js::{after_any_case, contains_any_case, is_space, run, trim_start};

/// What a secret is replaced with.
const HIDDEN: &str = "[redacted]";

/// What a pattern matches from a place: where the match ends, and what stands for it.
struct Found {
    end: usize,
    put: String,
}

/// A pattern: what it matches starting exactly at a place in the text, if it does.
type Pattern = fn(&str, usize) -> Option<Found>;

/// Each blanking, in the order the TypeScript makes them, with what a text must have in it, in any case, for the
/// pattern to match at all.
const PATTERNS: [(&str, Pattern); 12] = [
    ("authorization", authorization),
    ("extraheader", extra_header),
    ("GIT_CONFIG_VALUE_", config_value),
    ("://", url_credentials),
    ("_", github_token),
    ("glpat-", gitlab_token),
    ("ATBB", bitbucket_token),
    ("lin_", linear_token),
    ("xox", slack_token),
    ("eyJ", json_web_token),
    ("", scheme_credential),
    ("", random_token),
];

/// Text with no secret left in it: an `Authorization` header's value, an `extraHeader`'s, the credentials in a URL
/// (`https://user:token@host`), and anything shaped like a token.
pub fn redacted(text: &str) -> String {
    let mut out = Cow::Borrowed(text);
    for (needs, pattern) in PATTERNS {
        if contains_any_case(&out, needs) || needs.is_empty() {
            out = Cow::Owned(replaced(&out, pattern));
        }
    }
    out.into_owned()
}

/// The text with every match of the pattern replaced, from its start on, as `replace` with a global pattern does: a
/// match starts where the one before it ended, and what is looked at behind it is the text as it was.
fn replaced(text: &str, pattern: Pattern) -> String {
    let mut out = String::with_capacity(text.len());
    let mut kept = 0;
    for (at, _) in text.char_indices() {
        if at < kept {
            continue;
        }
        match pattern(text, at) {
            Some(found) => {
                out.push_str(&found.put);
                kept = found.end;
            }
            None => {
                let next = text.get(at..).and_then(|rest| rest.chars().next());
                out.extend(next);
                kept = at + next.map_or(0, char::len_utf8);
            }
        }
    }
    out
}

/// The text from a place on.
fn from(text: &str, at: usize) -> &str {
    text.get(at..).unwrap_or("")
}

/// The character before a place.
fn before(text: &str, at: usize) -> Option<char> {
    text.get(..at).and_then(|start| start.chars().next_back())
}

/// Whether a word starts at a place (`\b` before one of its letters): what is before it is no letter, digit or `_`.
fn word_starts(text: &str, at: usize) -> bool {
    !before(text, at).is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A match that keeps its start, up to `rest`, and hides the rest of its line or quoted words.
fn hiding_line(text: &str, at: usize, rest: &str) -> Found {
    let (_, after) = run(rest, |c| !matches!(c, '\n' | '"' | '\''));
    let kept = text.get(at..text.len() - rest.len()).unwrap_or("");
    Found {
        end: text.len() - after.len(),
        put: format!("{kept}{HIDDEN}"),
    }
}

/// The text after a pattern's `\s*[:=]`, where one is there.
fn after_mark(text: &str) -> Option<&str> {
    trim_start(text).strip_prefix([':', '='])
}

/// A header as git or curl writes it, or as config sets it, to the end of its line: whatever scheme, whatever token.
/// `((?:^|[\s"'])(?:proxy-)?authorization\s*[:=]\s*)[^\n"']*`, line by line, in any case.
fn authorization(text: &str, at: usize) -> Option<Found> {
    let header = |start: &str| -> Option<usize> {
        let named = after_any_case(start, "proxy-").unwrap_or(start);
        let rest = trim_start(after_mark(after_any_case(named, "authorization")?)?);
        Some(text.len() - rest.len())
    };
    let here = from(text, at);
    let line_starts = before(text, at).is_none_or(crate::js::is_line_end);
    let rest = line_starts.then(|| header(here)).flatten().or_else(|| {
        let first = here.chars().next()?;
        (is_space(first) || matches!(first, '"' | '\''))
            .then(|| header(from(here, first.len_utf8())))
            .flatten()
    })?;
    Some(hiding_line(text, at, from(text, rest)))
}

/// `((?:http\.)?(?:[^\s.=]+\.)?extraheader\s*[:=]?\s*)[^\n"']*`, in any case.
fn extra_header(text: &str, at: usize) -> Option<Found> {
    let here = from(text, at);
    // With a part before its name, as `https://github` in `http.https://github.com/.extraheader`, or none.
    let named = |start: &'_ str| -> Option<usize> {
        let (part, after) = run(start, |c| !is_space(c) && c != '.' && c != '=');
        let parted = (!part.is_empty())
            .then(|| after.strip_prefix('.'))
            .flatten()
            .and_then(|rest| after_any_case(rest, "extraheader"));
        let rest = parted.or_else(|| after_any_case(start, "extraheader"))?;
        let rest = after_mark(rest).unwrap_or(rest);
        Some(text.len() - trim_start(rest).len())
    };
    let rest = after_any_case(here, "http.")
        .and_then(&named)
        .or_else(|| named(here))?;
    Some(hiding_line(text, at, from(text, rest)))
}

/// `(GIT_CONFIG_VALUE_\d+\s*[:=]\s*)[^\n"']*`.
fn config_value(text: &str, at: usize) -> Option<Found> {
    let rest = from(text, at).strip_prefix("GIT_CONFIG_VALUE_")?;
    let (digits, rest) = run(rest, |c| c.is_ascii_digit());
    if digits.is_empty() {
        return None;
    }
    Some(hiding_line(text, at, trim_start(after_mark(rest)?)))
}

/// Credentials in a URL: whoever and whatever, up to the last `@` before its path, as a password may have one; the host
/// stays. `\b([a-z][a-z0-9+.-]*:\/\/)[^\s/'"]+@`, in any case.
fn url_credentials(text: &str, at: usize) -> Option<Found> {
    let here = from(text, at);
    if !word_starts(text, at) || !here.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let (scheme, rest) = run(here, |c| {
        c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')
    });
    let rest = rest.strip_prefix("://")?;
    let (authority, after) = run(rest, |c| !is_space(c) && !matches!(c, '/' | '\'' | '"'));
    let (who, host) = authority.rsplit_once('@')?;
    (!who.is_empty()).then(|| Found {
        end: text.len() - after.len() - host.len(),
        put: format!("{scheme}://{HIDDEN}@"),
    })
}

/// A token whole: from `at` for as long as its characters are `letter`s, at least `least` of them after its `start`.
fn token(
    text: &str,
    at: usize,
    start: &str,
    least: usize,
    letter: fn(char) -> bool,
) -> Option<Found> {
    if !word_starts(text, at) {
        return None;
    }
    let (body, rest) = run(from(text, at).strip_prefix(start)?, letter);
    (body.len() >= least).then(|| Found {
        end: text.len() - rest.len(),
        put: HIDDEN.to_owned(),
    })
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn is_word_or_dash(c: char) -> bool {
    is_word(c) || c == '-'
}

/// GitHub's: `\b(?:gh[pousr]_|github_pat_)[A-Za-z0-9_]{16,}`.
fn github_token(text: &str, at: usize) -> Option<Found> {
    ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"]
        .into_iter()
        .find_map(|start| token(text, at, start, 16, is_word))
}

/// GitLab's: `\bglpat-[A-Za-z0-9_-]{16,}`.
fn gitlab_token(text: &str, at: usize) -> Option<Found> {
    token(text, at, "glpat-", 16, is_word_or_dash)
}

/// Bitbucket's: `\bATBB[A-Za-z0-9_-]{16,}`.
fn bitbucket_token(text: &str, at: usize) -> Option<Found> {
    token(text, at, "ATBB", 16, is_word_or_dash)
}

/// Linear's: `\blin_(?:api|oauth)_[A-Za-z0-9]{16,}`.
fn linear_token(text: &str, at: usize) -> Option<Found> {
    ["lin_api_", "lin_oauth_"]
        .into_iter()
        .find_map(|start| token(text, at, start, 16, |c| c.is_ascii_alphanumeric()))
}

/// Slack's: `\bxox[abprs]-[A-Za-z0-9-]{10,}`.
fn slack_token(text: &str, at: usize) -> Option<Found> {
    ["xoxa-", "xoxb-", "xoxp-", "xoxr-", "xoxs-"]
        .into_iter()
        .find_map(|start| {
            token(text, at, start, 10, |c| {
                c.is_ascii_alphanumeric() || c == '-'
            })
        })
}

/// A JWT: `\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}`.
fn json_web_token(text: &str, at: usize) -> Option<Found> {
    if !word_starts(text, at) {
        return None;
    }
    let part = |start: &'_ str| -> Option<usize> {
        let (body, rest) = run(start, is_word_or_dash);
        (body.len() >= 8).then_some(text.len() - rest.len())
    };
    let first = part(from(text, at).strip_prefix("eyJ")?)?;
    let second = part(from(text, first).strip_prefix('.')?)?;
    let end = part(from(text, second).strip_prefix('.')?)?;
    Some(Found {
        end,
        put: HIDDEN.to_owned(),
    })
}

/// A credential by its scheme, which stays: `\b(Basic|Bearer|token)\s+[A-Za-z0-9+/=._~-]{8,}`, in any case.
fn scheme_credential(text: &str, at: usize) -> Option<Found> {
    let here = from(text, at);
    if !word_starts(text, at) {
        return None;
    }
    let after = ["Basic", "Bearer", "token"]
        .into_iter()
        .find_map(|scheme| after_any_case(here, scheme))?;
    let scheme = here.get(..here.len() - after.len())?;
    let credential = trim_start(after);
    if credential.len() == after.len() {
        return None;
    }
    let (body, rest) = run(credential, |c| {
        is_word_or_dash(c) || matches!(c, '+' | '/' | '=' | '.' | '~')
    });
    (body.len() >= 8).then(|| Found {
        end: text.len() - rest.len(),
        put: format!("{scheme} {HIDDEN}"),
    })
}

/// Anything long that mixes upper and lower case with digits, as random tokens do, and names, paths and commit ids
/// (lower-case hex) don't: a whole run of 32 or more of `[A-Za-z0-9_+=-]` with one of each in it.
fn random_token(text: &str, at: usize) -> Option<Found> {
    fn is_letter(c: char) -> bool {
        is_word_or_dash(c) || matches!(c, '+' | '=')
    }
    if before(text, at).is_some_and(is_letter) {
        return None;
    }
    let (body, rest) = run(from(text, at), is_letter);
    let has = |is: fn(&u8) -> bool| body.bytes().any(|byte| is(&byte));
    (body.len() >= 32
        && has(u8::is_ascii_uppercase)
        && has(u8::is_ascii_lowercase)
        && has(u8::is_ascii_digit))
    .then(|| Found {
        end: text.len() - rest.len(),
        put: HIDDEN.to_owned(),
    })
}
