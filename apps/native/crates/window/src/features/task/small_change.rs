//! A small change's card (the renderer's `features/task/thread/SmallChangeOf.tsx`): its route, read from the task as it
//! stands. Merge does what the task's own Merge does. Its review stop moves the review before the merge, which makes it a
//! full task, keeps it after, or takes it off, at once, and goes back with a line where that fails.
//!
//! Its pull request is read from the task's head as it stands, not only from the card as it was made: the head is read
//! again after a merge, the card isn't.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use althar_client::{Failed, Workspace};
use althar_contract::{
    AfterMergeRule, ChangeSummary, ChangeSummaryState, ChecksSummaryOutcome, PlanStep, PlanStepKey,
    SmallChangeItemContent, SmallChangeStep, SmallChangeStepKey, calls,
};
use serde_json::json;

use super::outputs::Accept;
use crate::data::merges::MergeStanding;
use crate::model::{Scope, State};
use crate::shared::conversation::model::command;

/// When its review reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    After,
    Before,
    None,
}

/// Who is on a step as read: the lead as the board reads who leads next, the reviewer as the card reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Seat {
    pub agent_id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl Seat {
    fn of(step: &PlanStep) -> Seat {
        Seat {
            agent_id: step.agent_id.clone(),
            model: step.model.clone(),
            effort: step.effort.clone().flatten(),
        }
    }
}

/// What it does, under its route: with its lead, and its reviewer where it has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Explain {
    NoReviewer,
    BeforeShip,
    FullTask,
    NoReview,
    /// Its review sends back every finding, or the major ones alone.
    After {
        all: bool,
    },
}

/// Where its review's findings are: its review task's thread, or its report in this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Findings {
    Thread(String),
    Item(String),
}

/// Its card, as it stands: its states named as the kit names them.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub started: String,
    /// When its lead reported what it changed, and what, without the step's own verb.
    pub changed: Option<(Option<String>, String)>,
    pub checks: Checks,
    pub merge: &'static str,
    pub merged_at: Option<String>,
    pub when: When,
    pub review: &'static str,
    pub findings: f64,
    pub review_at: Option<String>,
    pub explain: Explain,
    pub lead: Seat,
    pub reviewer: Option<Seat>,
    /// Merging it, where it is ready to be; and past its queue, where its host lets the person.
    pub merges: Option<Accept>,
    pub bypasses: Option<Accept>,
    /// Its review stop can be moved.
    pub chooses: bool,
    /// Its review before Ship, in the runtime's words for where it stands.
    pub before_ship: Option<Option<String>>,
    pub found: Option<Findings>,
    /// Only its lead changes in its team's dialog: its review keeps its timing.
    pub lead_only: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Checks {
    pub state: &'static str,
    pub passed: f64,
    pub total: f64,
    pub failing: Option<String>,
    pub at: Option<String>,
}

fn step(card: &SmallChangeItemContent, key: SmallChangeStepKey) -> Option<&SmallChangeStep> {
    card.steps.iter().find(|step| step.key == key)
}

/// Its checks, from its pull request as last seen.
fn checks_of(card: &SmallChangeItemContent, change: Option<&ChangeSummary>) -> Checks {
    let at = step(card, SmallChangeStepKey::Checks).and_then(|step| step.at.clone());
    let Some(summary) = change.and_then(|change| change.checks.as_ref()) else {
        return Checks {
            state: "waiting",
            passed: 0.0,
            total: 0.0,
            failing: None,
            at,
        };
    };
    Checks {
        state: match summary.outcome {
            ChecksSummaryOutcome::None if summary.total.get() > 0.0 => "waiting",
            ChecksSummaryOutcome::None => "none",
            ChecksSummaryOutcome::Running => "running",
            ChecksSummaryOutcome::Passed => "passed",
            ChecksSummaryOutcome::Failed => "failed",
        },
        passed: summary.passed.get(),
        total: summary.total.get(),
        failing: summary.failing.first().cloned(),
        at,
    }
}

/// When its review reads it, as the card says: before the merge once it was made a full task, none where its rule or its
/// own word says so.
pub fn when_of(card: &SmallChangeItemContent, reviewed: bool) -> When {
    if card.full_task.is_some() || card.review.is_some() {
        When::Before
    } else if card.review_after.is_some() {
        When::After
    } else if card.review_after_merge == Some(false) {
        if reviewed { When::Before } else { When::None }
    } else if !reviewed
        || card
            .after_merge
            .as_ref()
            .is_some_and(|rule| rule.holds == AfterMergeRule::None)
    {
        When::None
    } else {
        When::After
    }
}

/// What the person did to a card, over what is read of it.
#[derive(Clone, Debug, Default)]
pub struct Pressed {
    /// When its review reads, chosen: until the card says otherwise than it did (`was`).
    chosen: Option<(When, When)>,
    /// Which choice it is, of those made: an earlier one's refusal leaves it.
    choice: u64,
    /// The steps of its team they saved, each with what was read of it then: until a read of its own says it, or says
    /// something else, so a later change of lead doesn't hide behind it.
    lead: Option<Saved>,
    review: Option<Saved>,
    error: Option<String>,
}

#[derive(Clone, Debug)]
struct Saved {
    step: PlanStep,
    baseline: Option<Seat>,
}

impl Saved {
    /// What is shown of it: none once its own read says it, or anything else than it did.
    fn over(&self, read: &Option<Seat>) -> Option<Option<Seat>> {
        (*read == self.baseline).then(|| (!self.step.skipped).then(|| Seat::of(&self.step)))
    }
}

fn read_reviewer(card: &SmallChangeItemContent) -> Option<Seat> {
    card.reviewer.as_ref().map(|one| Seat {
        agent_id: one.agent_id.clone(),
        model: one.model.clone(),
        effort: None,
    })
}

/// Who leads it from its next turn: as the board reads it, which follows a lead changed through the composer too.
fn read_lead(card: &SmallChangeItemContent, planned: Option<&PlanStep>) -> Seat {
    planned.map(Seat::of).unwrap_or_else(|| Seat {
        agent_id: card.lead.agent_id.clone(),
        model: card.lead.model.clone(),
        effort: card.lead.effort.clone().flatten(),
    })
}

/// Its card: with its lead as the board plans it (`planned`), its pull requests as the task's head reads them now
/// (`changes`), and where the merge of one stands (`standing`).
pub fn shown(
    card: &SmallChangeItemContent,
    pressed: &Pressed,
    planned: Option<&PlanStep>,
    changes: &[ChangeSummary],
    standing: impl Fn(&ChangeSummary) -> Option<MergeStanding>,
) -> Shown {
    let read = Some(read_lead(card, planned));
    let lead = pressed
        .lead
        .as_ref()
        .and_then(|saved| saved.over(&read))
        .flatten()
        .or(read)
        .expect("it has a lead");
    let read = read_reviewer(card);
    let reviewer = pressed
        .review
        .as_ref()
        .and_then(|saved| saved.over(&read))
        .unwrap_or(read);
    let kept = when_of(card, reviewer.is_some());
    let when = pressed
        .chosen
        .filter(|(_, was)| *was == kept)
        .map_or(kept, |(chosen, _)| chosen);
    let change = card.change.as_ref().map(|own| {
        changes
            .iter()
            .find(|change| change.url == own.url)
            .unwrap_or(own)
    });
    let stands = change.and_then(standing);
    let checks = checks_of(card, change);
    let changed = step(card, SmallChangeStepKey::Changed).filter(|step| step.done);
    let full = card.full_task.as_ref().or(card.review.as_ref());
    // A full task's review is its own task's, read before the merge and kept after it; else the review after the merge.
    let before_ship = card.review_after_merge == Some(false) && card.review_after.is_none();
    let before_step = step(card, SmallChangeStepKey::Review).filter(|_| before_ship);
    let before = card
        .review_before
        .as_ref()
        .filter(|_| full.is_some() || before_ship);
    let (review, findings, review_at) = if full.is_some() || before_ship {
        let state = match before {
            Some(before) => before.state.as_str(),
            None if !before_ship => "running",
            None => match before_step {
                Some(step) if step.done => "clear",
                Some(step) if step.what == "Reviewing before Ship" => "running",
                Some(step) if step.at.is_some() => "stopped",
                _ => "waiting",
            },
        };
        (
            state,
            before.map_or(0.0, |before| before.findings.get()),
            before.and_then(|before| before.at.clone()),
        )
    } else {
        match &card.review_after {
            Some(after) => (after.state.as_str(), after.findings.get(), after.at.clone()),
            None => ("waiting", 0.0, None),
        }
    };
    // A full task merges once its review comes back clear, as its own task's review holds it.
    let reviewed = when != When::Before
        || before.is_some_and(|before| before.state.as_str() == "clear")
        || before_step.is_some_and(|step| step.what == "Review skipped");
    let head = change.and_then(|change| change.head.clone());
    let ready = stands.is_none()
        && reviewed
        && head.is_some()
        && change.is_some_and(|change| change.state == ChangeSummaryState::Open)
        && matches!(checks.state, "passed" | "none");
    let accept = |bypass_queue| {
        let (change, head) = (change?, head.clone()?);
        Some(Accept {
            head,
            url: change.url.clone(),
            bypass_queue,
        })
    };
    let past_queue = change.is_some_and(|change| {
        change.can_bypass_queue == Some(true) && change.unpushed.get() == 0.0
    });
    let all = card
        .after_merge
        .as_ref()
        .is_some_and(|rule| rule.holds == AfterMergeRule::All);
    Shown {
        started: step(card, SmallChangeStepKey::Started)
            .and_then(|step| step.at.clone())
            .unwrap_or_default(),
        changed: changed.map(|step| {
            let what = step.what.strip_prefix("Changed ").unwrap_or(&step.what);
            (step.at.clone(), what.to_owned())
        }),
        checks,
        merge: match stands {
            Some(MergeStanding::Merging) => "merging",
            Some(MergeStanding::Queued) => "queued",
            Some(MergeStanding::Merged) => "merged",
            None if ready => "ready",
            None => "waiting",
        },
        merged_at: step(card, SmallChangeStepKey::Merged).and_then(|step| step.at.clone()),
        when,
        review,
        findings,
        review_at,
        explain: match (&reviewer, before_ship, when) {
            (None, true, _) => Explain::NoReviewer,
            (Some(_), true, _) => Explain::BeforeShip,
            (Some(_), false, When::Before) => Explain::FullTask,
            (None, false, _) | (_, false, When::None) => Explain::NoReview,
            (Some(_), false, When::After) => Explain::After { all },
        },
        lead,
        reviewer,
        merges: if ready { accept(false) } else { None },
        bypasses: if past_queue && (ready || stands == Some(MergeStanding::Queued)) {
            accept(true)
        } else {
            None
        },
        chooses: card.review_after_merge != Some(false)
            && stands != Some(MergeStanding::Merged)
            && full.is_none(),
        before_ship: before_ship.then(|| before_step.map(|step| step.what.clone())),
        found: match full {
            Some(full) => Some(Findings::Thread(full.thread_id.clone())),
            None => card
                .review_after
                .as_ref()
                .and_then(|after| after.item.clone())
                .map(Findings::Item),
        },
        lead_only: card.review_after_merge == Some(true) || card.review_after.is_some(),
    }
}

/// What the person pressed on a thread's small changes. Clones are the same.
#[derive(Clone)]
pub struct SmallChanges(Rc<Inner>);

struct Inner {
    workspace: Rc<Workspace>,
    scope: Scope,
    pressed: State<HashMap<String, Pressed>>,
    /// The team of one, being changed.
    team: RefCell<Option<String>>,
}

impl SmallChanges {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> SmallChanges {
        SmallChanges(Rc::new(Inner {
            workspace,
            scope: scope.clone(),
            pressed: State::new(HashMap::new(), scope),
            team: RefCell::default(),
        }))
    }

    pub fn pressed(&self, task_id: &str) -> Pressed {
        self.0
            .pressed
            .read(|pressed| pressed.get(task_id).cloned().unwrap_or_default())
    }

    /// Why its review couldn't be moved.
    pub fn error(&self, task_id: &str) -> Option<String> {
        self.pressed(task_id).error
    }

    /// Moves its review before the merge, after it, or takes it off, from the press.
    pub fn choose(&self, card: &SmallChangeItemContent, shown: &Shown, next: When) {
        if next == shown.when {
            return;
        }
        let task = card.task_id.clone();
        let was = when_of(card, shown.reviewer.is_some());
        let mut choice = 0;
        self.0.pressed.update(|pressed| {
            let one = pressed.entry(task.clone()).or_default();
            one.error = None;
            one.chosen = Some((next, was));
            one.choice += 1;
            choice = one.choice;
        });
        let ruled_out = card
            .after_merge
            .as_ref()
            .is_some_and(|rule| rule.project == AfterMergeRule::None);
        let calls = self.0.workspace.calls().clone();
        let (pressed, id) = (self.0.pressed.clone(), task.clone());
        self.0.scope.detach(async move {
            let sent: Result<(), Failed> = async {
                if next == When::Before {
                    let asked = command::<calls::MakeItAFullTask>(json!({ "taskId": task }))?;
                    calls
                        .call::<calls::MakeItAFullTask>(asked)
                        .await
                        .map(|_| ())
                } else {
                    let review = match next {
                        When::None => json!("none"),
                        _ if ruled_out => json!("review"),
                        _ => json!(null),
                    };
                    let asked = command::<calls::SetReviewAfterMerge>(
                        json!({ "taskId": task, "review": review }),
                    )?;
                    calls
                        .call::<calls::SetReviewAfterMerge>(asked)
                        .await
                        .map(|_| ())
                }
            }
            .await;
            if let Err(failed) = sent {
                pressed.update(|pressed| {
                    let one = pressed.entry(id).or_default();
                    if one.choice == choice {
                        one.chosen = None;
                    }
                    one.error = Some(failed.words());
                });
            }
        });
    }

    /// Its team, as the person saved it: shown at once, until it reads otherwise than it did.
    pub fn saved(
        &self,
        card: &SmallChangeItemContent,
        planned: Option<&PlanStep>,
        steps: &[PlanStep],
    ) {
        self.0.pressed.update(|pressed| {
            let one = pressed.entry(card.task_id.clone()).or_default();
            for step in steps {
                let step = step.clone();
                if step.key == PlanStepKey::Review {
                    let baseline = read_reviewer(card);
                    one.review = Some(Saved { step, baseline });
                } else {
                    let baseline = Some(read_lead(card, planned));
                    one.lead = Some(Saved { step, baseline });
                }
            }
        });
    }

    /// The task whose team is being changed from its card.
    pub fn changing(&self) -> Option<String> {
        self.0.team.borrow().clone()
    }

    pub fn change_team(&self, task_id: Option<&str>) {
        *self.0.team.borrow_mut() = task_id.map(str::to_owned);
    }
}
