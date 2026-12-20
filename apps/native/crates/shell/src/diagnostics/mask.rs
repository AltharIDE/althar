//! What a report hides before anything leaves this computer (apps/desktop/src/logs/mask.ts): paths under the home
//! folder, the names of the person's projects and repositories, who they are on this computer, email addresses, and
//! anything that looks like a key or a token. A path keeps its last part, which is usually what tells what went wrong,
//! and loses the folders on the way, which say whose it is.
//!
//! JavaScript's patterns look round what they match, which Rust's regex can't: here each match is checked against what
//! stands beside it, and where it fails, the search goes on from the next character, as JavaScript's would.

use regex::{Captures, Regex};
use std::sync::OnceLock;

/// What stands in for each thing hidden.
pub const SECRET: &str = "[secret]";
pub const EMAIL: &str = "[email]";
pub const USER: &str = "[user]";
pub const DEVICE: &str = "[device]";

/// Names too common to say whose work it is, kept so the logs stay readable.
const COMMON: [&str; 34] = [
    "althar",
    "api",
    "app",
    "apps",
    "backend",
    "cli",
    "client",
    "code",
    "core",
    "desktop",
    "dev",
    "developer",
    "docs",
    "documents",
    "frontend",
    "git",
    "github",
    "lib",
    "main",
    "master",
    "packages",
    "projects",
    "repos",
    "runtime",
    "server",
    "site",
    "sites",
    "src",
    "test",
    "tests",
    "ui",
    "web",
    "work",
    "workspace",
];

/// Replaces each match `replaced` accepts, searching on from the next character where it refuses one: how many it
/// replaced.
fn replace_checked(
    text: &str,
    pattern: &Regex,
    replaced: impl Fn(&Captures, &str) -> Option<String>,
) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let (mut last, mut at, mut count) = (0, 0, 0);
    while at <= text.len() {
        let Some(caps) = pattern.captures_at(text, at) else {
            break;
        };
        let whole = caps.get(0).map_or(at..at, |m| m.range());
        match replaced(&caps, text) {
            Some(instead) => {
                out.push_str(&text[last..whole.start]);
                out.push_str(&instead);
                count += 1;
                last = whole.end;
                at = if whole.is_empty() {
                    next_char(text, whole.end)
                } else {
                    whole.end
                };
            }
            None => at = next_char(text, whole.start),
        }
    }
    out.push_str(&text[last.min(text.len())..]);
    (out, count)
}

fn next_char(text: &str, at: usize) -> usize {
    text[at..]
        .chars()
        .next()
        .map_or(text.len() + 1, |c| at + c.len_utf8())
}

fn group<'t>(caps: &Captures<'t>, n: usize) -> &'t str {
    caps.get(n).map_or("", |m| m.as_str())
}

/// The keys and tokens, by the shapes their issuers give them and by where they sit; each with what stands in.
struct SecretPattern {
    pattern: Regex,
    replaced: fn(&Captures, &str) -> Option<String>,
}

const SAYS_SECRET: &str = r"(?:api[_-]?key|token|secret|password|passwd|credential|private[_-]?key|access[_-]?key|authorization)";

fn secrets() -> &'static [SecretPattern] {
    static SECRETS: OnceLock<Vec<SecretPattern>> = OnceLock::new();
    SECRETS.get_or_init(|| {
        let whole: fn(&Captures, &str) -> Option<String> = |_, _| Some(SECRET.to_owned());
        let shapes = [
            r"(?s)-----BEGIN [A-Z ]*PRIVATE KEY-----.*?(?:-----END [A-Z ]*PRIVATE KEY-----|\z)",
            r"(?-u:\b)sk-ant-[0-9A-Za-z_-]{10,}",
            r"(?-u:\b)sk-(?:proj-|svcacct-)?[0-9A-Za-z_-]{20,}",
            r"(?-u:\b)(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[0-9A-Za-z_]{20,})",
            r"(?-u:\b)glpat-[0-9A-Za-z_-]{20,}",
            r"(?-u:\b)xox[abposr]-[0-9A-Za-z_-]{10,}",
            r"(?-u:\b)lin_(?:api|oauth)_[0-9A-Za-z_]{20,}",
            r"(?-u:\b)(?:AKIA|ASIA)[0-9A-Z]{16}(?-u:\b)",
            r"(?-u:\b)AIza[0-9A-Za-z_-]{35}",
            r"(?-u:\b)ATATT[0-9A-Za-z_=-]{20,}",
            r"(?-u:\b)eyJ[0-9A-Za-z_-]{10,}\.eyJ[0-9A-Za-z_-]{10,}\.[0-9A-Za-z_-]{10,}",
        ];
        let mut patterns: Vec<SecretPattern> =
            shapes.iter().map(|shape| SecretPattern { pattern: Regex::new(shape).expect("a secret's shape"), replaced: whole }).collect();
        let placed: [(String, Placed); 5] = [
            (r"(?i)(?-u:\b)(Bearer|Basic|token)(\s+)[0-9A-Za-z_.~+/=-]{16,}".to_owned(), |caps, _| {
                Some(format!("{}{}{SECRET}", group(caps, 1), group(caps, 2)))
            }),
            (r"(?i)(?-u:\b)(https?://)[^\s/:@]+:[^\s/@]+@".to_owned(), |caps, _| Some(format!("{}{SECRET}@", group(caps, 1)))),
            (
                r#"(?i)([?&](?:access_token|refresh_token|id_token|token|key|api_key|apikey|code|client_secret|sig|signature|password)=)[^&\s"']+"#
                    .to_owned(),
                |caps, _| Some(format!("{}{SECRET}", group(caps, 1))),
            ),
            (format!(r#"(?i)("[0-9A-Za-z_-]*{SAYS_SECRET}[0-9A-Za-z_-]*"\s*:\s*")[^"]{{6,}}(")"#), |caps, _| {
                Some(format!("{}{SECRET}{}", group(caps, 1), group(caps, 2)))
            }),
            (format!(r#"(?i)(?-u:\b)([0-9A-Za-z_-]*{SAYS_SECRET}[0-9A-Za-z_-]*\s*[:=]\s*)(["']?)([^\s"',;]{{6,}})"#), |caps, text| {
                // Not one already hidden, with a letter in it (a count is no secret), closed as it was opened.
                let (quote, value) = (group(caps, 2), group(caps, 3));
                let end = caps.get(3).map_or(0, |m| m.end());
                if value.starts_with(SECRET) || !value.bytes().any(|b| b.is_ascii_alphabetic()) || !text[end..].starts_with(quote) {
                    return None;
                }
                Some(format!("{}{quote}{SECRET}{quote}", group(caps, 1)))
            }),
        ];
        patterns.extend(placed.into_iter().map(|(pattern, replaced)| SecretPattern { pattern: Regex::new(&pattern).expect("a secret's place"), replaced }));
        patterns
    })
}

/// The last pattern takes the closing quote with it, past what its match covers: replaced here as a whole.
fn replace_secret(text: &str, secret: &SecretPattern, last: bool) -> (String, usize) {
    if !last {
        return replace_checked(text, &secret.pattern, secret.replaced);
    }
    let mut out = String::with_capacity(text.len());
    let (mut copied, mut at, mut count) = (0, 0, 0);
    while at <= text.len() {
        let Some(caps) = secret.pattern.captures_at(text, at) else {
            break;
        };
        let whole = caps.get(0).map_or(at..at, |m| m.range());
        match (secret.replaced)(&caps, text) {
            Some(instead) => {
                let end = whole.end + group(&caps, 2).len();
                out.push_str(&text[copied..whole.start]);
                out.push_str(&instead);
                count += 1;
                copied = end;
                at = end.max(next_char(text, whole.start));
            }
            None => at = next_char(text, whole.start),
        }
    }
    out.push_str(&text[copied.min(text.len())..]);
    (out, count)
}

/// The text with every key and token in it hidden, and how many there were.
pub fn scrub_secrets(text: &str) -> (String, usize) {
    let patterns = secrets();
    let mut scrubbed = text.to_owned();
    let mut found = 0;
    for (at, secret) in patterns.iter().enumerate() {
        let (next, count) = replace_secret(&scrubbed, secret, at + 1 == patterns.len());
        scrubbed = next;
        found += count;
    }
    (scrubbed, found)
}

/// What a secret's match in place of its key or value becomes, by its captures and the whole text.
type Placed = fn(&Captures, &str) -> Option<String>;

/// What a masker hides.
#[derive(Clone, Debug, Default)]
pub struct MaskOptions {
    /// The person's home folder.
    pub home: String,
    /// Their name on this computer.
    pub user: Option<String>,
    /// What this computer is called.
    pub device: Option<String>,
    /// Names to hide wherever they stand alone, by what they are, in order: `project`, `repository`.
    pub names: Vec<(String, Vec<String>)>,
}

/// Hides, in this order: keys and tokens; email addresses; paths under the home folder; project and repository names,
/// each as `[project-1]`, `[repository-2]`, the same name always the same stand-in; and the person's name and the
/// computer's.
pub struct Masker {
    paths: Option<Regex>,
    named: Vec<(Regex, String)>,
    words: Vec<(Regex, String)>,
}

fn standalone(word: &str) -> Option<Regex> {
    Regex::new(&format!("(?i){}", regex::escape(word))).ok()
}

/// Whether a match stands alone: no letter or digit right before or after it.
fn alone(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    !before.is_some_and(|c| c.is_ascii_alphanumeric())
        && !after.is_some_and(|c| c.is_ascii_alphanumeric())
}

/// What stands in for a path under the home folder: `~`, then its last part, with the folders between as `…`.
fn short_path(rest: &str) -> String {
    let parts: Vec<&str> = rest
        .split(['\\', '/'])
        .filter(|part| !part.is_empty())
        .collect();
    match parts.as_slice() {
        [] => "~".to_owned(),
        [one] => format!("~/{one}"),
        [.., last] => format!("~/…/{last}"),
    }
}

impl Masker {
    pub fn new(options: &MaskOptions) -> Masker {
        let home = options.home.trim_end_matches(['\\', '/']);
        let paths = (home.len() > 1)
            .then(|| {
                Regex::new(&format!(
                    r#"{}((?:[\\/][^\s"'`<>|;,()\[\]{{}}]*)?)"#,
                    regex::escape(home)
                ))
                .ok()
            })
            .flatten();
        // Longest first, so a name inside another doesn't break the longer one.
        let mut stand: Vec<(String, String)> = Vec::new();
        for (kind, list) in &options.names {
            let mut seen: Vec<String> = Vec::new();
            for name in list {
                let key = name.trim().to_lowercase();
                if key.chars().count() < 3 || COMMON.contains(&key.as_str()) || seen.contains(&key)
                {
                    continue;
                }
                seen.push(key);
                stand.push((name.trim().to_owned(), format!("[{kind}-{}]", seen.len())));
            }
        }
        stand.sort_by_key(|(name, _)| std::cmp::Reverse(name.chars().count()));
        let named = stand
            .into_iter()
            .filter_map(|(name, instead)| Some((standalone(&name)?, instead)))
            .collect();
        let mut words = Vec::new();
        if let Some(user) = options
            .user
            .as_ref()
            .filter(|user| user.chars().count() >= 3)
        {
            words.extend(standalone(user).map(|pattern| (pattern, USER.to_owned())));
        }
        if let Some(device) = options
            .device
            .as_ref()
            .filter(|device| device.chars().count() >= 3)
        {
            words.extend(standalone(device).map(|pattern| (pattern, DEVICE.to_owned())));
            // Its name before any .local, as a Mac also goes by.
            if let Some((first, _)) = device.split_once('.') {
                words.extend(standalone(first).map(|pattern| (pattern, DEVICE.to_owned())));
            }
        }
        Masker {
            paths,
            named,
            words,
        }
    }

    pub fn mask(&self, text: &str) -> String {
        static EMAILS: OnceLock<Regex> = OnceLock::new();
        let emails = EMAILS.get_or_init(|| {
            Regex::new(r"[A-Za-z0-9_.+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}")
                .expect("an email's shape")
        });
        let (scrubbed, _) = scrub_secrets(text);
        let mut masked = emails.replace_all(&scrubbed, EMAIL).into_owned();
        if let Some(paths) = &self.paths {
            masked = replace_checked(&masked, paths, |caps, text| {
                // Another person's home that starts the same isn't this one.
                let home_end = caps.get(1).map_or(0, |m| m.start());
                let next = text[home_end..].chars().next();
                if next.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')) {
                    return None;
                }
                Some(short_path(group(caps, 1)))
            })
            .0;
        }
        for (pattern, instead) in self.named.iter().chain(&self.words) {
            masked = replace_checked(&masked, pattern, |caps, text| {
                let whole = caps.get(0)?;
                alone(text, whole.start(), whole.end()).then(|| instead.clone())
            })
            .0;
        }
        masked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dana() -> Masker {
        Masker::new(&MaskOptions {
            home: "/Users/dana".into(),
            user: Some("dana".into()),
            device: Some("Danas-MacBook.local".into()),
            names: vec![
                ("project".into(), vec!["Kestrel".into(), "refunds".into()]),
                (
                    "repository".into(),
                    vec![
                        "kestrel-api".into(),
                        "infra".into(),
                        "api".into(),
                        "ui".into(),
                    ],
                ),
            ],
        })
    }

    #[test]
    fn keeps_a_path_s_last_part_and_hides_the_folders_under_the_home_folder_on_the_way() {
        let mask = dana();
        assert_eq!(
            mask.mask("could not open /Users/dana/Library/Application/althar.db: busy"),
            "could not open ~/…/althar.db: busy"
        );
        assert_eq!(
            mask.mask("at run (file:///Users/dana/Code/x/dist/main.js:12:5)"),
            "at run (file://~/…/main.js:12:5)"
        );
        assert_eq!(mask.mask("cwd \"/Users/dana\""), "cwd \"~\"");
        assert_eq!(mask.mask("C:\\Users\\dana\\x"), "C:\\Users\\[user]\\x");
        // Another person's home that starts the same isn't this one.
        assert_eq!(mask.mask("/Users/danaB/file"), "/Users/danaB/file");
    }

    #[test]
    fn hides_project_and_repository_names_wherever_they_stand_alone_each_by_the_same_stand_in() {
        let mask = dana();
        assert_eq!(
            mask.mask("git push failed in /Users/dana/Althar/kestrel/fix-login/kestrel-api"),
            "git push failed in ~/…/[repository-1]"
        );
        assert_eq!(
            mask.mask("Kestrel: kestrel-api and infra; KESTREL again"),
            "[project-1]: [repository-1] and [repository-2]; [project-1] again"
        );
        assert_eq!(mask.mask("infrastructure"), "infrastructure");
        assert_eq!(mask.mask("the api and the ui"), "the api and the ui");
    }

    #[test]
    fn hides_who_they_are_on_this_computer_its_name_and_email_addresses() {
        assert_eq!(
            dana()
                .mask("dana on Danas-MacBook.local, also Danas-MacBook, wrote to dana@example.com"),
            format!("{USER} on {DEVICE}, also {DEVICE}, wrote to {EMAIL}")
        );
    }

    #[test]
    fn hides_keys_and_tokens_by_their_shapes_and_by_where_they_sit_keeping_what_says_what_they_were()
     {
        let cases = [
            ("key sk-ant-api03-abcdefghijklmnop", "key [secret]"),
            ("OPENAI sk-proj-abcdefghijklmnopqrstuvwx", "OPENAI [secret]"),
            (
                "ghp_abcdefghijklmnopqrstuvwxyz0123 and github_pat_11ABCDEFG0123456789_abcdef",
                "[secret] and [secret]",
            ),
            ("glpat-abcdefghijklmnopqrst", "[secret]"),
            ("lin_api_abcdefghijklmnopqrstuvwxyz", "[secret]"),
            ("AKIAABCDEFGHIJKLMNOP", "[secret]"),
            (
                "Authorization: Bearer abc.def-ghi_jkl.mnopqrstu",
                "Authorization: [secret] [secret]",
            ),
            (
                "https://user:hunter22@github.com/o/r.git",
                "https://[secret]@github.com/o/r.git",
            ),
            (
                "GET /cb?code=abc123&state=x",
                "GET /cb?code=[secret]&state=x",
            ),
            (
                "GITHUB_TOKEN=abcdef123456 next",
                "GITHUB_TOKEN=[secret] next",
            ),
            (
                "{\"apiKey\": \"abcdef123456\"}",
                "{\"apiKey\": \"[secret]\"}",
            ),
            (
                "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
                "[secret]",
            ),
            (
                "-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----",
                "[secret]",
            ),
            ("password='hunter2x' then", "password='[secret]' then"),
        ];
        for (text, hidden) in cases {
            assert_eq!(scrub_secrets(text).0, hidden, "{text}");
        }
        // Counts are numbers, not secrets.
        assert_eq!(
            scrub_secrets("input_tokens=123456 output_tokens=42").0,
            "input_tokens=123456 output_tokens=42"
        );
        assert_eq!(
            scrub_secrets("ghp_abcdefghijklmnopqrstuvwxyz0123 lin_api_abcdefghijklmnopqrstuvwxyz")
                .1,
            2
        );
    }
}
