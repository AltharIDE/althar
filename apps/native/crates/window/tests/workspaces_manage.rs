//! Manage workspaces' model (the renderer's `ManageWorkspaces.tsx` and `useWorkspaces.ts`): each saved workspace by how
//! its windows stand, this window's own said so, when one was last opened where none is, and a Forget gone at once,
//! put back by Undo, or put back where the app couldn't forget it.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use althar_client::elsewhere::model::{
    ConnectionState, Reach, RemoteWorkspace, WindowWorkspace, WorkspaceState, WorkspacesOverview,
};
use althar_contract::transport::ssh::SshTarget;
use althar_window::features::workspaces::manage::{Liveness, Manage, WorkspacesHost, opened_ago};
use futures_lite::future::{BoxedLocal, block_on};

fn saved(digit: &str, name: &str) -> RemoteWorkspace {
    RemoteWorkspace {
        id: format!("remote_{}", digit.repeat(32)),
        name: name.into(),
        workspace_id: format!("home_{}", digit.repeat(32)),
        reach: Reach::Ssh {
            ssh: SshTarget {
                target: format!("{name}.example"),
                ..Default::default()
            },
        },
    }
}

#[derive(Default)]
struct Host {
    overview: RefCell<WorkspacesOverview>,
    here: RefCell<Option<WorkspaceState>>,
    opened: RefCell<Vec<(String, Option<String>)>>,
    refuse: RefCell<bool>,
}

impl WorkspacesHost for Host {
    fn overview(&self) -> Option<WorkspacesOverview> {
        Some(self.overview.borrow().clone())
    }

    fn here(&self) -> Option<WorkspaceState> {
        self.here.borrow().clone()
    }

    fn open(&self, id: &str, project_id: Option<&str>) {
        self.opened
            .borrow_mut()
            .push((id.to_owned(), project_id.map(str::to_owned)));
    }

    fn forget(&self, _id: &str) -> BoxedLocal<Result<(), String>> {
        let refused = *self.refuse.borrow();
        Box::pin(async move {
            if refused {
                Err("The keyring is locked.".to_owned())
            } else {
                Ok(())
            }
        })
    }

    fn restore(&self, _id: &str) -> BoxedLocal<Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

const NOW: i64 = 1_800_000_000_000;

fn fixture() -> (Rc<Host>, Rc<Manage>) {
    let host = Rc::new(Host::default());
    let kestrel = saved("1", "kestrel");
    let ledger = saved("2", "ledger");
    let gone = saved("3", "gone");
    *host.overview.borrow_mut() = WorkspacesOverview {
        workspaces: vec![kestrel.clone(), ledger.clone(), gone.clone()],
        windows: BTreeMap::from([
            ("local".to_owned(), ConnectionState::Local),
            (kestrel.workspace_id.clone(), ConnectionState::Connected),
            (gone.workspace_id.clone(), ConnectionState::Disconnected),
        ]),
        projects: BTreeMap::new(),
        opened: BTreeMap::from([(ledger.id.clone(), NOW - 40 * 60_000)]),
    };
    *host.here.borrow_mut() = Some(WorkspaceState {
        current: WindowWorkspace::of(kestrel),
        connection: ConnectionState::Connected,
        identity: None,
        problem: None,
    });
    let manage = Manage::new(host.clone(), Rc::new(|| NOW));
    (host, manage)
}

#[test]
fn says_how_each_workspace_stands_and_this_windows_own() {
    let (_, manage) = fixture();
    let rows = manage.rows();
    let seen: Vec<(&str, Liveness, &str, bool)> = rows
        .iter()
        .map(|row| {
            (
                row.workspace.name.as_str(),
                row.live,
                row.status.as_str(),
                row.own,
            )
        })
        .collect();
    assert_eq!(
        seen,
        vec![
            ("kestrel", Liveness::Live, "This window", true),
            ("ledger", Liveness::Rest, "40 minutes ago", false),
            ("gone", Liveness::Down, "Disconnected", false),
        ]
    );
    assert_eq!(rows[0].place, "kestrel.example");
    assert!(!manage.here_is_local());
}

#[test]
fn says_when_a_workspace_was_last_opened_as_people_say_it() {
    assert_eq!(opened_ago(None, NOW), "Not opened yet");
    assert_eq!(opened_ago(Some(NOW - 30_000), NOW), "Just now");
    assert_eq!(opened_ago(Some(NOW - 3 * 3_600_000), NOW), "3 hours ago");
    assert_eq!(opened_ago(Some(NOW - 30 * 3_600_000), NOW), "Yesterday");
    assert_eq!(opened_ago(Some(NOW - 6 * 86_400_000), NOW), "6 days ago");
}

#[test]
fn forgets_at_once_with_undo_and_puts_one_back_the_app_couldnt_forget() {
    let (host, manage) = fixture();
    let ledger = saved("2", "ledger");
    let going = manage.forget(&ledger);
    // Gone before the app has answered.
    assert!(
        manage
            .rows()
            .iter()
            .all(|row| row.workspace.id != ledger.id)
    );
    assert_eq!(manage.last().unwrap().workspace, ledger);
    block_on(going);
    block_on(manage.undo());
    assert!(
        manage
            .rows()
            .iter()
            .any(|row| row.workspace.id == ledger.id)
    );
    assert!(manage.last().is_none());
    *host.refuse.borrow_mut() = true;
    block_on(manage.forget(&ledger));
    assert!(
        manage
            .rows()
            .iter()
            .any(|row| row.workspace.id == ledger.id),
        "put back"
    );
    assert_eq!(manage.problem().as_deref(), Some("The keyring is locked."));
    manage.open(&ledger.id, Some("prj_1"));
    assert_eq!(
        host.opened.borrow()[0],
        (ledger.id.clone(), Some("prj_1".into()))
    );
}
