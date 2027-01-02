//! Why an agent couldn't start or carry on, where the reason is on this computer rather than at its provider (DEV-285): a
//! file where it reads a folder, a folder it may not open, a read-only disk, its settings that don't parse. Retrying never
//! helps these, and the provider is not to blame: the person, or the coordinator for them, puts the file right.
//!
//! An agent's stream often hides it, so the words are read from wherever the agent said them (its error, its stderr, its
//! log), and where they name no path, the checkout is looked at for what stands in the way (`stray_in`).

use althar_kit::js::{self, patterns};
use serde::Serialize;

use super::start_failure::plain;

/// What of this computer is in the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalCauseKind {
    /// A file where a folder is read.
    NotAFolder,
    /// A folder where a file is read.
    IsAFolder,
    /// A file or a folder the agent may not open.
    NoPermission,
    /// A disk mounted read-only.
    ReadOnly,
    /// Settings it can't read.
    Config,
}

/// A reason on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocalCause {
    /// What is in the way.
    pub kind: LocalCauseKind,
    /// The agent's own line that says it.
    pub said: String,
    /// The path it is about, where the agent named it or the checkout shows it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

patterns! {
    /// A line about something the agent runs, an MCP server, a hook or a plugin: its own trouble, not the agent's.
    ASIDE = any_case(r"\bmcp\b|\bhooks?\b|\bplugins?\b");
    IN_QUOTES = new(r#"['"`][^'"`\n]*['"`]"#);
    /// Node's ENOTDIR, Rust's `Not a directory (os error 20)`, Codex's `not a directory`.
    NOT_A_FOLDER = any_case(r"\bENOTDIR\b|\bnot a directory\b|\(os error 20\)");
    IS_A_FOLDER = any_case(r"\bEISDIR\b|\bis a directory\b|\(os error 21\)");
    READ_ONLY = any_case(r"\bEROFS\b|\bread-only file system\b|\(os error 30\)");
    /// Node's EACCES, or EPERM said of a path, and Rust's `(os error 13)`. Never a bare "permission denied", which an agent
    /// says of a command its sandbox or the person refused.
    NO_PERMISSION = any_case(r"\bEACCES\b|\bEPERM\b[^\n]{0,40}'|\(os error 13\)");
    /// Codex's, Claude Code's and OpenCode's words for settings that don't load, and a TOML file that doesn't parse.
    CONFIG = any_case(r"failed to (?:re)?load (?:workspace requirements|configuration|config(?:\.toml)?\b)|error loading config(?:uration|\.toml)?|invalid configuration|toml parse error|config ?json ?error|config ?invalid ?error|invalid settings|settings (?:file )?(?:is )?invalid|toml parse error");
    /// A JSON file that doesn't parse is the agent's settings only where the line names one (`SETTINGS_FILE`): a provider's
    /// HTML error page read as JSON is the provider's trouble, and backs off as one.
    SETTINGS_PARSE = any_case(r"(?:json|jsonc) parse error|unexpected token .{0,40} in json|is not valid json");
    SETTINGS_FILE = any_case(r"\.(?:jsonc?|toml)\b");
    /// Node's `<syscall> '<path>'`, or a quoted path; git names one on Windows with `/`.
    QUOTED = new(r#"['"`]((?:\/|~[\\/]|[A-Za-z]:[\\/])[^'"`\n]+)['"`]"#);
    /// A bare absolute path.
    UNQUOTED = new(r#"(?:^|[\s=(])((?:\/|~[\\/])[^\s:'"`),]+|[A-Za-z]:[\\/][^\s:'"`),]+)"#);
    SAMPLING = new(r"\bsampling_error=(.+)$");
    TURN = new(r"\bTurn error: (.+)$");
}

fn path_in(line: &str) -> Option<&str> {
    let found = QUOTED
        .exec::<2>(line)
        .and_then(|[_, path]| path)
        .or_else(|| UNQUOTED.exec::<2>(line).and_then(|[_, path]| path))?;
    Some(found.trim_end_matches(['.', ',', ';']))
}

fn kind_of(line: &str) -> Option<LocalCauseKind> {
    if NOT_A_FOLDER.test(line) {
        Some(LocalCauseKind::NotAFolder)
    } else if IS_A_FOLDER.test(line) {
        Some(LocalCauseKind::IsAFolder)
    } else if READ_ONLY.test(line) {
        Some(LocalCauseKind::ReadOnly)
    } else if NO_PERMISSION.test(line) {
        Some(LocalCauseKind::NoPermission)
    } else if CONFIG.test(line) || (SETTINGS_PARSE.test(line) && SETTINGS_FILE.test(line)) {
        Some(LocalCauseKind::Config)
    } else {
        None
    }
}

/// Codex's log keeps the error after `sampling_error=` or `Turn error: `, after a long trace of spans. Only that part is
/// the agent's own words; the spans name the turn and the thread.
pub(super) fn own_part(line: &str) -> &str {
    SAMPLING
        .exec::<2>(line)
        .or_else(|| TURN.exec::<2>(line))
        .and_then(|[_, own]| own)
        .map_or(line, js::trim)
}

/// The local reason in what an agent said, where there is one: the first line that names it, past an MCP server's, a
/// hook's or a plugin's. None for a provider's 500 or a dropped connection.
pub fn local_cause_of(said: &str) -> Option<LocalCause> {
    plain(said).split('\n').find_map(|raw| {
        let line = own_part(js::trim(raw));
        // Said of something it runs, by its words rather than a path it names (`.opencode/plugin`).
        if line.is_empty() || ASIDE.test(&IN_QUOTES.replace_all(line, "")) {
            return None;
        }
        Some(LocalCause {
            kind: kind_of(line)?,
            said: line.to_owned(),
            path: path_in(line).map(str::to_owned),
        })
    })
}
