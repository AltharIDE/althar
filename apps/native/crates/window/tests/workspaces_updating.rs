//! An older workspace's update as its window offers it (`useWorkspaceUpdating`, `workspaceBehind.test.tsx`): only where a
//! release would help, run from here where the window can, its data asked about first, and what stopped it.
#![cfg(feature = "views")]

mod support;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use althar_client::elsewhere::model::{
    HostReleaseNews, RemoteWorkspace, UpdateChange, WorkspaceUpdateCheck, WorkspaceUpdated,
};
use althar_kit_screens::update_workspace::{
    WorkspaceInstalled, WorkspaceRelease, WorkspaceUpdateRun, WorkspaceUpdateStep,
};
use althar_window::features::workspaces::updating::{
    LAST_WITHOUT_HOME_SETTINGS, UpdateHost, WorkspaceUpdating, update_of,
};
use futures_lite::future::{BoxedLocal, FutureExt};
use serde_json::{Value, json};

use support::{Opened, opened};

const SINCE: &str = LAST_WITHOUT_HOME_SETTINGS;

fn saved(reach: Value) -> RemoteWorkspace {
    let mut said = json!({ "id": "remote_1", "name": "studio", "workspaceId": "home_1" });
    said.as_object_mut()
        .unwrap()
        .extend(reach.as_object().unwrap().clone());
    serde_json::from_value(said).unwrap()
}

type Updated = Result<WorkspaceUpdated, String>;

struct Studio {
    workspace: RemoteWorkspace,
    connected: Cell<bool>,
    busy: Cell<u32>,
    newest: RefCell<Result<&'static str, String>>,
    change: UpdateChange,
    asked: RefCell<Vec<String>>,
    comes: RefCell<VecDeque<async_channel::Receiver<Updated>>>,
}

impl Studio {
    fn new(reach: Value, newest: &'static str) -> Studio {
        Studio {
            workspace: saved(reach),
            connected: Cell::new(true),
            busy: Cell::new(0),
            newest: RefCell::new(Ok(newest)),
            change: UpdateChange::None,
            asked: RefCell::default(),
            comes: RefCell::default(),
        }
    }

    fn note(&self, asked: impl Into<String>) {
        self.asked.borrow_mut().push(asked.into());
    }

    /// What the next update comes to, once the test says.
    fn next(&self) -> async_channel::Sender<Updated> {
        let (say, said) = async_channel::bounded(1);
        self.comes.borrow_mut().push_back(said);
        say
    }
}

fn check() -> WorkspaceUpdateCheck {
    WorkspaceUpdateCheck {
        from: "0.2.0".into(),
        to: "0.4.0".into(),
        change: UpdateChange::Data,
    }
}

impl UpdateHost for Studio {
    fn workspace(&self) -> Option<RemoteWorkspace> {
        Some(self.workspace.clone())
    }

    fn connected(&self) -> bool {
        self.connected.get()
    }

    fn busy(&self) -> u32 {
        self.busy.get()
    }

    fn release(&self, fresh: bool) -> BoxedLocal<Result<HostReleaseNews, String>> {
        self.note(format!("release {fresh}"));
        let newest = self.newest.borrow().clone().map(|newest| HostReleaseNews {
            newest: Some(newest.to_owned()),
        });
        async move { newest }.boxed_local()
    }

    fn check(&self) -> BoxedLocal<Result<WorkspaceUpdateCheck, String>> {
        self.note("check");
        let change = self.change;
        async move { Ok(WorkspaceUpdateCheck { change, ..check() }) }.boxed_local()
    }

    fn update(&self, accept: Option<String>) -> BoxedLocal<Updated> {
        self.note(format!("update {accept:?}"));
        let comes = self
            .comes
            .borrow_mut()
            .pop_front()
            .expect("an update the test expects");
        async move { comes.recv().await.expect("the test says") }.boxed_local()
    }

    fn reconnect(&self) {
        self.note("reconnect");
    }
}

fn shown(opened: &Opened, studio: &Rc<Studio>) -> WorkspaceUpdating {
    let model = WorkspaceUpdating::new(studio.clone(), &opened.scope);
    model.look();
    model
}

fn ssh() -> Value {
    json!({ "ssh": { "target": "althar@studio" } })
}

#[test]
fn says_the_command_by_how_the_workspace_was_installed() {
    let of = |reach| update_of(Some(&saved(reach)));
    let usual = r#"sh "${XDG_DATA_HOME:-$HOME/.local/share}/althar-host-program/launcher" update --apply --wait"#;
    assert_eq!(of(ssh()), (usual.to_owned(), WorkspaceInstalled::Known));
    let own = json!({ "ssh": { "target": "studio", "launcher": "/srv/it's/launcher", "profile": "two" } });
    assert_eq!(
        of(own),
        (
            r"sh '/srv/it'\''s/launcher' update --apply --wait --profile 'two'".to_owned(),
            WorkspaceInstalled::Custom
        )
    );
    assert_eq!(update_of(None).1, WorkspaceInstalled::Unknown);
}

#[test]
fn offers_it_only_once_a_release_past_what_it_lacks_is_out() {
    let opened = opened();
    let studio = Rc::new(Studio::new(ssh(), "0.2.1"));
    let model = shown(&opened, &studio);
    assert_eq!(model.offer(SINCE).release, Some(WorkspaceRelease::Checking));
    opened.runtime.run();
    assert_eq!(
        model.offer(SINCE).release,
        Some(WorkspaceRelease::Unreleased)
    );

    // Check again looks anew, and says so as it does.
    *studio.newest.borrow_mut() = Ok("0.3.0");
    model.check_again(SINCE);
    assert_eq!(model.offer(SINCE).release, Some(WorkspaceRelease::Checking));
    opened.runtime.run();
    let offer = model.offer(SINCE);
    assert_eq!(offer.release, None);
    assert_eq!(
        offer.run,
        Some(WorkspaceUpdateRun::Idle {
            busy: 0,
            moves: false
        })
    );
    model.look();
    opened.runtime.run();
    assert_eq!(
        *studio.asked.borrow(),
        ["release false", "check", "release true"]
    );
}

#[test]
fn leaves_a_workspace_of_its_own_launcher_its_command_and_asks_nothing() {
    let opened = opened();
    let own = json!({ "ssh": { "target": "studio", "launcher": "/srv/launcher" } });
    let studio = Rc::new(Studio::new(own, "0.4.0"));
    let model = shown(&opened, &studio);
    opened.runtime.run();
    let offer = model.offer(SINCE);
    assert_eq!((offer.run, offer.release), (None, None));
    model.check_again(SINCE);
    assert_eq!(*studio.asked.borrow(), ["reconnect"]);
}

#[test]
fn runs_it_from_here_and_reconnects_onto_the_new_release() {
    let opened = opened();
    let studio = Rc::new(Studio::new(ssh(), "0.4.0"));
    studio.busy.set(2);
    let model = shown(&opened, &studio);
    opened.runtime.run();
    let idle = WorkspaceUpdateRun::Idle {
        busy: 2,
        moves: false,
    };
    assert_eq!(model.offer(SINCE).run, Some(idle));

    let stops = studio.next();
    model.update();
    let at = |step| Some(WorkspaceUpdateRun::Running(step));
    assert_eq!(
        model.offer(SINCE).run,
        at(WorkspaceUpdateStep::Getting),
        "at once"
    );
    model.update();
    opened.runtime.run();
    studio.connected.set(false);
    assert_eq!(model.offer(SINCE).run, at(WorkspaceUpdateStep::Restarting));
    stops
        .try_send(Err("There’s no room left on it.".into()))
        .unwrap();
    opened.runtime.run();
    let failed = WorkspaceUpdateRun::Failed {
        problem: "There’s no room left on it.".into(),
        offline: true,
    };
    assert_eq!(model.offer(SINCE).run, Some(failed));

    let goes = studio.next();
    model.update();
    opened.runtime.run();
    goes.try_send(Ok(WorkspaceUpdated::Applied { version: None }))
        .unwrap();
    opened.runtime.run();
    assert_eq!(
        model.offer(SINCE).run,
        at(WorkspaceUpdateStep::Reconnecting)
    );
    assert_eq!(
        studio.asked.borrow()[2..],
        ["update None", "update None", "reconnect"].map(str::to_owned),
        "one at a time, and the window follows it"
    );
}

#[test]
fn asks_first_where_it_moves_the_workspaces_data_and_goes_for_that_release_only() {
    let opened = opened();
    let studio = Rc::new(Studio {
        change: UpdateChange::Data,
        ..Studio::new(ssh(), "0.4.0")
    });
    let model = shown(&opened, &studio);
    opened.runtime.run();
    model.update();
    let confirm = WorkspaceUpdateRun::Confirm {
        from: "0.2.0".into(),
        to: "0.4.0".into(),
        busy: 0,
    };
    assert_eq!(
        model.offer(SINCE).run,
        Some(confirm.clone()),
        "before anything runs"
    );
    model.cancel();
    assert_eq!(
        model.offer(SINCE).run,
        Some(WorkspaceUpdateRun::Idle {
            busy: 0,
            moves: true
        })
    );
    model.update();
    let _going = studio.next();
    model.update();
    opened.runtime.run();
    assert_eq!(
        studio.asked.borrow().last().unwrap(),
        "update Some(\"0.4.0\")"
    );

    // One the window hadn't looked at yet: the app answers that it needs asking.
    let late = Rc::new(Studio::new(ssh(), "0.4.0"));
    let model = shown(&opened, &late);
    opened.runtime.run();
    let asks = late.next();
    model.update();
    opened.runtime.run();
    asks.try_send(Ok(WorkspaceUpdated::Confirm { check: check() }))
        .unwrap();
    opened.runtime.run();
    assert_eq!(model.offer(SINCE).run, Some(confirm));
}

#[test]
fn asks_for_the_newest_release_once_whatever_it_runs_and_says_it() {
    let opened = opened();
    let own = json!({ "ssh": { "target": "studio", "launcher": "/srv/launcher" } });
    for (reach, looks) in [
        (own, vec!["release false"]),
        (ssh(), vec!["release false", "check"]),
    ] {
        let studio = Rc::new(Studio::new(reach, "0.4.0"));
        let model = WorkspaceUpdating::new(studio.clone(), &opened.scope);
        model.look_released();
        assert_eq!(model.newest(), None);
        opened.runtime.run();
        assert_eq!(model.newest().as_deref(), Some("0.4.0"));
        assert_eq!(model.name().as_deref(), Some("studio"));
        model.look_released();
        model.look();
        opened.runtime.run();
        assert_eq!(*studio.asked.borrow(), looks);
    }
}
