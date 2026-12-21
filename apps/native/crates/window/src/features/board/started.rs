//! Where a task stands as its parent's thread says it, in the board's own words: the word its card carries, the colour of
//! the lane it is in, and in a few more words what the board says under it: how long it waits to start, why it needs
//! you, its pull request and how its checks went. A lead that started the task sees the same on the chip in its thread
//! and in its parts, as the board moves; nothing here is stored.

use althar_contract::{BoardCall, BoardTask, ChangeSummary, ChangeSummaryState, TaskPhase};
use althar_words::types::AppProjectsStarted;
use althar_words::words;
use jiff::Timestamp;

use super::cards::calls::call_kind_of;
use super::cards::{ready_card_of, running_card_of, status_word, stopped_card_of, text};
use crate::shared::tasks::TaskStatus;
use crate::shared::tasks::is_folded;
use crate::shared::tasks::standing::{facts_of, standing_of};

/// The colour a task's chip stands in: where it stands, or settled as merged or abandoned.
// kit: thread/StartedTone once the kit is the model's to name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartedTone {
    Status(TaskStatus),
    Merged,
    Abandoned,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stands {
    pub tone: StartedTone,
    pub word: String,
    pub detail: Option<String>,
}

/// The words a task's chip says (`startedText`): the board's, and the one a task that needs you says.
pub fn started_text() -> AppProjectsStarted {
    words().app.projects.started
}

/// What a task that needs you says (`startedText.needsYou`).
pub fn needs_you() -> &'static str {
    status_word(TaskStatus::Yours)
}

/// A pull request by name, with how it stands: #812 · All 4 checks passed.
fn change_words(change: &ChangeSummary) -> String {
    let name = format!(
        "{}{}",
        change.prefix,
        super::cards::whole(change.number.get())
    );
    if change.state != ChangeSummaryState::Open {
        return name;
    }
    match facts_of(change, &standing_of(change)).first() {
        None => name,
        Some(first) => format!("{name} · {}", first.words),
    }
}

fn stands(tone: StartedTone, word: impl Into<String>, detail: Option<String>) -> Stands {
    Stands {
        tone,
        word: word.into(),
        detail,
    }
}

/// What the board says of a task: the word on its card, its colour, and what more it says under it.
pub fn stands_of(
    work: &BoardTask,
    call: Option<&BoardCall>,
    now: &str,
    name: &dyn Fn(Option<&str>) -> String,
) -> Stands {
    let t = text();
    let said = started_text();
    let open = work
        .change
        .as_ref()
        .filter(|change| change.state == ChangeSummaryState::Open);
    let queued = StartedTone::Status(TaskStatus::Queued);
    match work.phase {
        TaskPhase::Drafting => stands(queued, said.drafting, None),
        TaskPhase::Planned => {
            let starts_at = work
                .plan
                .as_ref()
                .and_then(|plan| plan.starts_at.as_deref());
            stands(
                queued,
                t.planned,
                Some(match starts_at {
                    None => said.held_why.to_owned(),
                    Some(at) => t.starts_in(seconds_until(at, now)),
                }),
            )
        }
        TaskPhase::Held => stands(
            StartedTone::Status(TaskStatus::Stopped),
            said.held,
            Some(said.held_why.to_owned()),
        ),
        TaskPhase::Running => {
            let card = running_card_of(work, now, name, None);
            stands(
                StartedTone::Status(card.status.unwrap_or(TaskStatus::Running)),
                card.word,
                open.map(change_words),
            )
        }
        TaskPhase::Waiting => stands(
            StartedTone::Status(TaskStatus::Yours),
            needs_you(),
            call.map(|call| call_kind_of(call).to_owned()),
        ),
        TaskPhase::Ready => {
            let card = ready_card_of(work, None);
            stands(
                StartedTone::Status(TaskStatus::Yours),
                card.word,
                work.change.as_ref().map(change_words),
            )
        }
        TaskPhase::Kept => stands(StartedTone::Status(TaskStatus::Done), said.kept, None),
        TaskPhase::Stopped => {
            // Folded into another task, most often the one whose thread this is: settled in all but name, and nothing
            // more to say.
            if is_folded(work.stopped.as_ref()) {
                return stands(StartedTone::Status(TaskStatus::Done), said.folded, None);
            }
            // Stopped by the lead of the task whose thread this is: its reason alone, as who stopped it is that lead.
            if let Some(stopped) = &work.stopped
                && stopped.who == Some(althar_contract::SettingChangerKind::Lead)
                && stopped.lead.as_ref().map(|lead| &lead.thread_id)
                    == work.started_by.as_ref().map(|parent| &parent.thread_id)
                && let Some(why) = &stopped.why
            {
                return stands(
                    StartedTone::Status(TaskStatus::Stopped),
                    status_word(TaskStatus::Stopped),
                    Some(
                        why.trim()
                            .strip_suffix('.')
                            .unwrap_or(why.trim())
                            .to_owned(),
                    ),
                );
            }
            let card = stopped_card_of(work, now, None);
            stands(
                StartedTone::Status(TaskStatus::Stopped),
                card.word,
                card.why,
            )
        }
        TaskPhase::Settled => match &work.change {
            Some(change) if change.state == ChangeSummaryState::Merged => {
                stands(StartedTone::Merged, said.merged, Some(change_words(change)))
            }
            _ if work.state == "abandoned" => stands(StartedTone::Abandoned, t.abandoned, None),
            _ => stands(
                StartedTone::Status(TaskStatus::Done),
                status_word(TaskStatus::Done),
                None,
            ),
        },
    }
}

/// How many whole seconds until a time, never less than none.
fn seconds_until(at: &str, now: &str) -> f64 {
    match (at.parse::<Timestamp>(), now.parse::<Timestamp>()) {
        (Ok(at), Ok(now)) => (((at.as_millisecond() - now.as_millisecond()) as f64) / 1000.0)
            .ceil()
            .max(0.0),
        _ => 0.0,
    }
}
