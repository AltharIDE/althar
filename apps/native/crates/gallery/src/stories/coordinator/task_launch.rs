//! `coordinator/TaskLaunch`, wired as the stories' own harnesses wire it (`Launch`, `Placed`, `Toward`): the plan, its
//! seats' efforts, where it works and the branch it goes to are kept here, and each row's picker is the composer's.

use std::collections::HashMap;

use althar_kit::{foundations::vocabulary::WorksIn, observe::Observe as _, primitives::ModelInfo};
use althar_kit_composer::model_pick::{ModelPick, ModelPickProps, ModelPickVariant, Opens};
use althar_kit_coordinator::{BlockerActs, LaunchPick, LaunchStep, TaskLaunch, TaskLaunchProps};
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};

use crate::{
    stories::composer::model_pick::{DEFAULT_PINS, effort_for, models},
    tree::{Props, Registry},
};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/coordinator/TaskLaunch/TaskLaunch.tsx",
        "TaskLaunch",
        task_launch,
    );
}

#[derive(Clone, Default)]
struct Kept {
    steps: Option<Vec<LaunchStep>>,
    efforts: HashMap<SharedString, SharedString>,
    works_in: Option<WorksIn>,
    toward: Option<SharedString>,
    preset: Option<SharedString>,
    runs_on: Option<SharedString>,
    /// How much later the harness read `Date.now()` as it rendered the choice.
    later: i64,
    held: Option<bool>,
}

fn task_launch(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let kept = window.use_keyed_state((props.id(), "launch-story"), cx, |_, _| Kept::default());
    let now = kept.read(cx).clone();
    let mut data = props.de::<TaskLaunchProps>();
    if let Some(steps) = now.steps.clone() {
        data.steps = steps;
    }
    if now.works_in.is_some() {
        data.works_in = now.works_in;
    }
    if now.toward.is_some() {
        data.toward = now.toward.clone();
    }
    if now.preset.is_some() {
        data.preset = now.preset.clone();
    }
    if let (Some(value), Some(runs_on)) = (&now.runs_on, &mut data.runs_on) {
        data.starts_at = data.starts_at.map(|at| at + now.later);
        runs_on.value = value.clone();
        // `WorkerTaken`: back on this Mac, there is nothing wrong and it can start.
        if value.as_ref() == "workspace" {
            runs_on.problem = None;
            data.start_disabled = false;
        }
    }
    // `HeldWhileQueued`: held, it no longer says it is queued.
    if let Some(held) = now.held {
        data.held = Some(held);
        if held {
            data.queued = None;
        }
    }
    let steps = data.steps.clone();
    let waits_for = data.waits_for.clone();
    let (picking, efforts) = (kept.clone(), now.efforts.clone());
    // `PresetOffer`'s stories give each row a bare button for its picker.
    let bare = props.story().starts_with("coordinator-presetoffer--");
    let picker = move |pick: LaunchPick, window: &mut Window, cx: &mut App| {
        if bare {
            return bare_button(pick.owner);
        }
        seat(pick, &steps, &efforts, picking.clone(), window, cx)
    };
    let mut launch = TaskLaunch::new(props.id(), data, picker);
    if let Some(on) = props.handler("onStart") {
        launch = launch.on_start(move |_, _, _, _| on.call(()));
    }
    if let Some(on) = props.handler("onHeldChange") {
        let held = kept.clone();
        launch = launch.on_held_change(move |next, window, cx| {
            on.call(next);
            held.update(cx, |kept, _| kept.held = Some(next));
            window.refresh();
        });
    }
    let planned = kept.clone();
    launch = launch.on_steps_change(move |next, window, cx| {
        planned.update(cx, |kept, _| kept.steps = Some(next));
        window.refresh();
    });
    if props.handler("onWorksInChange").is_some() {
        let worked = kept.clone();
        launch = launch.on_works_in_change(move |next, window, cx| {
            worked.update(cx, |kept, _| kept.works_in = Some(next));
            window.refresh();
        });
    }
    if props.handler("onTowardChange").is_some() {
        let toward = kept.clone();
        launch = launch.on_toward_change(move |next, window, cx| {
            toward.update(cx, |kept, _| kept.toward = Some(next));
            window.refresh();
        });
    }
    if props.handler("onCreateBranch").is_some() {
        let created = kept.clone();
        launch = launch.on_create_branch(move |next, window, cx| {
            created.update(cx, |kept, _| kept.toward = Some(next));
            window.refresh();
        });
    }
    if props.handler("onPresetChange").is_some() {
        let preset = kept.clone();
        launch = launch.on_preset_change(move |next, window, cx| {
            preset.update(cx, |kept, _| kept.preset = Some(next));
            window.refresh();
        });
    }
    if let Some(runs_on) = props.at("runsOn")
        && runs_on.handler("onChange").is_some()
    {
        let placed = kept.clone();
        launch = launch.on_runs_on_change(move |next, window, cx| {
            placed.update(cx, |kept, _| {
                kept.runs_on = Some(next);
                // It is a moment after the card's clock last did, but on the motion clock, which stands still meanwhile.
                kept.later = i64::from(althar_kit::foundations::loops::held());
            });
            window.refresh();
        });
    }
    if let Some(on) = props.handler("onPlan") {
        launch = launch.on_plan(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onDiscard") {
        launch = launch.on_discard(move |_, _| on.call(()));
    }
    for (blocker, said) in waits_for.iter().zip(props.list("waitsFor")) {
        let mut acts = BlockerActs::default();
        if let Some(on) = said.handler("onOpen") {
            acts.on_open = Some(std::rc::Rc::new(move |_: &mut Window, _: &mut App| {
                on.call(())
            }));
        }
        if let Some(on) = said.handler("onReopen") {
            acts.on_reopen = Some(std::rc::Rc::new(move |_: &mut Window, _: &mut App| {
                on.call(())
            }));
        }
        if let Some(on) = said.handler("onStopWaiting") {
            acts.on_stop_waiting = Some(std::rc::Rc::new(move |_: &mut Window, _: &mut App| {
                on.call(())
            }));
        }
        launch = launch.blocker(blocker.id.clone(), acts);
    }
    if let Some(note) = props.node("footNote") {
        launch = launch.foot_note(note);
    }
    launch.into_any_element()
}

/// `<button type="button" aria-label={owner} />`, as Chromium sizes an empty one.
fn bare_button(name: SharedString) -> AnyElement {
    div()
        .id(name.clone())
        .role(Role::Button)
        .aria_label(name)
        .size_full()
        .observe()
        .into_any_element()
}

/// One seat's picker, as the stories' `usePicker` draws it.
fn seat(
    pick: LaunchPick,
    steps: &[LaunchStep],
    efforts: &HashMap<SharedString, SharedString>,
    kept: gpui_kit::Entity<Kept>,
    _: &mut Window,
    _: &mut App,
) -> AnyElement {
    let LaunchPick {
        step,
        agent,
        k,
        owner,
        skip,
        on_open_change,
    } = pick;
    let list = models();
    let find = |id: &str| {
        list.iter()
            .find(|x| x.id.as_ref() == id)
            .cloned()
            .unwrap_or_default()
    };
    let key: SharedString = format!("{}:{k}", step.id).into();
    let alone = step.agents.len() == 1;
    let by_default = step
        .default_effort
        .clone()
        .filter(|_| alone)
        .or_else(|| effort_for(&agent, &Default::default()));
    let effort = efforts
        .get(&key)
        .cloned()
        .or_else(|| step.effort.clone().filter(|_| alone))
        .or_else(|| by_default.clone());
    let mut said = ModelPickProps {
        pinned: DEFAULT_PINS.iter().map(|id| find(id)).collect(),
        effort,
        default_effort: by_default,
        owner: owner.clone(),
        variant: ModelPickVariant::Field,
        placement: Opens::Below,
        model: agent,
        ..ModelPickProps::default()
    };
    if step.agents.len() == 1
        && let Some((label, _)) = &skip
    {
        said.text.remove = Some(label.clone());
    }
    let steps = steps.to_vec();
    let (changed, id, find_in) = (kept.clone(), step.id.clone(), list.clone());
    let changed_steps = steps.clone();
    let changed_key = key.clone();
    let mut element = ModelPick::new((id.clone().into(), format!("pick-{k}")), said).on_change(
        move |next, window, cx| {
            let model: ModelInfo = find_in
                .iter()
                .find(|x| x.id == next)
                .cloned()
                .unwrap_or_default();
            let default = effort_for(&model, &Default::default());
            changed.update(cx, |kept, _| {
                kept.efforts.remove(&changed_key);
                let steps = changed_steps
                    .iter()
                    .cloned()
                    .map(|mut one| {
                        if one.id == id {
                            if let Some(agent) = one.agents.get_mut(k) {
                                *agent = model.clone();
                            }
                            if alone {
                                one.effort = None;
                                one.default_effort = default.clone();
                            }
                        }
                        one
                    })
                    .collect();
                kept.steps = Some(steps);
            });
            window.refresh();
        },
    );
    let (leveled, id, level_steps, level_key) = (kept.clone(), step.id.clone(), steps.clone(), key);
    element = element.on_effort(move |level, window, cx| {
        leveled.update(cx, |kept, _| {
            kept.efforts.insert(level_key.clone(), level.clone());
            if alone {
                let steps = level_steps
                    .iter()
                    .cloned()
                    .map(|mut one| {
                        if one.id == id {
                            one.effort = Some(level.clone());
                        }
                        one
                    })
                    .collect();
                kept.steps = Some(steps);
            }
        });
        window.refresh();
    });
    element = element.on_open_change(move |open, window, cx| on_open_change(open, window, cx));
    // A step with several agents can go down to one; one that can be skipped is skipped from here.
    if step.agents.len() > 1 {
        let (removed, id, remove_steps) = (kept, step.id.clone(), steps);
        element = element.on_remove(move |window, cx| {
            removed.update(cx, |kept, _| {
                let steps = remove_steps
                    .iter()
                    .cloned()
                    .map(|mut one| {
                        if one.id == id && k < one.agents.len() {
                            one.agents.remove(k);
                        }
                        one
                    })
                    .collect();
                kept.steps = Some(steps);
            });
            window.refresh();
        });
    } else if let Some((_, skip)) = skip {
        element = element.on_remove(move |window, cx| skip(window, cx));
    }
    element.into_any_element()
}
