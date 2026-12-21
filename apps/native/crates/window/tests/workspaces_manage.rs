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

    fn rename(&self, _id: &str, _name: &str) -> Result<(), String> {
        Ok(())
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
fn renames_at_once_as_its_name_is_left_and_keeps_the_name_it_had_where_none_is_given() {
    let (_, manage) = fixture();
    let ledger = saved("2", "ledger");
    manage.edit(Some(&ledger));
    assert_eq!(manage.editing(), Some(ledger.id.clone()));
    manage.type_name("  Ledger box ");
    manage.keep_name();
    assert_eq!(manage.editing(), None);
    assert!(
        manage
            .rows()
            .iter()
            .any(|row| row.workspace.name == "Ledger box")
    );
    manage.edit(Some(&ledger));
    manage.type_name("   ");
    manage.keep_name();
    assert!(
        manage
            .rows()
            .iter()
            .any(|row| row.workspace.name == "Ledger box")
    );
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

mod connect {
    use std::cell::RefCell;
    use std::rc::Rc;

    use althar_client::elsewhere::model::CheckedWorkspace;
    use althar_window::features::workspaces::connect::{
        Connect, ConnectHost, Method, Stage, name_from,
    };
    use futures_lite::future::{BoxedLocal, block_on};
    use serde_json::Value;

    #[derive(Default)]
    struct Host {
        asked: RefCell<Vec<Value>>,
        connected: RefCell<Vec<(String, String)>>,
        refuse: RefCell<Option<String>>,
    }

    fn checked() -> CheckedWorkspace {
        CheckedWorkspace {
            check_id: "check-1".into(),
            workspace_id: format!("home_{}", "1".repeat(32)),
            host_device_id: format!("dev_{}", "2".repeat(32)),
            api_version: 2,
            version: "1.0".into(),
            target: "ops@kestrel.example".into(),
        }
    }

    impl ConnectHost for Host {
        fn inspect(&self, target: Value) -> BoxedLocal<Result<CheckedWorkspace, String>> {
            self.asked.borrow_mut().push(target);
            let refused = self.refuse.borrow().clone();
            Box::pin(async move { refused.map_or_else(|| Ok(checked()), Err) })
        }

        fn connect(&self, check_id: &str, name: &str) -> Result<(), String> {
            self.connected
                .borrow_mut()
                .push((check_id.into(), name.into()));
            Ok(())
        }

        fn pair(&self, _code: &str, _name: &str) -> BoxedLocal<Result<(), String>> {
            Box::pin(async { Err("Use a new pairing code from the host.".to_owned()) })
        }
    }

    #[test]
    fn checks_a_host_then_connects_under_the_name_it_starts_from() {
        let host = Rc::new(Host::default());
        let form = Connect::new(host.clone(), Method::Ssh);
        assert!(!form.can_act(), "nothing typed, nothing to check");
        form.set_target(" ops@kestrel.example ");
        assert_eq!(form.action(), "Check host");
        let checking = form.act();
        assert_eq!(form.stage(), Stage::Checking, "says so at once");
        block_on(checking);
        assert_eq!(form.stage(), Stage::Found(checked()));
        assert_eq!(form.name(), "kestrel");
        assert_eq!(
            host.asked.borrow()[0],
            serde_json::json!({ "target": "ops@kestrel.example" })
        );
        block_on(form.act());
        assert_eq!(form.stage(), Stage::Connected);
        assert_eq!(
            host.connected.borrow()[0],
            ("check-1".into(), "kestrel".into())
        );
        assert_eq!(name_from("root@my-vps.example.com"), "my-vps");
    }

    #[test]
    fn says_why_a_host_or_a_code_was_refused_and_lets_another_be_tried() {
        let host = Rc::new(Host::default());
        *host.refuse.borrow_mut() = Some("The SSH host did not answer.".into());
        let form = Connect::new(host.clone(), Method::Ssh);
        form.set_target("ops@gone.example");
        block_on(form.act());
        assert_eq!(form.stage(), Stage::Idle);
        assert_eq!(
            form.problem().as_deref(),
            Some("The SSH host did not answer.")
        );
        form.set_target("ops@other.example");
        assert_eq!(form.problem(), None, "typing another clears it");
        form.set_method(Method::Pair);
        form.set_code("althar-pairing1.x");
        block_on(form.act());
        assert_eq!(
            form.problem().as_deref(),
            Some("Use a new pairing code from the host.")
        );
    }
}
