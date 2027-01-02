//! A small change's card, drawn with the kit's (`small_change` reads it).

use std::rc::Rc;

use althar_contract::{BoardTask, PlanStep, PlanStepKey, SmallChangeItemContent};
use althar_kit::css::El;
use althar_kit::primitives::{Model, Problem, ProblemSize};
use althar_kit_thread::part::Held;
use althar_kit_thread::small_change::{
    SmallChange, SmallChangeChanged, SmallChangeChecks, SmallChangeMerge, SmallChangeProps,
    SmallChangeReview, SmallChangeReviewWhen, SmallChangeWords,
};
use althar_words::{Part, words};
use gpui_kit::{App, SharedString, Window};

use super::outputs::Accept;
use super::small_change::{Explain, Findings, Seat, Shown, SmallChanges, When};
use crate::shared::models::catalog::ModelInfo;
use crate::shared::models::model_names::ModelNames;
use crate::shared::thread::kit;
use crate::shared::thread::view::id_of;

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OnMerge = Rc<dyn Fn(Accept, &mut Window, &mut App)>;
type OnFind = Rc<dyn Fn(&Findings, &mut Window, &mut App)>;

/// What its card's presses do beyond itself.
#[derive(Clone)]
pub struct On {
    pub merge: OnMerge,
    pub find: OnFind,
    /// Opens its team, where the board has it to change.
    pub team: Option<Then>,
}

fn when(when: When) -> SmallChangeReviewWhen {
    match when {
        When::After => SmallChangeReviewWhen::After,
        When::Before => SmallChangeReviewWhen::Before,
        When::None => SmallChangeReviewWhen::None,
    }
}

/// What it does, in words with its models drawn in them; and the words alone.
fn explained(shown: &Shown, lead: ModelInfo, reviewer: Option<ModelInfo>) -> (El, String) {
    let text = &words().app.task.small_change.explain;
    let also = reviewer.unwrap_or_else(|| lead.clone());
    let parts: Vec<Part<ModelInfo>> = match shown.explain {
        Explain::NoReviewer => text.no_reviewer(lead),
        Explain::BeforeShip => text.before_ship(lead, also),
        Explain::FullTask => text.full_task(also),
        Explain::NoReview => text.no_review(lead),
        Explain::After { all } => text.after(lead, also, all),
    };
    let mut said = String::new();
    let drawn = parts
        .into_iter()
        .fold(El::new().tag("span"), |line, part| match part {
            Part::Words(words) => {
                said.push_str(&words);
                line.text(words.into_owned())
            }
            Part::Item(model) => {
                said.push_str(&model.name);
                let id = id_of("explained", &model.id);
                line.inline(Model::new(id, kit::model(&model)).short(true))
            }
        });
    (drawn, said)
}

/// Its card. `title` is its task's as it reads now.
pub fn small_change(
    card: &SmallChangeItemContent,
    title: &str,
    shown: Shown,
    names: &ModelNames,
    changes: &SmallChanges,
    busy: bool,
    on: &On,
) -> Held {
    let own = &words().app.task.small_change;
    let named = |seat: &Seat| names.model(Some(&seat.agent_id), seat.model.as_deref(), None);
    let (lead, reviewer) = (named(&shown.lead), shown.reviewer.as_ref().map(named));
    let team = {
        let text = &words().app.task.team;
        let effort = names.effort(
            Some(&shown.lead.agent_id),
            shown.lead.model.as_deref(),
            shown.lead.effort.as_deref(),
        );
        let leads = match effort {
            Some(effort) => format!("{} · {effort}", lead.name),
            None => lead.name.clone(),
        };
        let reviews = match &reviewer {
            Some(reviewer) => text.reviews(&reviewer.name),
            None => text.no_review.to_owned(),
        };
        text.team(&leads, Some(&reviews))
    };
    let said = |step: &Option<String>, else_: &'static str| {
        Some(SharedString::from(
            step.clone().unwrap_or_else(|| else_.to_owned()),
        ))
    };
    let (explain, words_alone) = explained(&shown, lead, reviewer);
    let props = SmallChangeProps {
        title: title.to_owned().into(),
        started: shown.started.clone().into(),
        changed: match &shown.changed {
            Some((at, words)) => SmallChangeChanged {
                at: at.clone().map(Into::into),
                words: Some(words.clone().into()),
            },
            None => SmallChangeChanged::default(),
        },
        checks: SmallChangeChecks {
            state: kit::named(shown.checks.state).unwrap_or_default(),
            passed: shown.checks.passed,
            total: shown.checks.total,
            failing: shown.checks.failing.clone().map(Into::into),
            at: shown.checks.at.clone().map(Into::into),
        },
        merge: SmallChangeMerge {
            state: kit::named(shown.merge).unwrap_or_default(),
            at: shown.merged_at.clone().map(Into::into),
        },
        review: SmallChangeReview {
            when: when(shown.when),
            state: kit::named(shown.review).unwrap_or_default(),
            findings: shown.findings,
            at: shown.review_at.clone().map(Into::into),
        },
        team: Some(team.into()),
        busy,
        text: match &shown.before_ship {
            Some(step) => SmallChangeWords {
                full_task: Some(own.full_task.into()),
                before_merge: said(step, own.before_merge),
                stopped: said(step, own.stopped),
                clear: Some(own.clear.into()),
                ..SmallChangeWords::default()
            },
            None => SmallChangeWords::default(),
        },
        ..SmallChangeProps::default()
    };
    let mut drawn =
        SmallChange::new(id_of("small-change", &card.task_id), props).explain(explain, words_alone);
    if let Some(open) = on.team.clone() {
        drawn = drawn.on_team(move |window, cx| open(window, cx));
    }
    if let Some(accept) = shown.merges.clone() {
        let merge = on.merge.clone();
        drawn = drawn.on_merge(move |window, cx| merge(accept.clone(), window, cx));
    }
    if let Some(accept) = shown.bypasses.clone() {
        let merge = on.merge.clone();
        drawn = drawn.on_bypass_queue(move |window, cx| merge(accept.clone(), window, cx));
    }
    if let Some(found) = shown.found.clone() {
        let (find, at) = (on.find.clone(), found.clone());
        drawn = drawn.on_findings(move |window, cx| find(&at, window, cx));
        if matches!(found, Findings::Thread(_)) {
            let find = on.find.clone();
            drawn = drawn.on_open_review(move |window, cx| find(&found, window, cx));
        }
    }
    if shown.chooses {
        let (changes, card) = (changes.clone(), card.clone());
        drawn = drawn.on_review(move |next, _, _| {
            let next = match next {
                SmallChangeReviewWhen::After => When::After,
                SmallChangeReviewWhen::Before => When::Before,
                SmallChangeReviewWhen::None => When::None,
            };
            changes.choose(&card, &shown, next);
        });
    }
    let mut held = El::new().element(drawn);
    if let Some(error) = changes.error(&card.task_id) {
        held = held.element(
            Problem::new(
                id_of("small-change-failed", &card.task_id),
                own.failed(&error),
            )
            .size(ProblemSize::Small),
        );
    }
    Held::El(held)
}

/// The step of its board's plan that leads it.
pub fn planned(task: Option<&BoardTask>) -> Option<&PlanStep> {
    task?
        .plan
        .as_ref()?
        .steps
        .iter()
        .find(|step| step.key == PlanStepKey::Implement)
}
