//! What looks like a credential, taken out of a text (`redact`, packages/runtime/src/store/artifacts/diagnostics.ts):
//! from what the store keeps of what went wrong. Best-effort: a credential it doesn't recognise stays. Git's own words
//! have theirs taken out by git's crate, by other rules.

use std::sync::LazyLock;

use regex::{Captures, Regex};

/// JavaScript's `\s`, inside a class.
macro_rules! space {
    () => {
        r"\t-\r \u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}"
    };
}

/// A pattern written here. `None` only where it doesn't compile, which a test holds none to.
fn pattern(written: &str) -> Option<Regex> {
    Regex::new(written).ok()
}

/// What has a credential's own shape, and what stands for it, in the order they are taken out: a private key, `Bearer …`,
/// a provider's token, a URL's key, and its user and password.
///
/// Each with its value named where the shape alone doesn't say it is one: a word may follow `Basic`, and start as a key does.
/// What a header's value starts after is named too: the header's name, or a quote.
static SHAPED: LazyLock<[(Option<Regex>, &str); 6]> = LazyLock::new(|| {
    [
        (
            pattern(concat!(
                r"-----BEGIN [^-]*PRIVATE KEY-----(?s:.)*?",
                r"(?:-----END [^-]*PRIVATE KEY-----|$)"
            )),
            "[REDACTED PRIVATE KEY]",
        ),
        (
            pattern(concat!(
                r##"(?<before>(?i-u:authorization|[-_](?:auth|token))\\?["'`]?["##,
                space!(),
                r"]*[:=][",
                space!(),
                r##"]*\\?["'`]?|["'`])?(?-u:\b)(?<how>(?i-u:Bearer|Basic))["##,
                space!(),
                r"]+(?<value>[A-Za-z0-9+/_.=-]+)"
            )),
            "$before$how [REDACTED]",
        ),
        (
            pattern(r"(?-u:\b)(?<value>sk-[A-Za-z0-9_-]{8,})"),
            "[REDACTED]",
        ),
        (
            pattern(concat!(
                r"(?-u:\b)(?:gh[pousr]_[A-Za-z0-9_]{12,}|github_pat_[A-Za-z0-9_]{20,}",
                r"|AKIA[A-Z0-9]{16}(?-u:\b)|AIza[0-9A-Za-z_-]{35})"
            )),
            "[REDACTED]",
        ),
        (
            pattern(concat!(
                r"([?&](?i-u:key|api[_-]?key|access[_-]?token|token|secret|sig|signature)=)(?<value>[^&",
                space!(),
                r##"#"']+)"##
            )),
            "$1[REDACTED]",
        ),
        (
            pattern(concat!(
                r"((?i-u:https?)://)[^",
                space!(),
                r"/:]+:[^",
                space!(),
                r"/]+@"
            )),
            "$1[REDACTED]@",
        ),
    ]
});

/// What stands between a name and its value, and the value: quoted, or up to a space, a comma or a semicolon.
static VALUED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    pattern(concat!(
        r"^([",
        space!(),
        r##"]*["']?["##,
        space!(),
        r"]*[:=][",
        space!(),
        r##"]*)(?:"[^"\n]*"|'[^'\n]*'|[^"##,
        space!(),
        r",;]+)"
    ))
});

/// A name whose value is a secret.
static SECRET_NAME: LazyLock<Option<Regex>> = LazyLock::new(|| {
    pattern(r"(?i-u)api[_-]?key|token|secret|passw(?:or)?d|credential|^authorization$")
});

/// The text without what looks like a credential.
pub fn redact(text: &str) -> String {
    let shaped = redact_credentials(text);
    let mut out = String::with_capacity(shaped.len());
    let mut rest = shaped.as_str();
    // Each run of a name's characters is a name once, from its start; what a pair took of the text holds none.
    while let Some(start) = rest.find(is_name) {
        let (before, from) = rest.split_at(start);
        out.push_str(before);
        let end = from.find(|c| !is_name(c)).unwrap_or(from.len());
        let (name, after) = from.split_at(end);
        out.push_str(name);
        rest = after;
        let Some((pair, between)) = pair_of(after) else {
            continue;
        };
        let secret = (SECRET_NAME.as_ref()).is_some_and(|secret| secret.is_match(name));
        if secret {
            out.push_str(between);
            out.push_str("[REDACTED]");
        } else {
            out.push_str(pair);
        }
        rest = after.get(pair.len()..).unwrap_or("");
        // A value read to its end leaves off before what no name starts with, but for a quoted one, after which one may.
    }
    out.push_str(rest);
    out
}

/// A name's value with what is before it, and that alone.
fn pair_of(after: &str) -> Option<(&str, &str)> {
    let found: Captures<'_> = VALUED.as_ref()?.captures(after)?;
    Some((found.get(0)?.as_str(), found.get(1)?.as_str()))
}

fn is_name(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '-')
}

/// Only what has a credential's own shape, taken out: for words Althar wrote itself, which name files and lines
/// (`passwd:1`) as [`redact`]'s `name: value` would misread.
pub fn redact_credentials(text: &str) -> String {
    without_shaped(text, |_, _| true)
}

/// The same of words people read as they were written, as a pull request's title and description: `basic checks`, `?token=…`
/// and a class named `sk-loading` stay. Only what follows them that is long and has a digit, as a credential is, is taken out;
/// after `basic` and `bearer`, words that may come before any others, only one a header holds, or that names no file.
pub fn redact_in_prose(text: &str) -> String {
    without_shaped(text, |value, before| match before {
        None => is_secret(value),
        Some(before) => bears(value, before),
    })
}

fn is_secret(value: &str) -> bool {
    value.len() >= 16 && value.contains(|one: char| one.is_ascii_digit())
}

/// Whether a value reads as a word, a sentence's last too: small letters, by themselves or joined (`your-token`), all capitals,
/// or a capital first.
fn is_word(value: &str) -> bool {
    let word = value.strip_suffix('.').unwrap_or(value);
    let is_small =
        |part: &str| !part.is_empty() && part.bytes().all(|one| one.is_ascii_lowercase());
    let is_capital = |one: char| one.is_ascii_uppercase();
    word.split('-').all(is_small)
        || (!word.is_empty() && word.chars().all(is_capital))
        || word.strip_prefix(is_capital).is_some_and(is_small)
}

/// Whether what follows `Basic` or `Bearer` is a credential, by what stands before them and what it looks like.
fn bears(value: &str, before: &str) -> bool {
    // By a header's name, all but a short word, as `Authorization: Bearer token` says how it is sent.
    if before.contains([':', '=']) {
        return value.len() >= 16 || !is_word(value);
    }
    is_secret(value) && (!before.is_empty() || !names_file(value))
}

/// What shows a value names a file: a folder before it, or what its kind of file ends in. A dash or a dot alone joins what is
/// made at random.
static FILED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    pattern(concat!(
        r"(?i-u)[\w-]/[\w.-]|\.(?:[cm]?[jt]sx?|json|ya?ml|toml|mdx?|txt|html?|s?css|vue|svelte|py|rb|rs|go|java|kts?|swift",
        r"|mm?|[ch](?:pp|c|h)?|cs|php|sh|sql|xml|proto|graphql|csv|lock|env)\.?$"
    ))
});

/// Whether a value reads as a file's path or name (`tests/e2e/login.spec.ts`): as one does, and mostly letters, in parts,
/// which go on as they began. What is encoded or made at random goes from small letters to capitals and digits all along.
fn names_file(value: &str) -> bool {
    let parts = value.split(['/', '.', '_', '-']);
    let parts = parts.filter(|part| !part.is_empty()).count();
    let letters = value.bytes().filter(u8::is_ascii_alphabetic).count();
    let turns = value.bytes().zip(value.bytes().skip(1));
    let turns = turns.filter(|(one, next)| match one {
        b'a'..=b'z' => next.is_ascii_uppercase() || next.is_ascii_digit(),
        b'A'..=b'Z' => next.is_ascii_digit(),
        b'0'..=b'9' => next.is_ascii_alphabetic(),
        _ => false,
    });
    let filed = FILED.as_ref().is_some_and(|filed| filed.is_match(value));
    filed
        && !value.contains(['+', '='])
        && parts > 1
        && letters * 2 > value.len()
        && turns.count() * 4 < value.len()
}

/// `text` without what has a credential's shape; where that alone doesn't say so, only a value `is_one` takes for one, given
/// with what stands before it, where that says something.
fn without_shaped(text: &str, is_one: impl Fn(&str, Option<&str>) -> bool) -> String {
    let mut said = text.to_owned();
    for (shape, stands) in SHAPED.iter() {
        let Some(shape) = shape else {
            continue;
        };
        let taken = |found: &Captures<'_>| {
            let mut out = String::new();
            // One that may be borne has a scheme, whether or not anything stands before it.
            let how = found.name("how");
            let before = how.map(|_| found.name("before").map_or("", |before| before.as_str()));
            match found.name("value") {
                Some(value) if !is_one(value.as_str(), before) => out.push_str(&found[0]),
                _ => found.expand(stands, &mut out),
            }
            out
        };
        said = shape.replace_all(&said, taken).into_owned();
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pattern_compiles() {
        assert!(SHAPED.iter().all(|(shape, _)| shape.is_some()));
        assert!(VALUED.is_some() && SECRET_NAME.is_some() && FILED.is_some());
    }

    /// Those with a shape a scanner of the repository would take for a real one, put together here.
    #[test]
    fn a_key_goes_whole() {
        let block = |at: &str| format!("-----{at} WORDS PRIVATE KEY-----");
        let key = format!("before {}\nwords\n{} after", block("BEGIN"), block("END"));
        assert_eq!(redact(&key), "before [REDACTED PRIVATE KEY] after");
        let cut = format!("{}\nwords", block("BEGIN"));
        assert_eq!(redact(&cut), "[REDACTED PRIVATE KEY]");
        let amazon = format!("{}{}", "AKIA", "WORDS".repeat(3) + "W");
        assert_eq!(redact(&format!("({amazon})")), "([REDACTED])");
        assert_eq!(redact(&format!("({amazon}W)")), format!("({amazon}W)"));
        let google = format!("{}{}", "AIza", "words".repeat(7));
        assert_eq!(redact(&google), "[REDACTED]");
    }

    /// As packages/runtime/tests/store/artifacts/diagnostics.test.ts holds the TypeScript to.
    #[test]
    fn a_files_name_stays_and_what_a_header_holds_or_is_made_at_random_goes() {
        for plain in [
            "auth: adds basic tests/e2e/login.spec.ts checks, bearer src/auth/BearerToken2.test.tsx and `Authorization: Bearer token`.",
            "Authorization: basic RBAC checks. next-auth: Basic Authentication provider. Adds basic form_fields_2.test.tsx. And bearer app-2/words-of-it.",
        ] {
            assert_eq!(redact_in_prose(plain), plain);
        }
        for (before, value) in [
            ("proxy-authorization=basic ", "MADEup"),
            ("Authorization: Basic ", "bWFkZTp1cA=="),
            ("next-auth: Basic ", "madeUp"),
            ("a bearer ", "made_upwordsupforatest4"),
            ("by basic ", "made-up-for-a-test-2"),
            ("a bearer ", "made.upforatest.words2"),
        ] {
            let said = redact_in_prose(&format!("{before}{value}"));
            assert_eq!(said, format!("{before}[REDACTED]"));
        }
    }

    /// As packages/runtime/tests/store/artifacts/diagnostics.test.ts holds the TypeScript to.
    #[test]
    fn words_that_start_as_a_credential_does_stay_in_prose() {
        let plain = "Adds basic validation for the bearer token, reads `?token=` and `?key=name`, and drops sk-loading-dots.";
        assert_eq!(redact_in_prose(plain), plain);
        let long = "words-4-".repeat(3);
        let told = format!(
            "Sent `Bearer {long}`, sk-{long} and /x?token={long}&a=1 to https://me:{long}@host.test/x."
        );
        assert_eq!(
            redact_in_prose(&told),
            "Sent `Bearer [REDACTED]`, [REDACTED] and /x?token=[REDACTED]&a=1 to https://[REDACTED]@host.test/x."
        );
    }
}
