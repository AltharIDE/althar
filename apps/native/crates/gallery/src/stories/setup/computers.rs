//! `setup/Computers/Computers`' stories: their own `Held`, Computers as Settings holds it: what is opened out is its
//! own, kept as its `useState` does, and its other props are the story's; and the by-hand dialog.

use std::rc::Rc;

use althar_kit_setup::cloud::CloudUse;
use althar_kit_setup::computers::overview::{
    ComputerCalls, ComputerWorkers, ComputerWorkspace, Computers, ProjectPick,
};
use althar_kit_setup::computers::{by_hand::AddWorkerByHandDialog, worker_sheet::WorkerSignInView};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div, px};

use crate::tree::{Props, Registry};

const STORIES: &str = "src/setup/Computers/Computers.stories.tsx";
const MODULE: &str = "src/setup/Computers/Computers.tsx";

/// What checking a worker again does, given which.
type Check = Rc<dyn Fn(&str, &mut Window, &mut App)>;

pub fn register(registry: &mut Registry) {
    registry.local(STORIES, "Held", held);
    registry.local(STORIES, "CheckAgain", check_again);
    registry.component(MODULE, "AddWorkerByHandDialog", by_hand);
}

/// `Held(props)`: `<Computers {...props} opened={opened} onOpen={setOpened} />`, `opened` starting at `props.opened`.
fn held(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    draw(props, window, cx, None, None)
}

/// `Held`, given the workers it shows and what Check again does in place of the story's own.
fn draw(
    props: &Props,
    window: &mut Window,
    cx: &mut App,
    workers: Option<ComputerWorkers>,
    check: Option<Check>,
) -> AnyElement {
    let id = props.id();
    let opened = window.use_keyed_state((id.clone(), "opened"), cx, |_, _| {
        props.str("opened").map(str::to_string)
    });
    let handler = |name: &str| props.handler(name);
    let mut calls = ComputerCalls::default();
    {
        let opened = opened.clone();
        calls.on_open = Some(Rc::new(move |to, window, cx| {
            opened.update(cx, |opened, _| *opened = to.map(str::to_string));
            window.refresh();
        }));
    }
    if let Some(h) = handler("onAdd") {
        calls.on_add = Some(Rc::new(move |_, _| h.call(())));
    }
    if let Some(h) = handler("onCloud") {
        calls.on_cloud = Some(Rc::new(move |_, _| h.call(())));
    }
    if let Some(h) = handler("onRemove") {
        calls.on_remove = Some(Rc::new(move |id, _, _| h.call(id)));
    }
    if let Some(h) = handler("onTask") {
        calls.on_task = Some(Rc::new(move |id, _, _| h.call(id)));
    }
    if let Some(h) = handler("onAtOnce") {
        calls.on_at_once = Some(Rc::new(move |id, count, _, _| h.call((id, count))));
    }
    if let Some(h) = handler("onUpdate") {
        calls.on_update = Some(Rc::new(move |ids, _, _| h.call((ids,))));
    }
    if let Some(h) = handler("onCancelUpdate") {
        calls.on_cancel_update = Some(Rc::new(move |id, _, _| h.call(id)));
    }
    if let Some(h) = handler("onUpdateAnyway") {
        calls.on_update_anyway = Some(Rc::new(move |ids, _, _| h.call((ids,))));
    }
    if let Some(h) = handler("onProjects") {
        calls.on_projects = Some(Rc::new(move |id, ids, _, _| h.call((id, ids))));
    }
    if let Some(h) = handler("onSignIn") {
        calls.on_sign_in = Some(Rc::new(move |id, agent, _, _| h.call((id, agent))));
    }
    if let Some(h) = handler("onPaste") {
        calls.on_paste = Some(Rc::new(move |code, _, _| h.call(code)));
    }
    if let Some(h) = handler("onCheckSignIn") {
        calls.on_check_sign_in = Some(Rc::new(move |_, _| h.call(())));
    }
    if let Some(h) = handler("onCancelSignIn") {
        calls.on_cancel_sign_in = Some(Rc::new(move |_, _| h.call(())));
    }
    if let Some(h) = handler("onCheckWorker") {
        calls.on_check_worker = Some(Rc::new(move |id, _, _| h.call(id)));
    }
    if check.is_some() {
        calls.on_check_worker = check;
    }
    if let Some(h) = handler("onOpenLink") {
        calls.on_open_link = Some(Rc::new(move |url, _, _| h.call(url)));
    }
    if let Some(h) = handler("onReach") {
        calls.on_reach = Some(Rc::new(move |id, _, _| h.call(id)));
    }
    Computers::new(
        id,
        props
            .get::<ComputerWorkspace>("workspace")
            .unwrap_or_default(),
        workers.or_else(|| props.get::<ComputerWorkers>("workers")),
    )
    .cloud(props.get::<CloudUse>("cloud"))
    .opened(opened.read(cx).clone())
    .can_remove(props.get::<bool>("canRemove").unwrap_or(true))
    .newest(props.str("newest").map(str::to_string))
    .all_projects(
        props
            .get::<Vec<ProjectPick>>("allProjects")
            .unwrap_or_default(),
    )
    .signing_in(props.get::<WorkerSignInView>("signingIn"))
    .workspace_settings(props.node("workspaceSettings"))
    .slots(props.f32("slots").map(|slots| slots as usize))
    .calls(calls)
    .into_any_element()
}

/// `<AddWorkerByHandDialog workspace enabled standalone onClose />`.
fn by_hand(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let close = props.handler("onClose");
    let dialog = AddWorkerByHandDialog::new(
        props.id(),
        props.str("workspace").unwrap_or_default(),
        move |_, _| {
            if let Some(close) = &close {
                close.call(());
            }
        },
    )
    .enabled(props.bool("enabled"))
    .standalone(props.bool("standalone"));
    // The web's dialog is in a portal and draws nothing where the story is: its root is empty.
    div().size(px(0.)).child(dialog).into_any_element()
}

/// The worker `CheckAgain` starts from: its sandbox can't start (`BLOCKED`), reached over SSH.
fn blocked(phase: u8) -> ComputerWorkers {
    let command = "sudo sh -c 'printf \"%s\\n\" \"abi <abi/4.0>,\" \"include <tunables/global>\" \"profile althar-worker-bwrap /home/ubuntu/.local/share/althar-worker-program/bundle-*/**/bwrap flags=(unconfined) {\" \"  userns,\" \"  include if exists <local/althar-worker-bwrap>\" \"}\" > /etc/apparmor.d/althar-worker-bwrap && apparmor_parser -r /etc/apparmor.d/althar-worker-bwrap'";
    let mut worker = serde_json::json!({
        "id": "wrk_build_box", "name": "cloud-ubuntu", "kind": "Linux · x64 · 8 cores",
        "state": "unready", "tasks": [],
        "atOnce": {"count": 3, "own": false, "machine": {"count": 3, "memory": 16, "cores": 8}},
        "memoryFree": "12.4 GB", "diskFree": "74 GB",
        "agents": [
            {"id": "claude-code", "name": "Claude Code", "mark": "claude-code", "signedIn": true},
            {"id": "codex", "name": "Codex", "mark": "codex", "signedIn": false},
        ],
        "projects": ["kestrel"], "managed": true, "reachable": true, "projectIds": ["proj_kestrel"],
        "unready": {
            "title": "Its agents’ sandbox can’t start.",
            "body": "This Linux lets only programs it names make the namespaces it needs. Have its administrator run this once there:",
            "command": command,
        },
    });
    match phase {
        1 => worker["unready"]["checking"] = true.into(),
        2 => {
            worker["state"] = "free".into();
            worker.as_object_mut().map(|one| one.remove("unready"));
        }
        _ => {}
    }
    ComputerWorkers {
        enabled: true,
        list: vec![serde_json::from_value(worker).expect("the blocked worker")],
    }
}

/// `CheckAgain(props)`: a worker whose Check again says so at once, and whose problem goes 400 ms after.
fn check_again(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let phase = window.use_keyed_state((id.clone(), "phase"), cx, |_, _| 0u8);
    let task = window.use_keyed_state((id, "timer"), cx, |_, _| None::<gpui_kit::Task<()>>);
    let heard = props.handler("onCheckWorker");
    let check: Check = {
        let phase = phase.clone();
        Rc::new(move |worker, window, cx| {
            if let Some(heard) = &heard {
                heard.call(worker);
            }
            phase.update(cx, |phase, _| *phase = 1);
            let kept = phase.downgrade();
            let wait = window.spawn(cx, async move |cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(400))
                    .await;
                if let Some(phase) = kept.upgrade() {
                    let _ = cx.update(|window, cx| {
                        phase.update(cx, |phase, _| *phase = 2);
                        window.refresh();
                    });
                }
            });
            task.update(cx, |task, _| *task = Some(wait));
            window.refresh();
        })
    };
    let now = *phase.read(cx);
    draw(props, window, cx, Some(blocked(now)), Some(check))
}
