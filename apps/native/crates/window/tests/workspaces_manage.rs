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

mod edit {
    use super::*;
    use althar_client::elsewhere::model::CheckedWorkspace;
    use althar_window::features::workspaces::edit::{Edit, EditHost, OptionField, Phase};

    /// An app whose check finds the workspace `finds` is, and refuses a change where `refuse` says.
    struct Host {
        finds: RefCell<String>,
        refuse: RefCell<Option<String>>,
        changed: RefCell<Vec<(String, String)>>,
        saved: RefCell<Vec<(String, String)>>,
        asked: RefCell<Vec<SshTarget>>,
    }

    impl EditHost for Host {
        fn inspect(&self, target: &SshTarget) -> BoxedLocal<Result<CheckedWorkspace, String>> {
            self.asked.borrow_mut().push(target.clone());
            let checked = CheckedWorkspace {
                check_id: format!("check-{}", self.asked.borrow().len()),
                workspace_id: self.finds.borrow().clone(),
                host_device_id: format!("dev_{}", "2".repeat(32)),
                api_version: 2,
                version: "1.0".into(),
                target: target.target.clone(),
            };
            Box::pin(async move { Ok(checked) })
        }
        fn change(&self, id: &str, check_id: &str) -> Result<(), String> {
            self.changed.borrow_mut().push((id.into(), check_id.into()));
            self.refuse.borrow().clone().map_or(Ok(()), Err)
        }
        fn save(&self, check_id: &str, name: &str) -> Result<(), String> {
            self.saved.borrow_mut().push((check_id.into(), name.into()));
            Ok(())
        }
    }

    fn host(finds: &str) -> Rc<Host> {
        Rc::new(Host {
            finds: RefCell::new(finds.into()),
            refuse: RefCell::new(None),
            changed: RefCell::default(),
            saved: RefCell::default(),
            asked: RefCell::default(),
        })
    }

    #[test]
    fn keeps_a_host_with_the_same_workspace_at_once_with_its_options() {
        let workspace = saved("1", "kestrel");
        let host = host(&workspace.workspace_id);
        let edit = Edit::new(host.clone(), workspace.clone()).expect("over SSH");
        assert!(!edit.dirty());
        edit.set_target("ops@kestrel.example");
        edit.set_option(OptionField::Port, " 2222 ");
        assert!(edit.dirty());
        block_on(edit.save());
        assert_eq!(host.asked.borrow()[0].port, Some(2222));
        assert_eq!(edit.kept().target, "ops@kestrel.example");
        assert!(edit.same() && !edit.dirty());
        assert_eq!(
            *host.changed.borrow(),
            [(workspace.id.clone(), "check-1".to_owned())]
        );
    }

    #[test]
    fn puts_the_connection_back_where_the_app_refuses_it() {
        let workspace = saved("1", "kestrel");
        let host = host(&workspace.workspace_id);
        *host.refuse.borrow_mut() = Some("Couldn't save it.".into());
        let edit = Edit::new(host.clone(), workspace).expect("over SSH");
        edit.set_target("elsewhere.example");
        block_on(edit.save());
        assert_eq!(edit.kept().target, "kestrel.example");
        assert!(!edit.same() && edit.dirty());
        assert_eq!(edit.problem().as_deref(), Some("Couldn't save it."));
    }

    #[test]
    fn offers_to_save_another_workspace_beside_it_and_keeps_its_own() {
        let workspace = saved("1", "kestrel");
        let host = host(&format!("home_{}", "9".repeat(32)));
        let edit = Edit::new(host.clone(), workspace).expect("over SSH");
        edit.set_target("ops@osprey.example");
        block_on(edit.save());
        assert!(edit.other().is_some() && host.changed.borrow().is_empty());
        edit.save_new();
        assert_eq!(
            *host.saved.borrow(),
            [("check-1".to_owned(), "osprey".to_owned())]
        );
        assert_eq!(edit.saved_new().as_deref(), Some("osprey"));
        assert_eq!(edit.target(), "kestrel.example");
        assert_eq!(edit.phase(), Phase::Idle);
        // Typing again says nothing of it.
        edit.set_target("k");
        assert_eq!(edit.saved_new(), None);
    }
}

mod menu {
    use super::*;
    use althar_client::elsewhere::model::{WorkspaceProject, WorkspaceProjects};
    use althar_window::features::workspaces::menu::{
        Standing, goes_elsewhere, others_of, standing_of,
    };

    fn project(working: u32, yours: u32) -> WorkspaceProject {
        WorkspaceProject {
            id: "project_1".into(),
            name: "Atlas".into(),
            ink: "clay".into(),
            working,
            yours,
            remotes: None,
        }
    }

    fn overview() -> WorkspacesOverview {
        let (kestrel, osprey) = (saved("1", "kestrel"), saved("2", "osprey"));
        let mut overview = WorkspacesOverview {
            workspaces: vec![kestrel.clone(), osprey.clone()],
            ..Default::default()
        };
        overview
            .windows
            .insert(osprey.workspace_id.clone(), ConnectionState::Disconnected);
        overview.opened.insert(kestrel.id.clone(), 1_000);
        overview.projects.insert(
            "local".into(),
            WorkspaceProjects {
                live: true,
                list: vec![project(2, 0), project(1, 0)],
            },
        );
        // What a workspace no window reads now last said counts for nothing.
        overview.projects.insert(
            kestrel.workspace_id.clone(),
            WorkspaceProjects {
                live: false,
                list: vec![project(0, 4)],
            },
        );
        overview
    }

    #[test]
    fn offers_every_workspace_but_the_windows_own_this_computer_first() {
        let overview = overview();
        let names = |own: &str| -> Vec<String> {
            others_of(own, Some(&overview))
                .into_iter()
                .map(|one| one.name)
                .collect()
        };
        assert_eq!(names("local"), ["kestrel", "osprey"]);
        assert_eq!(
            names(&overview.workspaces[0].workspace_id),
            ["This computer", "osprey"]
        );
        assert!(goes_elsewhere("local", Some(&overview)));
        assert!(!goes_elsewhere("local", None));
        assert!(goes_elsewhere(&overview.workspaces[0].workspace_id, None));
    }

    #[test]
    fn says_what_waits_then_what_runs_then_a_dropped_connection_then_when_it_was_opened() {
        let overview = overview();
        let ago = |at: Option<i64>| format!("opened at {}", at.unwrap_or(0));
        let all = others_of(&overview.workspaces[1].workspace_id, Some(&overview));
        let [this, kestrel] = &all[..] else {
            panic!("two others")
        };
        assert_eq!(
            standing_of(this, Some(&overview), ago),
            Some(Standing::Words("3 running".into()))
        );
        assert_eq!(
            standing_of(kestrel, Some(&overview), ago),
            Some(Standing::Words("opened at 1000".into()))
        );
        let mut waiting = kestrel.clone();
        waiting.yours = 2;
        assert_eq!(
            standing_of(&waiting, Some(&overview), ago),
            Some(Standing::Yours(2))
        );
        let osprey = &others_of("local", Some(&overview))[1];
        assert_eq!(
            standing_of(osprey, Some(&overview), ago),
            Some(Standing::Words("Disconnected".into()))
        );
        let mut quiet = this.clone();
        quiet.working = 0;
        assert_eq!(standing_of(&quiet, Some(&overview), ago), None);
    }
}

mod report {
    use althar_window::features::workspaces::report::remotes_of;
    use serde_json::json;

    #[test]
    fn says_where_each_projects_code_is_on_its_host_over_https_only() {
        let repositories = serde_json::from_value::<Vec<althar_contract::ProjectRepository>>(json!([
            { "id": "repo_1", "name": "app", "role": "service", "tasks": 0, "host": { "name": "GitHub", "path": "acme/app", "product": "github", "url": "https://github.com/acme/app" } },
            { "id": "repo_2", "name": "old", "role": "service", "tasks": 0, "host": { "name": "Gitea", "path": "acme/old", "url": "http://git.acme.example:3000/acme/old" } },
            { "id": "repo_3", "name": "here", "role": "service", "tasks": 0 },
        ]))
        .expect("repositories");
        let remotes = remotes_of(&repositories);
        assert_eq!(remotes.len(), 1);
        assert_eq!(remotes[0].host, "github.com");
        assert_eq!(remotes[0].path, "acme/app");
        assert_eq!(remotes[0].product.as_deref(), Some("github"));
    }
}
