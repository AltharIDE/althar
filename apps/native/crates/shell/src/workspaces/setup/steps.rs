//! What a setup's steps share, as `setup.ts` has it: the events the bootstrap protocol prints ([`Event`]), how a step
//! stops ([`Fail`]), the codes no Try again can help with ([`is_final`]), and what is read out of OpenSSH's own words (the
//! key a login finished with, the last thing it said). All pure: nothing here runs a program or touches a file.
//!
//! Not as in the TS: a thrown error is a [`Fail`] returned, and an `AbortSignal`'s reason is [`Fail::Aborted`].

use std::sync::LazyLock;

use althar_client::elsewhere::model::{SETUP_STEPS, SetupTarget};
use base64::Engine as _;
use base64::alphabet::STANDARD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use regex::Regex;
use ring::digest::{SHA256, digest};
use serde_json::{Map, Value};

/// One line of the bootstrap protocol: a JSON object with a `step` and a `state`, and what else that step says.
#[derive(Clone, Debug, PartialEq)]
pub struct Event(pub Map<String, Value>);

impl Event {
    pub fn step(&self) -> &str {
        self.str("step").unwrap_or("")
    }

    pub fn state(&self) -> &str {
        self.str("state").unwrap_or("")
    }

    /// Whether it is this step in this state.
    pub fn is(&self, step: &str, state: &str) -> bool {
        self.step() == step && self.state() == state
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        self.0.get(key).and_then(Value::as_str)
    }

    pub fn number(&self, key: &str) -> Option<u64> {
        self.0.get(key).and_then(Value::as_f64).map(|n| n as u64)
    }

    pub fn flag(&self, key: &str) -> bool {
        self.0.get(key).and_then(Value::as_bool) == Some(true)
    }

    pub fn failed(&self) -> bool {
        self.state() == "failed"
    }
}

/// The events in some text, a line each; what isn't one (not JSON, not an object with a step and a state) is left out.
pub fn events_in(text: &str) -> Vec<Event> {
    text.split('\n').filter_map(event_in).collect()
}

/// A worker's events in some text, a line each, as `workerSetup.ts` reads them: a sign-in's steps say no state, only
/// their kind.
pub fn worker_events_in(text: &str) -> Vec<Event> {
    text.split('\n')
        .filter_map(|line| match serde_json::from_str::<Value>(line) {
            Ok(Value::Object(map)) if map.contains_key("step") => Some(Event(map)),
            _ => None,
        })
        .collect()
}

fn event_in(line: &str) -> Option<Event> {
    match serde_json::from_str::<Value>(line) {
        Ok(Value::Object(map)) if map.contains_key("step") && map.contains_key("state") => {
            Some(Event(map))
        }
        _ => None,
    }
}

/// The events a host's `status` printed, which it keeps as JSON values.
pub fn events_of(values: &[Value]) -> Vec<Event> {
    values
        .iter()
        .filter_map(|value| match value {
            Value::Object(map) if map.contains_key("step") && map.contains_key("state") => {
                Some(Event(map.clone()))
            }
            _ => None,
        })
        .collect()
}

/// The server's key, seen for the first time: the person's to trust.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownKey {
    pub host: String,
    pub kind: String,
    pub fingerprint: String,
    /// The known_hosts file it goes in, and the line that goes there.
    pub file: String,
    pub line: String,
}

/// Why a step stopped.
#[derive(Debug)]
pub enum Fail {
    /// A step that stopped, with the code the window words, and the step it was at.
    Stopped(String, usize),
    /// The connection went under it: it reconnects, and the server goes on meanwhile.
    Dropped,
    /// The server's key, seen for the first time.
    Unknown(UnknownKey),
    /// The run was called off, stopped or replaced: whatever it was doing is dropped.
    Aborted,
    /// Anything else (a target OpenSSH wouldn't take): it stops as `InstallFailed`.
    Other(String),
}

impl Fail {
    pub fn stopped(code: &str, step: usize) -> Fail {
        Fail::Stopped(code.to_owned(), step)
    }

    /// Whether this is a step that stopped with this code.
    pub fn is_code(&self, wanted: &str) -> bool {
        matches!(self, Fail::Stopped(code, _) if code == wanted)
    }
}

pub type Step<T> = Result<T, Fail>;

/// A string quoted for the server's sh.
pub fn quote(value: &str) -> String {
    althar_contract::transport::ssh::quote(value)
}

/// The host of an SSH target as typed: what follows its last `@`.
pub fn host_of(target: &str) -> &str {
    target.rsplit('@').next().unwrap_or(target)
}

/// A step's place in the steps, `0` for one that isn't any.
pub fn index_of(step: &str) -> usize {
    SETUP_STEPS.iter().position(|one| *one == step).unwrap_or(0)
}

/// What Node's `Buffer.from(text, 'base64')` reads: the standard alphabet, padded or not, and the rest let go.
pub fn from_base64(blob: &str) -> Vec<u8> {
    let engine = GeneralPurpose::new(
        &STANDARD,
        GeneralPurposeConfig::new()
            .with_decode_padding_mode(DecodePaddingMode::Indifferent)
            .with_decode_allow_trailing_bits(true),
    );
    let clean: String = blob
        .chars()
        .filter(|one| one.is_ascii_alphanumeric() || matches!(one, '+' | '/'))
        .collect();
    engine.decode(clean).unwrap_or_default()
}

/// A key's fingerprint as OpenSSH writes it, from its base64 blob: `SHA256:` and the digest, unpadded.
pub fn fingerprint_of(blob: &str) -> String {
    let hash = digest(&SHA256, &from_base64(blob));
    let text = base64::engine::general_purpose::STANDARD.encode(hash.as_ref());
    format!("SHA256:{}", text.trim_end_matches('='))
}

static SUCCEEDED_A: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"Authentication succeeded \(publickey\)").unwrap());
static SUCCEEDED_B: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"Authenticated to .* using "publickey""#).unwrap());
static PARTIAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)partial success").unwrap());
static ACCEPTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"Server accepts key:").unwrap());
static SIGNING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"signing failed|sign_and_send_pubkey").unwrap());
static FINGERPRINT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(SHA256:[A-Za-z0-9+/]+)").unwrap());

/// The fingerprint of the key a login finished with, from `ssh -v`'s log, or none where it can't be told for sure.
/// OpenSSH logs "Server accepts key" when the server would take a key, before it signs with it; where signing fails it
/// offers the next. So it's the last key accepted before authentication succeeded over publickey, with no signing failure
/// after it. A login that needed more than one (partial success) or ended otherwise isn't read.
pub fn logged_in_with(log: &str) -> Option<String> {
    let lines: Vec<&str> = log
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    let succeeded = lines
        .iter()
        .position(|line| SUCCEEDED_A.is_match(line) || SUCCEEDED_B.is_match(line))?;
    let before = &lines[..succeeded];
    if before.iter().any(|line| PARTIAL.is_match(line)) {
        return None;
    }
    let at = before.iter().rposition(|line| ACCEPTS.is_match(line))?;
    if before[at + 1..].iter().any(|line| SIGNING.is_match(line)) {
        return None;
    }
    FINGERPRINT
        .captures(before[at])
        .map(|found| found[1].to_owned())
}

/// The last thing SSH said that isn't its own chatter, for What it ran.
pub fn last_words(stderr: &str) -> Option<String> {
    stderr
        .split('\n')
        .map(str::trim)
        .rfind(|line| {
            !line.is_empty()
                && !line.starts_with("debug")
                && !line.starts_with("Warning: Permanently")
        })
        .map(|line| line.chars().take(300).collect())
}

/// Codes no Try again can help with: the server itself can't run a workspace.
const FINAL: [&str; 6] = [
    "UnsupportedOS",
    "UnsupportedArchitecture",
    "NoSystemd",
    "AccountConflict",
    "NoRelease",
    "NeedsNewerApp",
];

/// In a distro, systemd off is Althar's to turn on (`systemd`), and a distro gone or WSL not there no Try again helps.
const FINAL_IN_WSL: [&str; 7] = [
    "UnsupportedArchitecture",
    "NoSystemd",
    "SystemdPending",
    "AccountConflict",
    "NoRelease",
    "NeedsNewerApp",
    "WslNotInstalled",
];

/// Whether no Try again can help with what stopped a setup on `target`.
pub fn is_final(target: &SetupTarget, problem: Option<&str>) -> bool {
    let problem = problem.unwrap_or("");
    if target.is_wsl() {
        FINAL_IN_WSL.contains(&problem)
    } else {
        FINAL.contains(&problem)
    }
}
