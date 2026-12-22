//! `chrome/TaskParts`: `<TaskParts parts kinds? />`, `<WorktreeBody …/>` and `<PartLines lines log? />`.

use std::rc::Rc;

use althar_kit::primitives::MergeStanding;
use althar_kit_chrome::{
    OnPress,
    task_parts::{
        PartAct, PartAction, PartKind, PartLine, TaskPartModel, TaskParts, WorktreeBody,
        WorktreeBodyProps, part_lines,
    },
};
use gpui_kit::{AnyElement, App, IntoElement, Task, Window, div};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/chrome/TaskParts/TaskParts.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "TaskParts", task_parts);
    registry.component(MODULE, "PartLines", lines);
    registry.component(
        "src/chrome/TaskParts/WorktreeBody.tsx",
        "WorktreeBody",
        worktree_body,
    );
}

fn press(props: &Props, key: &str) -> Option<OnPress> {
    let on = props.handler(key)?;
    Some(Rc::new(move |_, _| on.call(())))
}

/// Where a merge stands, where the props say so: `Some(None)` for a `null`, which is a merge not yet pressed.
fn standing(props: &Props) -> Option<Option<MergeStanding>> {
    props
        .raw("standing")
        .map(|_| props.get::<MergeStanding>("standing"))
}

fn task_parts(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let parts = props
        .list("parts")
        .iter()
        .map(|one| {
            let mut part: TaskPartModel = one.de();
            if let Some(act) = one.at("act") {
                let mut model: PartAct = act.de();
                model.on_click = press(&act, "onClick");
                model.on_leave = press(&act, "onLeave");
                model.standing = standing(&act);
                part.act = Some(model);
            }
            part.body = one.node("body");
            part.actions = one
                .list("actions")
                .iter()
                .map(|action| {
                    let mut model: PartAction = action.de();
                    model.on_click = press(action, "onClick");
                    model.on_bypass_queue = press(action, "onBypassQueue");
                    model.standing = standing(action);
                    model
                })
                .collect();
            part
        })
        .collect();
    let kinds = props
        .list("kinds")
        .iter()
        .map(|one| {
            let mut kind: PartKind = one.de();
            if one.function("form").is_some() {
                kind.form = Some(Rc::new(|_| div().into_any_element()));
            }
            kind
        })
        .collect();
    TaskParts::new(props.id(), parts, kinds).into_any_element()
}

fn lines(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let lines: Vec<PartLine> = props.get("lines").unwrap_or_default();
    part_lines(props.id(), lines, props.bool("log")).into_any_element()
}

fn worktree_body(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut body = WorktreeBody::new(props.id(), props.de::<WorktreeBodyProps>());
    if let Some(on) = props.handler("onToward") {
        // The story's own function answers: a mock (`fn(async () => null)`) takes it; the long-target story's
        // refuses any branch, `${branch} isn’t a branch of althar.`.
        body = body.on_toward(move |branch, _, _| {
            on.call([branch]);
            Task::ready(
                (!on.is_mock()).then(|| format!("{branch} isn’t a branch of althar.").into()),
            )
        });
    }
    body.into_any_element()
}
