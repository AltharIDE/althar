//! `coordinator/TeamDialog`: the stories' own `Team`, a consumer's wiring of it with the composer's model picker, drawn
//! by hand from the stories' arguments (the export records none of its render).

use althar_kit::foundations::vocabulary::TaskEnd;
use althar_kit_composer::model_pick::{ModelPick, ModelPickProps, ModelPickVariant, Opens};
use althar_kit_coordinator::{TeamBusy, TeamDialog, TeamDialogStep};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement as _, SharedString, Styled as _, Window,
    div,
};

use crate::{
    stories::composer::model_pick::{DEFAULT_PINS, effort_for, models},
    tree::{Props, Registry},
};

const AT_WORK: &str = "From its next turn.";
const WHY_LEAD: &str =
    "Knows the merge code from #419, and this is mostly reading what changed on main.";
const TASK: &str = "Bring a PR’s branch up to date with main";
const OPUS: &str = "claude-opus-5";
const CODEX: &str = "gpt-5.2-codex";

/// What a task that has begun says, as the stories give it.
#[derive(Clone, Copy, Default)]
struct AtWork {
    review: Option<&'static str>,
    done: Option<&'static str>,
    skipped: bool,
    settled: Option<&'static str>,
    error: Option<&'static str>,
}

#[derive(Clone, Copy)]
struct Team {
    held: bool,
    ends: bool,
    at_work: Option<AtWork>,
    starting: bool,
}

const HELD: Team = Team {
    held: true,
    ends: true,
    at_work: None,
    starting: false,
};

macro_rules! team_stories {
    ($(($name:ident, $id:literal, $team:expr)),+ $(,)?) => {
        $(fn $name(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
            team($team, props, window, cx)
        })+

        pub fn register(registry: &mut Registry) {
            $(registry.story($id, $name);)+
        }
    };
}

fn working(at: AtWork) -> Team {
    Team {
        held: false,
        ends: true,
        at_work: Some(at),
        starting: false,
    }
}

team_stories!(
    (held, "coordinator-teamdialog--held", HELD),
    (no_review, "coordinator-teamdialog--no-review", HELD),
    (
        before_review,
        "coordinator-teamdialog--at-work-before-review",
        working(AtWork::default())
    ),
    (
        in_round,
        "coordinator-teamdialog--at-work-in-a-review-round",
        working(AtWork {
            review: Some("From the next round."),
            ..AtWork::default()
        })
    ),
    (
        review_done,
        "coordinator-teamdialog--review-done",
        working(AtWork {
            done: Some("The review is done, so the reviewer stays."),
            ..AtWork::default()
        })
    ),
    (
        to_add_back,
        "coordinator-teamdialog--skipped-review-to-add-back",
        working(AtWork {
            skipped: true,
            ..AtWork::default()
        })
    ),
    (
        added_back,
        "coordinator-teamdialog--skipped-review-added-back",
        working(AtWork {
            skipped: true,
            review: Some("Its review starts now, on the change as it stands."),
            ..AtWork::default()
        })
    ),
    (
        merged,
        "coordinator-teamdialog--merged",
        working(AtWork {
            settled: Some("It’s merged, so its team stays."),
            ..AtWork::default()
        })
    ),
    (
        save_failed,
        "coordinator-teamdialog--save-failed",
        working(AtWork {
            error: Some("Couldn’t save the team: the runtime didn’t answer."),
            ..AtWork::default()
        })
    ),
    (
        waiting,
        "coordinator-teamdialog--waiting",
        Team {
            held: false,
            ..HELD
        }
    ),
    (
        starting,
        "coordinator-teamdialog--starting",
        Team {
            starting: true,
            ..HELD
        }
    ),
    (
        on_its_branch,
        "coordinator-teamdialog--on-its-branch",
        Team {
            ends: false,
            ..HELD
        }
    ),
);

#[derive(Clone, Default)]
struct Kept {
    lead: SharedString,
    review: Option<SharedString>,
    lead_effort: Option<SharedString>,
    review_effort: Option<SharedString>,
    end: Option<TaskEnd>,
}

/// The consumer's picker for a step: the composer's own, bordered.
fn pick(
    id: ElementId,
    owner: &'static str,
    model: SharedString,
    effort: Option<SharedString>,
    on_change: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    on_remove: Option<Box<dyn Fn(&mut Window, &mut App)>>,
) -> AnyElement {
    let list = models();
    let find = |id: &str| {
        list.iter()
            .find(|x| x.id.as_ref() == id)
            .cloned()
            .unwrap_or_default()
    };
    let current = find(&model);
    let default = effort_for(&current, &Default::default());
    let props = ModelPickProps {
        pinned: DEFAULT_PINS.iter().map(|id| find(id)).collect(),
        effort: effort.or(default.clone()),
        default_effort: default,
        owner: owner.into(),
        variant: ModelPickVariant::Field,
        placement: Opens::Below,
        model: current,
        ..ModelPickProps::default()
    };
    let mut pick = ModelPick::new(id, props).on_change(on_change);
    if let Some(remove) = on_remove {
        pick = pick.on_remove(move |window, cx| remove(window, cx));
    }
    pick.into_any_element()
}

fn team(story: Team, props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let at = story.at_work;
    let skipped = at.is_some_and(|at| at.skipped);
    let kept = window.use_keyed_state((props.id(), "team"), cx, |_, _| Kept {
        lead: if story.starting { CODEX } else { OPUS }.into(),
        review: (!skipped).then(|| if story.starting { OPUS } else { CODEX }.into()),
        end: Some(TaskEnd::DraftPr),
        ..Kept::default()
    });
    let now = kept.read(cx).clone();
    let named = |what: &'static str| -> ElementId { (props.id(), what).into() };
    let change_lead = kept.clone();
    let lead = TeamDialogStep {
        id: "implement".into(),
        label: "Implement".into(),
        picker: Some(pick(
            named("lead"),
            "Lead",
            now.lead.clone(),
            now.lead_effort.clone(),
            move |id, window, cx| {
                change_lead.update(cx, |kept, _| kept.lead = id);
                window.refresh();
            },
            None,
        )),
        why: (!story.starting).then(|| if at.is_some() { AT_WORK } else { WHY_LEAD }.into()),
        skipped: false,
        on_add: None,
        locked: None,
    };
    let (change_review, remove, add) = (kept.clone(), kept.clone(), kept.clone());
    let review = TeamDialogStep {
        id: "review".into(),
        label: "Review".into(),
        picker: now.review.clone().map(|model| {
            pick(
                named("review"),
                "Review",
                model,
                now.review_effort.clone(),
                move |id, window, cx| {
                    change_review.update(cx, |kept, _| kept.review = Some(id));
                    window.refresh();
                },
                (!story.starting).then(|| {
                    Box::new(move |window: &mut Window, cx: &mut App| {
                        remove.update(cx, |kept, _| kept.review = None);
                        window.refresh();
                    }) as Box<dyn Fn(&mut Window, &mut App)>
                }),
            )
        }),
        why: at.and_then(|at| at.done.or(at.review)).map(Into::into),
        skipped: now.review.is_none(),
        on_add: Some(std::rc::Rc::new(
            move |window: &mut Window, cx: &mut App| {
                add.update(cx, |kept, _| kept.review = Some(CODEX.into()));
                window.refresh();
            },
        )),
        locked: at.and_then(|at| at.done).map(|_| "GPT-6.1 Terra".into()),
    };
    let start = props.handler("onStart");
    let save = props.handler("onSave");
    let mut dialog = TeamDialog::new(props.id(), TASK, vec![lead, review], |_, _| {});
    if story.ends && at.is_none() && !story.starting {
        let end = kept.clone();
        dialog = dialog.end(
            now.end.unwrap_or(TaskEnd::DraftPr),
            move |next, window, cx| {
                end.update(cx, |kept, _| kept.end = Some(next));
                window.refresh();
            },
        );
    }
    if at.and_then(|at| at.settled).is_none() {
        dialog = dialog.on_save(move |_, _| {
            if let Some(on) = &save {
                on.call(());
            }
        });
    }
    if story.held && at.is_none() {
        dialog = dialog.on_start(move |_, _| {
            if let Some(on) = &start {
                on.call(());
            }
        });
    }
    // Nothing of its own in the story's frame, as the web's render is only the dialog, which floats.
    let shown = dialog
        .settled(at.and_then(|at| at.settled).map(Into::into))
        .error(at.and_then(|at| at.error).map(Into::into))
        .busy(story.starting.then_some(TeamBusy::Start));
    div().flex().w_0().child(shown).into_any_element()
}
