//! Whether each part of the person's own setup loads in the agent it is for (packages/runtime/src/agents/tools/
//! setupHealth.ts; docs/decisions/the-persons-setup.md, "When part of it doesn't load"), as Settings marks it: Claude
//! Code's settings, hooks, agents, commands, output styles, skills and plugins, and Codex's `config.toml` and skills. One
//! broken file is one part; Althar only reads them.
//!
//! In the agents' own words where they say it, asked as `health` asks about servers and kept beside its record
//! (`setup-health.json`): Claude Code's `initialize` and `get_settings` (which agents it loaded, and each settings file it
//! skipped, with why), and Codex's app-server (`configWarning`, and each skill `skills/list` couldn't load). Neither runs a
//! turn, a hook or a server, and they are asked only as Settings opens, at most every few minutes. The rest Althar reads
//! itself, each check. What an agent said of a file stands only while the file hasn't changed since. What was found is kept
//! with what they said, and Settings reads that: no folder is walked as it asks.

mod answers;
mod asking;
mod files;
mod front;
mod hooks;
mod parts;
mod plugins;

use std::io;
use std::path::Path;
use std::sync::Arc;

use althar_agents::servers::SyncedAgent;
use althar_agents::system::Computer;
use althar_kit::background::{Background, Closed, Queue, Scope};
use althar_kit::js::{self, patterns};
use althar_wire::generated::SetupPartKind;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::oneshot;

pub use answers::{claude_answers, codex_answers};
pub(super) use asking::Talks;
pub use asking::{Asking, Converses};
pub use front::{Front, front_of};
pub use hooks::{MatcherProblem, matcher_problem};
pub use parts::scan;
pub use plugins::{PluginProblem, plugin_problem};

use super::records;
use crate::agents::off_thread;

const FILE: &str = "setup-health.json";

/// How long what an agent last said is kept while it can't be asked, in milliseconds.
const KEPT_FOR: i64 = 24 * 60 * 60 * 1000;

/// How often the agents are asked again, at most, in milliseconds: the files are read each time.
const ASK_EVERY: i64 = 5 * 60 * 1000;

/// A settings file Claude Code skipped, as `get_settings` says it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsError {
    pub file: String,
    pub path: String,
    pub message: String,
}

/// What Claude Code said, when: the agents it loaded, and the settings files it skipped.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaudeHeard {
    #[serde(default)]
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<SettingsError>>,
}

/// A warning of Codex's about a settings file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Warned {
    pub path: String,
    pub words: String,
}

/// A skill Codex couldn't load.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillError {
    pub path: String,
    pub message: String,
}

/// What Codex said, when: its warnings about a settings file, and the skills it couldn't load.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodexHeard {
    #[serde(default)]
    pub at: String,
    pub config: Vec<Warned>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills: Option<Vec<SkillError>>,
}

/// A part that doesn't load, as the record keeps it: what Settings shows of it, when that was known (when the agent said
/// it, or when Althar read it), and its file as found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub agent: SyncedAgent,
    pub kind: SetupPartKind,
    pub name: String,
    pub r#where: String,
    pub why: String,
    pub loads: bool,
    /// The agent that said so; none where Althar read it.
    pub by: Option<SyncedAgent>,
    pub at: String,
    pub file: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupRecord {
    /// When the agents were last asked; none before the first time.
    pub checked_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claude_said: Option<ClaudeHeard>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codex_said: Option<CodexHeard>,
    /// Each part that didn't load when the setup was last read, by what the agents said and Althar's own reading; none
    /// before the first time.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parts: Option<Vec<Part>>,
}

/// What was last kept; nothing where nothing was, or where the file is damaged. A part that doesn't read is left out, not
/// the record. Never runs a command.
pub fn read(folder: &Path) -> SetupRecord {
    let kept = records::json_in(folder, FILE).unwrap_or_default();
    let at = |said: &Value| said.get("at").is_some_and(Value::is_string);
    let claude = kept.get("claudeSaid").filter(|said| at(said));
    let codex = kept.get("codexSaid").filter(|said| at(said));
    let part = |part: &Value| {
        // One found by an agent, or by none: one that says neither isn't one.
        part.get("by")?;
        let part = Part::deserialize(part).ok()?;
        (!matches!(part.kind, SetupPartKind::Unknown(_))).then_some(part)
    };
    let parts = kept.get("parts").and_then(Value::as_array);
    SetupRecord {
        checked_at: (kept.get("checkedAt").and_then(Value::as_str)).map(str::to_owned),
        claude_said: claude.and_then(|said| ClaudeHeard::deserialize(said).ok()),
        codex_said: codex.and_then(|said| CodexHeard::deserialize(said).ok()),
        parts: parts.map(|parts| parts.iter().filter_map(part).collect()),
    }
}

fn write(folder: &Path, kept: &SetupRecord) -> io::Result<()> {
    records::write_value(folder, FILE, &serde_json::to_value(kept)?)
}

/// The most of the agent's words kept, in characters.
const WORDS_LENGTH: usize = 300;

patterns! {
    SPACES = new(r"\s+");
}

/// Words as kept: on one line, at most 300 characters.
fn one_line(words: &str) -> String {
    let one = SPACES.replace_all(words, " ");
    let one = js::trim(&one);
    if js::length(one) > WORDS_LENGTH {
        format!("{}…", js::trim_end(&js::slice_to(one, WORDS_LENGTH - 1)))
    } else {
        one.to_owned()
    }
}

/// Words as a list reads: a, b and c.
fn and_list(words: &[String]) -> String {
    match words {
        [rest @ .., last] if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => words.first().cloned().unwrap_or_default(),
    }
}

/// Whether what was said at `at` is still young enough, at `now`.
fn fresh(at: &str, now: &str, kept: i64) -> bool {
    match (js::date_parse(at), js::date_parse(now)) {
        (Some(then), Some(now)) => now - then < kept,
        _ => false,
    }
}

/// Asks Claude Code and Codex, through their own commands, what of the person's setup they load, where they weren't asked
/// in the last few minutes, reads the rest of it, and keeps both for Settings. An agent that couldn't be asked keeps what it
/// last said. One at a time: the runtime runs it in its rounds of `SetupHealth.ask`.
pub async fn check(
    theirs: &Arc<Computer>,
    folder: &Arc<Path>,
    talks: &dyn Converses,
    now: impl Fn() -> String,
) -> io::Result<()> {
    let of = folder.clone();
    let before = off_thread(move || read(&of)).await;
    let checked = before.checked_at.as_deref();
    let mut next = if checked.is_some_and(|at| fresh(at, &now(), ASK_EVERY)) {
        // The agents at most every few minutes; the files each time, so a file the person fixed shows fixed.
        before
    } else {
        let asked = tokio::join!(asking::claude(talks), asking::codex(talks, theirs));
        let at = now();
        // An agent that couldn't be asked keeps what it last said, for a day.
        SetupRecord {
            claude_said: match asked.0 {
                Some(heard) => Some(ClaudeHeard {
                    at: at.clone(),
                    ..heard
                }),
                None => (before.claude_said).filter(|said| fresh(&said.at, &at, KEPT_FOR)),
            },
            codex_said: match asked.1 {
                Some(heard) => Some(CodexHeard {
                    at: at.clone(),
                    ..heard
                }),
                None => (before.codex_said).filter(|said| fresh(&said.at, &at, KEPT_FOR)),
            },
            checked_at: Some(at),
            parts: None,
        }
    };
    let (theirs, folder, now) = (theirs.clone(), folder.clone(), now());
    off_thread(move || {
        next.parts = Some(scan(&theirs, &next, &now));
        write(&folder, &next)
    })
    .await
}

/// Settings' check of the person's own setup, as Skills or Agents opens: a round of the runtime's background work by name
/// (`SetupHealth.ask`), woken by each opening and by nothing else, so neither agent is started while Settings stays closed.
/// The agents are asked at most every few minutes; the files are read each round.
#[derive(Clone)]
pub struct SetupHealth(Queue<oneshot::Sender<()>>);

/// Closes the queue as the rounds are over, so whoever still waits for one is let go.
struct Over(Queue<oneshot::Sender<()>>);

impl Drop for Over {
    fn drop(&mut self) {
        self.0.close();
    }
}

impl SetupHealth {
    /// Its rounds begun.
    pub fn begin(
        (background, scope): (&Background, &Scope),
        theirs: Arc<Computer>,
        folder: Arc<Path>,
        talks: Arc<dyn Converses>,
    ) -> Self {
        let asked: Queue<oneshot::Sender<()>> = Queue::unbounded();
        let (queue, clock) = (asked.clone(), background.clock().clone());
        background.run("SetupHealth.ask", scope, move |looping| async move {
            let _over = Over(queue.clone());
            let now = || althar_kit::clock::iso_of_millis(clock.now_millis());
            loop {
                let Ok(first) = looping.take(&queue).await else {
                    return Err::<(), Closed>(Closed);
                };
                let round = async {
                    // Each opening that came while it waited has its answer from this round.
                    let rest = queue.clear();
                    if let Err(error) = check(&theirs, &folder, talks.as_ref(), now).await {
                        tracing::warn!(%error, "Could not read the person’s own setup");
                    }
                    for one in std::iter::once(first).chain(rest) {
                        // One that stopped waiting is told nothing.
                        let _ = one.send(());
                    }
                };
                looping.round(round).await;
            }
        });
        Self(asked)
    }

    /// Reads the person's setup again, and asks their agents where it is time to: over once what it found is kept.
    pub async fn check(&self) {
        let (tell, told) = oneshot::channel();
        self.0.offer(tell);
        // Its rounds are over as Althar stops: nothing more is read.
        let _ = told.await;
    }
}
