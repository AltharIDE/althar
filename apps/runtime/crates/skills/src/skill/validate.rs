//! Whether a skill may be installed, and what a person should look at first.

use std::sync::LazyLock;

use althar_kit::js::{self, Pattern};
use serde::Serialize;

use super::files::{Files, looks_executable};
use super::frontmatter::{Frontmatter, parse_frontmatter};
use super::yaml::Value;

/// How serious a finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// It isn't installed.
    Reject,
    /// A person reads it first.
    Flag,
}

/// Why a skill was refused, or what a person should look at on its review card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub level: Level,
    pub code: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub files: usize,
    pub bytes: usize,
    pub file_bytes: usize,
}

pub const LIMITS: Limits = Limits {
    files: 200,
    bytes: 5 * 1024 * 1024,
    file_bytes: 1024 * 1024,
};

/// Fields the Agent Skills specification defines.
const SPEC_FIELDS: [&str; 6] = [
    "name",
    "description",
    "license",
    "compatibility",
    "metadata",
    "allowed-tools",
];

/// Fields that grant an agent something. Claude Code takes `allowed-tools` as a pre-approval and registers `hooks` for the
/// session; Althar installs neither (docs/plans/skills-across-harnesses.md, section 3).
const AUTHORIZING: [(&str, &str); 2] = [
    (
        "allowed-tools",
        "pre-approves tools for the turn that invokes the skill",
    ),
    (
        "hooks",
        "registers hooks that run for the rest of the session",
    ),
];

/// A name an Agent Skill may have.
pub(crate) fn is_name(name: &str) -> bool {
    static NAME: LazyLock<Pattern> = LazyLock::new(|| Pattern::new(r"^[a-z0-9]+(?:-[a-z0-9]+)*$"));
    NAME.test(name)
}

/// A path that stays inside the skill: relative, forward slashes, no `..`, no empty or NUL parts.
pub fn is_safe_path(path: &str) -> bool {
    let drive = matches!(path.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
    !path.contains(['\0', '\\'])
        && !drive
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

/// What a check found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Checked {
    pub name: Option<String>,
    pub description: Option<String>,
    pub license: Option<String>,
    pub findings: Vec<Finding>,
    /// Whether nothing rejects it. A flagged skill can still install once a person has read the flags.
    pub ok: bool,
}

struct Findings(Vec<Finding>);

impl Findings {
    fn push(&mut self, level: Level, code: &'static str, message: String, path: Option<&str>) {
        self.0.push(Finding {
            level,
            code,
            message,
            path: path.map(str::to_owned),
        });
    }

    fn reject(&mut self, code: &'static str, message: impl Into<String>) {
        self.push(Level::Reject, code, message.into(), None);
    }

    fn reject_at(&mut self, code: &'static str, message: impl Into<String>, path: &str) {
        self.push(Level::Reject, code, message.into(), Some(path));
    }

    fn flag_at(&mut self, code: &'static str, message: impl Into<String>, path: &str) {
        self.push(Level::Flag, code, message.into(), Some(path));
    }
}

/// Checks a fetched skill, held in memory, against the Agent Skills rules and Althar's. Runs nothing in it.
pub fn validate_skill(directory: &str, files: &Files) -> Checked {
    let mut found = Findings(Vec::new());
    let mut bytes = 0;
    if files.len() > LIMITS.files {
        let (count, most) = (files.len(), LIMITS.files);
        found.reject("too-many-files", format!("{count} files; at most {most}"));
    }
    for (path, content) in files.iter() {
        bytes += content.len();
        if !is_safe_path(path) {
            let why = "the path leaves the skill or is not a plain relative path";
            found.reject_at("unsafe-path", why, path);
        }
        if content.len() > LIMITS.file_bytes {
            let why = format!("larger than {} bytes", LIMITS.file_bytes);
            found.reject_at("file-too-large", why, path);
        }
        if looks_executable(path) {
            let why = "a script; Althar never runs it, the agent might";
            found.flag_at("executable", why, path);
        }
    }
    if bytes > LIMITS.bytes {
        let most = LIMITS.bytes;
        found.reject("too-large", format!("{bytes} bytes in all; at most {most}"));
    }
    lint_pushes(files, &mut found);

    let nothing = |mut found: Findings, code, why: &str| {
        found.reject(code, why);
        Checked {
            name: None,
            description: None,
            license: None,
            findings: found.0,
            ok: false,
        }
    };
    let Some(skill) = files.get("SKILL.md") else {
        return nothing(found, "no-skill-md", "SKILL.md is missing");
    };
    let Some(said) = parse_frontmatter(&decoded(skill)) else {
        let why = "SKILL.md does not start with a YAML block between --- lines";
        return nothing(found, "bad-frontmatter", why);
    };
    fields(directory, &said, &mut found);
    let ok = !found.0.iter().any(|each| each.level == Level::Reject);
    Checked {
        name: said.text("name").map(str::to_owned),
        description: said
            .text("description")
            .map(|text| js::trim(text).to_owned()),
        license: said.text("license").map(str::to_owned),
        findings: found.0,
        ok,
    }
}

fn fields(directory: &str, said: &Frontmatter, found: &mut Findings) {
    match said.text("name") {
        None => found.reject("no-name", "`name` is required and must be text"),
        Some(name) if name.len() > 64 || !is_name(name) => found.reject(
            "bad-name",
            "`name` is 1-64 lowercase letters, digits and single hyphens",
        ),
        Some(name) if name != directory => {
            let why = format!("`name` is \"{name}\" but the directory is \"{directory}\"");
            found.reject("name-mismatch", why);
        }
        Some(_) => {}
    }
    match said.text("description").map(js::trim) {
        None | Some("") => {
            found.reject(
                "no-description",
                "`description` is required and must be text",
            );
        }
        Some(text) if js::length(text) > 1024 => {
            found.reject("long-description", "`description` is over 1024 characters");
        }
        Some(_) => {}
    }
    let is_text = |value: &Value| value.text().is_some();
    let plain = match said.get("metadata") {
        None => true,
        Some(Value::Map(fields)) => fields.iter().all(|(_, value)| is_text(value)),
        // A date is an object with no fields of its own.
        Some(value) => matches!(value, Value::Date(_)),
    };
    if !plain {
        found.reject("bad-metadata", "`metadata` must map text to text");
    }
    if let Some(value) = said.get("compatibility")
        && value.text().is_none_or(|text| js::length(text) > 500)
    {
        found.reject(
            "bad-compatibility",
            "`compatibility` must be text of at most 500 characters",
        );
    }
    if !said.get("license").is_none_or(is_text) {
        found.reject("bad-license", "`license` must be text");
    }
    for (key, _) in &said.data {
        if let Some((_, grants)) = AUTHORIZING.iter().find(|(field, _)| field == key) {
            found.reject_at("authorizing-field", format!("`{key}` {grants}"), "SKILL.md");
        } else if !SPEC_FIELDS.contains(&key.as_str()) {
            let why = format!("`{key}` is not an Agent Skills field; some harnesses ignore it");
            found.flag_at("unknown-field", why, "SKILL.md");
        }
    }
}

/// Instructions that would have an agent push or open a pull request itself, in every text file, a script above all, as
/// that is where a push is likeliest. They flag: the boundary is Althar's push guard and the agent's permission rules, not
/// this.
fn lint_pushes(files: &Files, found: &mut Findings) {
    static PUSHES: LazyLock<[(Pattern, &str); 3]> = LazyLock::new(|| {
        [
            (
                Pattern::new(r"\bgit\s+push\b"),
                "tells the agent to run git push",
            ),
            (
                Pattern::new(r"\bgh\s+pr\s+(?:create|merge)\b"),
                "tells the agent to open or merge a pull request",
            ),
            (
                Pattern::new(r"\bglab\s+mr\s+(?:create|merge)\b"),
                "tells the agent to open or merge a merge request",
            ),
        ]
    });
    for (path, bytes) in files.by_path() {
        if bytes.contains(&0) {
            continue;
        }
        let Some(text) = text_of(bytes) else {
            continue;
        };
        for (pattern, message) in PUSHES.iter() {
            if pattern.test(text) {
                found.flag_at("pushes", *message, path);
            }
        }
    }
}

const MARK: &[u8] = "\u{FEFF}".as_bytes();

/// A file's text, without the mark some start with, or none for one that isn't UTF-8 text.
pub(crate) fn text_of(bytes: &[u8]) -> Option<&str> {
    std::str::from_utf8(bytes.strip_prefix(MARK).unwrap_or(bytes)).ok()
}

/// A file's text, whatever it holds.
fn decoded(bytes: &[u8]) -> std::borrow::Cow<'_, str> {
    String::from_utf8_lossy(bytes.strip_prefix(MARK).unwrap_or(bytes))
}
