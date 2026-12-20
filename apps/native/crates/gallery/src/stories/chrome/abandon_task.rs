//! `chrome/AbandonTask`: `<AbandonTask worktree branch changes? abandoned? merged? held? busy? error? final?
//! onAbandon onClose>`.

use althar_kit_chrome::abandon_task::{AbandonTask, AbandonTaskProps};
use gpui_kit::{AnyElement, App, IntoElement, Window};
use serde_json::json;

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.component(
        "src/chrome/AbandonTask/AbandonTask.tsx",
        "AbandonTask",
        abandon_task,
    );
}

fn abandon_task(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut sheet = AbandonTask::new(props.id(), props.de::<AbandonTaskProps>());
    if let Some(held) = props.at("held") {
        let commits = held.f32("commits").unwrap_or(0.) as u32;
        let ship = held.handler("onShip");
        sheet = sheet.held(commits, move |_, _| {
            if let Some(ship) = &ship {
                ship.call(());
            }
        });
    }
    if let Some(on) = props.handler("onAbandon") {
        sheet = sheet.on_abandon(move |choices, _, _| {
            on.call([json!({ "close": choices.close, "deleteBranch": choices.delete_branch })]);
        });
    }
    if let Some(on) = props.handler("onClose") {
        sheet = sheet.on_close(move |_, _| on.call(()));
    }
    sheet.into_any_element()
}
