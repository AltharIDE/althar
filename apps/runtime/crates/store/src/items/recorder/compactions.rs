//! An agent compacting its context: one line in the thread, placed when it is first heard of and kept as it goes, with the
//! summary it kept, whole or as it came in pieces, why it failed, and how far it took the context. Pieces of the summary are
//! written with how it ended, not one by one.

use std::sync::{Arc, Mutex};

use althar_agents::connection::CompactionStatus;
use althar_kit::js;
use althar_record::fields;
use althar_record::json::Json;

use super::{Inner, Recorder, locked, word_of};
use crate::acts::ActError;
use crate::content;
use crate::items::Content;

/// How much of the summary a compaction kept is kept on its line: enough to read what the agent still knows.
pub const SUMMARY_KEPT: usize = 20_000;

/// Tokens in a line: 412k, 1.2M.
pub fn tokens_word(tokens: u64) -> String {
    let tokens = tokens as f64;
    if tokens >= 1_000_000.0 {
        format!("{}M", (tokens / 100_000.0).round() / 10.0)
    } else {
        format!("{}k", (tokens / 1000.0).round())
    }
}

/// How far a compaction took the context, from how full to how full, where the agent said both and it went down.
pub fn compacted_span(before: Option<u64>, after: Option<u64>) -> Option<String> {
    let (before, after) = before.zip(after).filter(|(before, after)| after < before)?;
    Some(format!(
        "{} → {} tokens",
        tokens_word(before),
        tokens_word(after)
    ))
}

/// How the compaction reported last stands.
pub type Compaction = CompactionStatus;

/// What the thread says of a compaction, as it stands: its line draws its own words, and a transcript reads these.
const fn title_of(status: CompactionStatus) -> &'static str {
    match status {
        CompactionStatus::InProgress => "Compacting the context.",
        CompactionStatus::Completed => "Context compacted.",
        CompactionStatus::Failed => "Couldn’t compact the context.",
        CompactionStatus::Cancelled => "Compacting the context stopped.",
    }
}

/// What the agent said of how full its context is, kept for the whole session so each recorder of it, a turn's and the one
/// between turns, reads the same. Cloning it shares it.
#[derive(Clone, Default)]
pub struct ContextTrail(Arc<Mutex<Trail>>);

#[derive(Default)]
struct Trail {
    /// The last reading.
    used: Option<u64>,
    /// The compaction under way.
    started: Option<Started>,
    /// The completed one still waiting for the reading after it.
    waiting: Option<Waiting>,
}

struct Started {
    from: Option<u64>,
    /// The first reading below where it began, since.
    reading: Option<u64>,
}

struct Waiting {
    known: Arc<Mutex<Known>>,
    from: u64,
}

/// A compaction the agent reported: its line, and what it says so far.
#[derive(Debug)]
pub(super) struct Known {
    id: Option<String>,
    content: Content,
    status: Option<CompactionStatus>,
    summary: String,
    /// How full the context was before it.
    from: Option<u64>,
    /// How far it took the context is under its line.
    said: bool,
    /// How far it took the context, waiting for its line.
    later: Option<String>,
}

/// What an event says of a compaction.
#[derive(Clone, Copy)]
pub(super) enum Said<'a> {
    Stands {
        status: CompactionStatus,
        summary: Option<&'a str>,
        error: Option<&'a str>,
    },
    /// More of the summary.
    More(&'a str),
}

/// A compaction began, was left under way or ended, settled the moment it is heard and before anything is written, so a
/// reading heard meanwhile by the other recorder of the session meets it as it stands: where it completed, its span is made
/// of how full the context was before it and the first reading below that since, or the one that comes next.
fn concluded(trail: &ContextTrail, known: &Arc<Mutex<Known>>, status: CompactionStatus) {
    let from = locked(known).from;
    let mut trail = locked(&trail.0);
    if status == CompactionStatus::InProgress {
        trail.started.get_or_insert(Started {
            from,
            reading: None,
        });
        return;
    }
    let reading = trail.started.take().and_then(|started| started.reading);
    trail.waiting = None;
    let Some(from) = from.filter(|_| status == CompactionStatus::Completed) else {
        return;
    };
    match compacted_span(Some(from), reading) {
        Some(words) => {
            locked(known).later.get_or_insert(words);
        }
        None => {
            let known = known.clone();
            trail.waiting = Some(Waiting { known, from });
        }
    }
}

impl Recorder {
    /// How the compaction reported last stands, where one was.
    pub fn compaction(&self) -> Option<Compaction> {
        let last = self.0.state().last_compaction.clone()?;
        locked(&last).status
    }

    /// Says under the compaction reported last how far it took the context, as Althar knows it: unless the agent's own
    /// readings already said.
    pub async fn describe_compaction(&self, description: &str) -> Result<(), ActError> {
        let last = self.0.state().last_compaction.clone();
        match last {
            Some(known) => self.0.say(&known, description).await,
            None => Ok(()),
        }
    }

    /// Settles the compaction reported last, where it is still under way as the turn ends without saying how it went: as
    /// `status`, with what of its summary came in.
    pub async fn settle_compaction(&self, status: CompactionStatus) -> Result<(), ActError> {
        let Some(last) = self.0.state().last_compaction.clone() else {
            return Ok(());
        };
        let settled = {
            let mut known = locked(&last);
            let Some(id) = known.id.clone() else {
                return Ok(());
            };
            if known.status != Some(CompactionStatus::InProgress) {
                return Ok(());
            }
            known.stands(status, None);
            (id, known.content.clone())
        };
        concluded(&self.0.trail, &last, status);
        self.0.update(&settled.0, settled.1).await?;
        self.0.say_later(&last).await
    }
}

impl Known {
    /// What its line says of it as it stands now, with what of its summary came in.
    fn stands(&mut self, status: CompactionStatus, error: Option<&str>) {
        let had = self.content.get("compaction").cloned();
        let mut compaction = had.unwrap_or(Json::Fields(Vec::new()));
        compaction.set_before("status", word_of(&status), &[]);
        if !self.summary.is_empty() {
            compaction.set_before("summary", self.summary.as_str(), &[]);
        }
        if let Some(error) = error {
            compaction.set_before("error", error, &[]);
        }
        self.content.set("title", title_of(status));
        self.content.set("compaction", compaction);
        self.status = Some(status);
    }
}

impl Inner {
    /// Writes under a compaction's line how far it took the context, once: the first figure stands. One that comes before
    /// the line is written waits for it.
    async fn say(&self, known: &Arc<Mutex<Known>>, description: &str) -> Result<(), ActError> {
        let line = {
            let mut known = locked(known);
            if known.said {
                return Ok(());
            }
            let Some(id) = known.id.clone() else {
                known.later.get_or_insert_with(|| description.to_owned());
                return Ok(());
            };
            known.said = true;
            known.later = None;
            known.content.set("description", description);
            (id, known.content.clone())
        };
        self.update(&line.0, line.1).await
    }

    async fn say_later(&self, known: &Arc<Mutex<Known>>) -> Result<(), ActError> {
        let later = locked(known).later.clone();
        match later {
            Some(description) => self.say(known, &description).await,
            None => Ok(()),
        }
    }

    /// How full the context is now.
    pub(super) async fn used(&self, used: u64) -> Result<(), ActError> {
        let waiting = {
            let mut trail = locked(&self.trail.0);
            trail.used = Some(used);
            match &mut trail.started {
                Some(started) => {
                    // The first reading below where the compaction began is what it took the context to: later ones, which
                    // the next calls move, never replace it.
                    if started.reading.is_none() && used < started.from.unwrap_or_default() {
                        started.reading = Some(used);
                    }
                    None
                }
                None => trail.waiting.take(),
            }
        };
        let Some(waiting) = waiting else {
            return Ok(());
        };
        match compacted_span(Some(waiting.from), Some(used)) {
            Some(words) => self.say(&waiting.known, &words).await,
            None => Ok(()),
        }
    }

    pub(super) async fn compacted(&self, id: &str, said: Said<'_>) -> Result<(), ActError> {
        let known = {
            let from = locked(&self.trail.0).used;
            let mut state = self.state();
            let known = state.compactions.entry(id.to_owned()).or_insert_with(|| {
                Arc::new(Mutex::new(Known {
                    id: None,
                    content: content!(Notice;),
                    status: None,
                    summary: String::new(),
                    from,
                    said: false,
                    later: None,
                }))
            });
            let known = known.clone();
            state.last_compaction = Some(known.clone());
            known
        };
        if let Said::Stands { status, .. } = said {
            concluded(&self.trail, &known, status);
        }
        self.flush().await?;
        let (item, content) = {
            let mut known = locked(&known);
            let (status, error) = match said {
                Said::More(text) => {
                    let all = format!("{}{text}", known.summary);
                    known.summary = js::slice_to(&all, SUMMARY_KEPT);
                    if known.id.is_some() {
                        return Ok(());
                    }
                    (CompactionStatus::InProgress, None)
                }
                Said::Stands {
                    status,
                    summary,
                    error,
                } => {
                    if let Some(summary) = summary {
                        known.summary = js::slice_to(summary, SUMMARY_KEPT);
                    }
                    (status, error)
                }
            };
            let failed = status == CompactionStatus::Failed;
            known.content.set_all(fields! {
                "source" => "runtime",
                "severity" => if failed { "warning" } else { "info" },
                "role" => "compacted",
            });
            known.stands(status, error);
            (known.id.clone(), known.content.clone())
        };
        match item {
            Some(item) => self.update(&item, content).await?,
            None => {
                let added = self.add(content).await?;
                locked(&known).id = Some(added.id);
            }
        }
        self.say_later(&known).await
    }
}
