//! The cards of what waits on a call of the person's: a permission, a question, a stuck step, issues to file, a plan that
//! waits for an abandoned task; and the card of a call no task on the board waits on.

use althar_contract::{BoardCall, BoardTask, HomeEventStepResultStep, StuckStep, StuckStepWhy};
use althar_words::args::{Stuck, StuckLimit};
use althar_words::words;

use super::{Card, Next, Press, base_of, stamp, text, with_handed};
use crate::features::board::lanes::Waiting;
use crate::shared::calls::{more_of, where_of};
use crate::shared::tasks::waiting::{issues_word_of, kind_words};
use crate::shared::tasks::{TaskStatus, Waiting as Blocked, abandoned_blocker};
use crate::shared::words::{ago, clock, device};

/// A call's kind, in its word: an agent's question; a checkout; out of usage or stuck if it is about a step; else a
/// permission (`callKindOf`), read off the board's own call.
pub fn call_kind_of(call: &BoardCall) -> &'static str {
    match (call.kind.as_str(), &call.stuck) {
        ("question", _) => kind_words::question(),
        ("checkout", _) => kind_words::checkout(),
        (_, None) => kind_words::permission(),
        (_, Some(stuck)) => match stuck.why {
            StuckStepWhy::UsageLimit => kind_words::limit(),
            StuckStepWhy::WaitingOnPerson => kind_words::waiting(),
            _ => kind_words::stuck(),
        },
    }
}

/// Whether a step stuck because something failed, rather than waits: said on its card as a problem.
fn failed_step(why: StuckStepWhy) -> bool {
    matches!(
        why,
        StuckStepWhy::SignedOut
            | StuckStepWhy::SignInEnded
            | StuckStepWhy::NotInstalled
            | StuckStepWhy::FailedToStart
            | StuckStepWhy::NotConnected
            | StuckStepWhy::Transient
            | StuckStepWhy::PushRefused
    )
}

/// A stuck step that signing its agent in again puts right: whose agent, by id; none for any other.
fn sign_in_for(stuck: Option<&StuckStep>) -> Option<&str> {
    stuck
        .filter(|stuck| {
            matches!(
                stuck.why,
                StuckStepWhy::SignedOut | StuckStepWhy::SignInEnded
            )
        })
        .and_then(|stuck| stuck.agent_id.as_deref())
}

/// A stuck step as its sentences read it.
fn stuck_words(stuck: &StuckStep) -> Stuck<'_> {
    Stuck {
        why: stuck.why.as_str(),
        detail: stuck.detail.as_deref(),
        service: stuck.service.as_deref(),
        round: stuck.round.into(),
        open: stuck.open.into(),
        limit: stuck.limit.as_ref().map(|limit| StuckLimit {
            left: limit.left.map(Into::into),
        }),
        queued: stuck.queued,
        into: stuck.into.as_deref(),
    }
}

/// What stopped a step, in a few words: publishing, or what went wrong with the agent named (`StuckCall`'s
/// `text.what`, `text.publishing`).
fn stuck_what(stuck: &StuckStep, name: &dyn Fn(Option<&str>) -> String, now: &str) -> String {
    let said = words().app.task.stuck;
    if stuck.step == HomeEventStepResultStep::Publish && stuck.why != StuckStepWhy::NotConnected {
        return said.publishing(&stuck_words(stuck));
    }
    let named = name(stuck.agent_id.as_deref());
    let agent = if named.is_empty() {
        text().the_agent
    } else {
        named.as_str()
    };
    let resets = stuck
        .limit
        .as_ref()
        .and_then(|limit| limit.resets_at.as_deref())
        .map(|at| clock(at, stamp(now)));
    said.what(&stuck_words(stuck), agent, device().this, resets.as_deref())
}

/// What a permission asks to be allowed, in a line: the command it would run; what can't be undone, by its name; else
/// what the agent said it wants to do. A Local task's ask for its checkout says what Althar asks.
fn asked_of(call: &BoardCall, card: &mut Card) {
    if let Some(irreversible) = &call.irreversible {
        card.why = Some(irreversible.verb.clone());
    } else if let (true, Some(command)) = (call.kind.as_str() == "permission", &call.command) {
        card.why = Some(text().wants_to_run.to_owned());
        card.command = Some(call.label.clone().unwrap_or_else(|| command.clone()));
        card.command_whole = Some(command.clone());
    } else {
        card.why = Some(call.title.clone());
    }
}

/// What a permission its chat asks says in one short line, never its command, nor the title the agent's adapter gave it,
/// which is often the command with a verb in front: what can't be undone, by its action and so; else, for a command,
/// that it wants to run one; else what it said, where that is short. The command is in its chat, where it is decided
/// (`canvases/ArtifactOnBoard.askedIn`, until that feature is ported).
fn asked_in(call: &BoardCall) -> String {
    let said = words().app.projects.artifact_on_board;
    if let Some(irreversible) = &call.irreversible {
        return said.irreversible(&irreversible.verb);
    }
    if call.command.is_some() {
        return said.wants_to_run.to_owned();
    }
    let title = call.title.trim();
    if title.is_empty() || title.contains('\n') || title.chars().count() > 60 {
        said.wants_allowed.to_owned()
    } else {
        title.to_owned()
    }
}

/// A permission, or a checkout ask, of a task the board shows no card of as waiting: an artifact's chat, or a plan not
/// started. The same card as a waiting task's: its task's title, what it asks, and its task a press away, to decide there.
pub fn permission_card_of(call: &BoardCall, artifact: bool, now: &str) -> Card {
    let mut card = Card {
        status: Some(TaskStatus::Yours),
        word: call_kind_of(call).to_owned(),
        title: where_of(call.task_title.as_deref()),
        at: Some(ago(&call.created_at, stamp(now))),
        ..Card::default()
    };
    // An artifact's chat never has its command on the board: it is in its chat.
    if artifact {
        card.why = Some(asked_in(call));
        card.why_one_line = true;
    } else {
        asked_of(call, &mut card);
    }
    card
}

/// Whether a call asks for an answer of yes or no: a permission, or a checkout; not a question or a stuck step.
fn is_ask(call: &BoardCall) -> bool {
    call.stuck.is_none() && call.kind.as_str() != "question"
}

/// A task that waits on a call of the person's: the call's kind, and why, under its title; for a permission, what it
/// asks to be allowed, in a line. It is answered in its task. A step stuck because something failed says so as a
/// problem, and where signing its agent in again puts it right, its strip does that, in place (`can_sign_in`); once
/// signed in, its task's Try again picks up where it stopped.
pub fn waiting_card_of(
    waiting: &Waiting,
    name: &dyn Fn(Option<&str>) -> String,
    can_sign_in: bool,
    now: &str,
) -> Card {
    let Waiting { task, call } = waiting;
    let mut card = base_of(task, Some(TaskStatus::Yours));
    // What it asks; for a step that needs the person, what stopped it.
    let why = match &call.stuck {
        None => call.title.clone(),
        Some(stuck) => stuck_what(stuck, name, now),
    };
    card.word = call_kind_of(call).to_owned();
    card.at = Some(ago(&call.created_at, stamp(now)));
    let failed = call
        .stuck
        .as_ref()
        .is_some_and(|stuck| failed_step(stuck.why));
    if failed {
        card.problem = Some(why);
    } else if is_ask(call) {
        asked_of(call, &mut card);
    } else {
        card.why = Some(why);
    }
    if let (Some(agent_id), true) = (sign_in_for(call.stuck.as_ref()), can_sign_in) {
        card.next = vec![Next::Step {
            words: text().sign_in.to_owned(),
            signal: true,
            busy: false,
            doing: None,
            label: None,
            press: Some(Press::SignIn {
                agent_id: agent_id.to_owned(),
            }),
        }];
    }
    // A question's one step is to answer it, in its task.
    if call.kind.as_str() == "question" {
        card.next = vec![Next::Step {
            words: text().answer.to_owned(),
            signal: true,
            busy: false,
            doing: None,
            label: None,
            press: None,
        }];
    }
    with_handed(task, card)
}

/// A task that waits on issues its lead drafted, or changes it proposed to its issue: what to do, in its task, where
/// they are.
pub fn issues_card_of(work: &BoardTask) -> Card {
    let mut card = base_of(work, Some(TaskStatus::Yours));
    card.word = issues_word_of(work.issues.as_ref()).to_owned();
    card
}

/// A plan that waits for a task that was abandoned (tasks wait for their blockers): the person's, in Needs you, saying
/// which; its page and its plan card start it anyway, reopen that one, or stop waiting for it.
pub fn abandoned_card_of(work: &BoardTask) -> Card {
    let gone = abandoned_blocker(Blocked {
        phase: Some(work.phase),
        waits_for: work.waits_for.as_deref(),
    });
    let mut card = base_of(work, Some(TaskStatus::Yours));
    card.word = kind_words::abandoned().to_owned();
    card.why = gone.map(|gone| words().app.shared.blockers.abandoned(&gone.title));
    card
}

/// A call no task on the board waits on, as its card says it: a question, with its options; or a stuck step; or a
/// permission or a checkout, as the bar's preview says it (its card on the board is `permission_card_of`).
// kit: board/CallCard once the kit is the model's to name.
#[derive(Clone, Debug, PartialEq)]
pub struct CallCard {
    pub kind: String,
    pub title: String,
    pub because: Option<String>,
    /// What went wrong, under where it is, for a step stuck because something failed.
    pub problem: Option<String>,
    pub options: Vec<String>,
    /// Where it waits: its task, or the coordinator.
    pub from: String,
    pub at: String,
    /// What the card offers to decide it with, where it isn't the kit's own word: Answer, for a question.
    pub decide: Option<String>,
    pub next: Vec<Next>,
}

pub fn call_card_of(
    waiting: &BoardCall,
    name: &dyn Fn(Option<&str>) -> String,
    can_sign_in: bool,
    now: &str,
) -> CallCard {
    let from = where_of(waiting.task_title.as_deref());
    let at = ago(&waiting.created_at, stamp(now));
    // An agent's question, with its options where it asks one thing: answered where it was asked.
    if waiting.kind.as_str() == "question" {
        let fields = waiting
            .question
            .as_ref()
            .map(|question| question.fields.as_slice())
            .unwrap_or_default();
        return CallCard {
            kind: kind_words::question().to_owned(),
            title: waiting.title.clone(),
            because: waiting
                .question
                .as_ref()
                .and_then(|question| question.why.clone())
                .or_else(|| more_of(fields)),
            problem: None,
            options: fields
                .first()
                .map(|field| field.options.iter().map(|one| one.label.clone()).collect())
                .unwrap_or_default(),
            from,
            at,
            decide: Some(text().answer.to_owned()),
            next: Vec::new(),
        };
    }
    if let Some(stuck) = &waiting.stuck {
        let what = stuck_what(stuck, name, now);
        let failed = failed_step(stuck.why);
        // A step stuck because something failed: what went wrong as a problem under where it is, and what fixes it in
        // its strip.
        return CallCard {
            kind: call_kind_of(waiting).to_owned(),
            title: if failed {
                waiting.task_title.clone().unwrap_or_else(|| what.clone())
            } else {
                what.clone()
            },
            because: None,
            problem: (failed && waiting.task_title.is_some()).then_some(what),
            options: Vec::new(),
            from,
            at,
            decide: None,
            next: match (sign_in_for(Some(stuck)), can_sign_in) {
                (Some(agent_id), true) => vec![Next::Step {
                    words: text().sign_in.to_owned(),
                    signal: true,
                    busy: false,
                    doing: None,
                    label: None,
                    press: Some(Press::SignIn {
                        agent_id: agent_id.to_owned(),
                    }),
                }],
                _ => Vec::new(),
            },
        };
    }
    CallCard {
        kind: call_kind_of(waiting).to_owned(),
        title: waiting.title.clone(),
        because: Some(waiting.reason.clone()),
        problem: None,
        options: Vec::new(),
        from,
        at,
        decide: None,
        next: Vec::new(),
    }
}
