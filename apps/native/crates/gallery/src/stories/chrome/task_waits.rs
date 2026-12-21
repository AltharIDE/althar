//! `chrome/TaskWaits`: `<TaskWaits waitsFor waitedBy onStartNow? />` and `<TaskWaitedBy waitedBy />`.

use althar_kit_chrome::task_waits::{TaskWaitedBy, TaskWaits, WaitedByTask, WaitsForTask};
use gpui_kit::{AnyElement, App, IntoElement, Window};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/chrome/TaskWaits/TaskWaits.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "TaskWaits", task_waits);
    registry.component(MODULE, "TaskWaitedBy", task_waited_by);
}

/// The tasks it waits for, each with the handlers its props name.
pub fn waits_for(props: &Props) -> Vec<WaitsForTask> {
    props
        .list("waitsFor")
        .iter()
        .map(|one| {
            let mut task: WaitsForTask = one.de();
            task.on_open = press(one, "onOpen");
            task.on_reopen = press(one, "onReopen");
            task.on_stop_waiting = press(one, "onStopWaiting");
            task
        })
        .collect()
}

/// The tasks that wait for it, each with its handler.
pub fn waited_by(props: &Props) -> Vec<WaitedByTask> {
    props
        .list("waitedBy")
        .iter()
        .map(|one| {
            let mut task: WaitedByTask = one.de();
            task.on_open = press(one, "onOpen");
            task
        })
        .collect()
}

fn press(props: &Props, key: &str) -> Option<althar_kit_chrome::OnPress> {
    let on = props.handler(key)?;
    Some(std::rc::Rc::new(move |_, _| on.call(())))
}

fn task_waits(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut list = TaskWaits::new(props.id(), waits_for(props), waited_by(props));
    if let Some(on) = props.handler("onStartNow") {
        list = list.on_start_now(move |_, _| on.call(()));
    }
    list.into_any_element()
}

fn task_waited_by(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    TaskWaitedBy::new(props.id(), waited_by(props)).into_any_element()
}
