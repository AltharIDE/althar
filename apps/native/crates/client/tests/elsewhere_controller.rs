//! Which workspace each window follows (apps/desktop/tests/workspaces/workspaces.test.ts, "managing saved workspaces" and
//! "workspace confirmations"): a check kept for the window that made it, saved and opened in its place; a saved
//! workspace renamed, reached another way, forgotten and put back; a window opened on a project, New project or apart only
//! where asked in so many words; and a connection taken only from its current attempt, as who it should be.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::elsewhere::cancel::Cancel;
use althar_client::elsewhere::controller::{
    CHECK_KEPT, ConnectionOutcome, Controller, FORGOTTEN_FOR, Opening, Options, Outcome,
    UsageEvent, WslFolder,
};
use althar_client::elsewhere::model::{
    ConnectionState, HostStatus, RemoteWorkspace, SetupTarget, WindowWorkspace, WorkspaceKind,
};
use althar_client::elsewhere::store::SavedWorkspaces;
use althar_contract::{API_VERSION, ClientIdentity, ClientRole};
use futures_lite::future::{block_on, poll_once};
use serde_json::{Value, json};

fn workspace_id() -> String {
    format!("home_{}", "1".repeat(32))
}

fn status() -> HostStatus {
    HostStatus {
        workspace_id: workspace_id(),
        host_device_id: format!("dev_{}", "2".repeat(32)),
        api_version: API_VERSION,
        version: "fixture".into(),
    }
}

fn identity() -> ClientIdentity {
    serde_json::from_value(json!({
        "workspaceId": workspace_id(),
        "actorId": format!("act_{}", "3".repeat(32)),
        "deviceId": status().host_device_id,
        "role": "socket",
    }))
    .unwrap()
}

fn with_role(identity: &ClientIdentity, role: ClientRole) -> ClientIdentity {
    ClientIdentity {
        role,
        ..identity.clone()
    }
}

/// The test's clock, stepped.
#[derive(Clone, Default)]
struct Clock(Rc<Cell<i64>>);

impl Clock {
    fn advance(&self, by: i64) {
        self.0.set(self.0.get() + by);
    }
}

struct At {
    controller: Rc<Controller>,
    opened: Rc<RefCell<Vec<Opening>>>,
    told: Rc<RefCell<Vec<(u64, String)>>>,
    events: Rc<RefCell<Vec<UsageEvent>>>,
    clock: Clock,
    _profile: tempfile::TempDir,
}

type Inspected =
    Rc<dyn Fn(SetupTarget, Cancel) -> futures_lite::future::BoxedLocal<Result<HostStatus, String>>>;

fn answering(status: impl Fn() -> HostStatus + 'static) -> Inspected {
    let status = Rc::new(status);
    Rc::new(move |_, _| {
        let status = status.clone();
        Box::pin(async move { Ok(status()) })
    })
}

fn fixture_with(inspect: Inspected, wsl_folder: Option<WslFolder>) -> At {
    let profile = tempfile::tempdir().unwrap();
    let opened = Rc::new(RefCell::new(Vec::new()));
    let told = Rc::new(RefCell::new(Vec::new()));
    let events = Rc::new(RefCell::new(Vec::new()));
    let clock = Clock::default();
    clock.0.set(1_000);
    let opening = opened.clone();
    let mut options = Options::new(
        SavedWorkspaces::new(profile.path()),
        inspect,
        Rc::new(move |one| opening.borrow_mut().push(one)),
    );
    let telling = told.clone();
    options.changed = Rc::new(move |owner, state| {
        if let WindowWorkspace::Ssh { workspace } = &state.current {
            telling.borrow_mut().push((owner, workspace.name.clone()));
        }
    });
    let counting = events.clone();
    options.usage = Rc::new(move |event| counting.borrow_mut().push(event));
    let now = clock.clone();
    options.now = Rc::new(move || now.0.get());
    if let Some(wsl_folder) = wsl_folder {
        options.wsl_folder = wsl_folder;
    }
    let controller = Controller::new(options);
    controller.register(1, WindowWorkspace::Local).unwrap();
    At {
        controller,
        opened,
        told,
        events,
        clock,
        _profile: profile,
    }
}

fn fixture() -> At {
    fixture_with(answering(status), None)
}

impl At {
    fn check(&self, owner: u64, target: Value) -> String {
        block_on(self.controller.inspect(owner, &target))
            .unwrap()
            .check_id
    }

    fn saved(&self, name: &str) -> RemoteWorkspace {
        let check = self.check(1, json!({ "target": "fixture" }));
        self.controller
            .save(1, &json!(check), &json!(name))
            .unwrap();
        self.controller.list().unwrap().pop().unwrap()
    }

    fn last_opened(&self) -> Opening {
        self.opened.borrow().last().cloned().unwrap()
    }
}

fn opening(workspace: WindowWorkspace, from: u64) -> Opening {
    Opening {
        workspace,
        project_id: None,
        fresh: false,
        from,
        apart: false,
        folder: None,
    }
}

#[test]
fn saves_a_checked_workspace_without_opening_it_renames_it_at_once_and_tells_its_open_window() {
    let at = fixture();
    let workspace = at.saved("VPS");
    assert!(at.opened.borrow().is_empty());
    at.controller
        .register(2, WindowWorkspace::of(workspace.clone()))
        .unwrap();
    at.controller
        .rename(1, &json!(workspace.id), &json!("  Hetzner box "))
        .unwrap();
    assert_eq!(at.controller.list().unwrap()[0].name, "Hetzner box");
    let renamed = RemoteWorkspace {
        name: "Hetzner box".into(),
        ..workspace.clone()
    };
    assert_eq!(at.controller.state(2).current, WindowWorkspace::of(renamed));
    assert_eq!(
        at.told.borrow().last().unwrap(),
        &(2, "Hetzner box".to_owned())
    );
    assert!(
        at.controller
            .rename(1, &json!(workspace.id), &json!("bad\nname"))
            .unwrap_err()
            .contains("control characters")
    );
    let gone = format!("remote_{}", "0".repeat(32));
    assert!(
        at.controller
            .rename(1, &json!(gone), &json!("Gone"))
            .unwrap_err()
            .contains("forgotten")
    );
    assert!(
        at.controller
            .rename(1, &json!("../escape"), &json!("Gone"))
            .unwrap_err()
            .contains("saved workspace")
    );
}

#[test]
fn changes_a_connection_only_to_a_host_with_the_same_workspace_by_this_windows_own_unexpired_check()
{
    let answered = Rc::new(RefCell::new(workspace_id()));
    let answer = answered.clone();
    let at = fixture_with(
        answering(move || HostStatus {
            workspace_id: answer.borrow().clone(),
            ..status()
        }),
        None,
    );
    let workspace = at.saved("VPS");
    at.controller
        .register(2, WindowWorkspace::of(workspace.clone()))
        .unwrap();
    let same = at.check(1, json!({ "target": "root@fixture.example", "port": 2222 }));
    at.controller
        .change(1, &json!(workspace.id), &json!(same))
        .unwrap();
    let ssh = at.controller.list().unwrap()[0].ssh().cloned().unwrap();
    assert_eq!(
        (ssh.target.as_str(), ssh.port),
        ("root@fixture.example", Some(2222))
    );
    assert_eq!(
        at.controller
            .begin(2)
            .unwrap()
            .workspace
            .ssh()
            .unwrap()
            .target,
        "root@fixture.example"
    );
    assert!(
        at.controller
            .change(1, &json!(workspace.id), &json!(same))
            .unwrap_err()
            .contains("expired")
    );
    *answered.borrow_mut() = format!("home_{}", "9".repeat(32));
    let other = at.check(1, json!({ "target": "another" }));
    assert!(
        at.controller
            .change(1, &json!(workspace.id), &json!(other))
            .unwrap_err()
            .contains("another has a different workspace.")
    );
    assert_eq!(
        at.controller.list().unwrap()[0].workspace_id,
        workspace_id()
    );
    *answered.borrow_mut() = workspace_id();
    let late = at.check(1, json!({ "target": "fixture" }));
    at.clock.advance(CHECK_KEPT + 1);
    assert!(
        at.controller
            .change(1, &json!(workspace.id), &json!(late))
            .unwrap_err()
            .contains("expired")
    );
}

#[test]
fn puts_a_forgotten_workspace_back_where_it_was_within_a_moment_and_never_one_the_window_names() {
    let at = fixture();
    let first = at.saved("First");
    let check = at.check(1, json!({ "target": "second" }));
    at.controller
        .save(1, &json!(check), &json!("Second"))
        .unwrap();
    let names = |at: &At| -> Vec<String> {
        at.controller
            .list()
            .unwrap()
            .into_iter()
            .map(|one| one.name)
            .collect()
    };
    at.controller.forget(1, &json!(first.id)).unwrap();
    assert_eq!(names(&at), vec!["Second"]);
    at.controller.restore(1, &json!(first.id)).unwrap();
    assert_eq!(names(&at), vec!["First", "Second"]);
    assert!(
        at.controller
            .restore(1, &json!(first.id))
            .unwrap_err()
            .contains("can’t be put back")
    );
    at.controller.forget(1, &json!(first.id)).unwrap();
    at.clock.advance(FORGOTTEN_FOR + 1);
    assert!(
        at.controller
            .restore(1, &json!(first.id))
            .unwrap_err()
            .contains("can’t be put back")
    );
    let named = serde_json::to_value(&first).unwrap();
    assert!(
        at.controller
            .restore(1, &named)
            .unwrap_err()
            .contains("can’t be put back")
    );
}

#[test]
fn still_knows_a_workspace_forgotten_with_its_window_open_and_only_by_that_window() {
    let at = fixture();
    let saved = at.saved("First");
    let known = |window| at.controller.saved_or_open(&saved.id, window);
    let on = WindowWorkspace::of(saved.clone());
    at.controller.register(2, on).unwrap();
    assert_eq!(known(None), Some(saved.clone()));
    at.controller.forget(1, &json!(saved.id)).unwrap();
    assert!(at.controller.list().unwrap().is_empty());
    assert_eq!(known(Some(2)), Some(saved.clone()));
    assert_eq!(known(None), None);
    assert_eq!(known(Some(1)), None, "a window on another workspace");
    at.controller.closed(2);
    assert_eq!(known(Some(2)), None, "its window closed");
}

#[test]
fn opens_a_workspace_on_one_of_its_projects_and_refuses_a_project_id_that_isnt_one() {
    let at = fixture();
    let workspace = at.saved("VPS");
    at.controller
        .open(
            1,
            &json!(workspace.id),
            Some(&json!("prj_ledger")),
            None,
            None,
            None,
        )
        .unwrap();
    assert_eq!(
        at.last_opened(),
        Opening {
            project_id: Some("prj_ledger".into()),
            ..opening(WindowWorkspace::of(workspace.clone()), 1)
        }
    );
    at.controller
        .open(1, &json!("local"), Some(&json!("althar")), None, None, None)
        .unwrap();
    assert_eq!(
        at.last_opened(),
        Opening {
            project_id: Some("althar".into()),
            ..opening(WindowWorkspace::Local, 1)
        }
    );
    assert!(
        at.controller
            .open(
                1,
                &json!(workspace.id),
                Some(&json!("../../etc")),
                None,
                None,
                None
            )
            .unwrap_err()
            .contains("project")
    );
}

#[test]
fn opens_a_workspace_on_new_project_and_only_where_it_was_asked_for_in_so_many_words() {
    let at = fixture();
    let workspace = at.saved("VPS");
    at.controller
        .open(
            1,
            &json!(workspace.id),
            None,
            Some(&json!(true)),
            None,
            None,
        )
        .unwrap();
    assert_eq!(
        at.last_opened(),
        Opening {
            fresh: true,
            ..opening(WindowWorkspace::of(workspace), 1)
        }
    );
    at.controller
        .open(1, &json!("local"), None, Some(&json!("yes")), None, None)
        .unwrap();
    assert_eq!(at.last_opened(), opening(WindowWorkspace::Local, 1));
}

#[test]
fn opens_a_workspace_in_the_place_of_the_window_that_asked_or_apart_only_where_it_was_asked_for_in_so_many_words()
 {
    let at = fixture();
    let workspace = at.saved("VPS");
    at.controller.register(2, WindowWorkspace::Local).unwrap();
    at.controller
        .open(2, &json!(workspace.id), None, None, None, None)
        .unwrap();
    assert_eq!(
        at.last_opened(),
        opening(WindowWorkspace::of(workspace.clone()), 2)
    );
    at.controller
        .open(
            2,
            &json!(workspace.id),
            None,
            Some(&json!(false)),
            Some(&json!(true)),
            None,
        )
        .unwrap();
    assert_eq!(
        at.last_opened(),
        Opening {
            apart: true,
            ..opening(WindowWorkspace::of(workspace), 2)
        }
    );
    at.controller
        .open(1, &json!("local"), None, None, Some(&json!("yes")), None)
        .unwrap();
    assert_eq!(at.last_opened(), opening(WindowWorkspace::Local, 1));
}

#[test]
fn takes_the_place_of_the_window_that_connected_a_workspace_with_the_workspace_it_made() {
    let at = fixture();
    let check = at.check(1, json!({ "target": "fixture" }));
    at.controller
        .connect(1, &json!(check), &json!("VPS"), None)
        .unwrap();
    let workspace = at.controller.list().unwrap().pop().unwrap();
    assert_eq!(at.last_opened(), opening(WindowWorkspace::of(workspace), 1));
}

#[test]
fn opens_a_distros_workspace_on_new_project_with_a_folder_picked_on_this_computer_and_only_in_that_distro()
 {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let asking = asked.clone();
    let inspect: Inspected = Rc::new(move |target, _| {
        asking.borrow_mut().push(target);
        Box::pin(async { Ok(status()) })
    });
    let granted = |id: &Value, distro: &str| -> Option<String> {
        match (id.as_str(), distro) {
            (Some("grant-ledger"), "Ubuntu") => Some("/home/althar/ledger".into()),
            (Some("grant-debian"), "Debian") => Some("/srv/site".into()),
            _ => None,
        }
    };
    let at = fixture_with(inspect, Some(Rc::new(granted)));
    let check = at.check(1, json!({ "distro": "Ubuntu", "user": "althar" }));
    assert_eq!(asked.borrow().len(), 1);
    assert!(asked.borrow()[0].is_wsl());
    at.controller
        .connect(
            1,
            &json!(check),
            &json!("Ubuntu"),
            Some(&json!("grant-ledger")),
        )
        .unwrap();
    let workspace = at.controller.list().unwrap().pop().unwrap();
    assert_eq!(workspace.name, "Ubuntu");
    assert_eq!(workspace.wsl().unwrap().user.as_deref(), Some("althar"));
    let with_folder = Opening {
        fresh: true,
        folder: Some("/home/althar/ledger".into()),
        ..opening(WindowWorkspace::of(workspace.clone()), 1)
    };
    assert_eq!(at.last_opened(), with_folder);
    at.controller
        .open(
            1,
            &json!(workspace.id),
            None,
            Some(&json!(false)),
            Some(&json!(false)),
            Some(&json!("grant-ledger")),
        )
        .unwrap();
    assert_eq!(at.last_opened(), with_folder);
    // A folder in another distro, or one this computer never granted, opens the workspace as it would without one.
    for folder in [json!("grant-debian"), json!("grant-unknown"), json!(7)] {
        at.controller
            .open(
                1,
                &json!(workspace.id),
                None,
                Some(&json!(false)),
                Some(&json!(false)),
                Some(&folder),
            )
            .unwrap();
        assert_eq!(
            at.last_opened(),
            opening(WindowWorkspace::of(workspace.clone()), 1)
        );
    }
    // An SSH workspace never takes a folder from this computer.
    at.saved("VPS");
    let ssh = at
        .controller
        .list()
        .unwrap()
        .into_iter()
        .find(|one| one.ssh().is_some())
        .unwrap();
    at.controller
        .open(
            1,
            &json!(ssh.id),
            None,
            Some(&json!(false)),
            Some(&json!(false)),
            Some(&json!("grant-ledger")),
        )
        .unwrap();
    assert_eq!(at.last_opened(), opening(WindowWorkspace::of(ssh), 1));
    assert!(
        block_on(
            at.controller
                .inspect(1, &json!({ "distro": "Ubuntu; calc" }))
        )
        .is_err()
    );
}

fn confirmations() -> At {
    let at = fixture();
    at.clock.0.set(0);
    at.controller.register(2, WindowWorkspace::Local).unwrap();
    at
}

#[test]
fn binds_one_use_confirmation_to_a_window_and_expires_or_cancels_it_on_navigation() {
    let at = confirmations();
    let check = at.check(1, json!({ "target": "fixture" }));
    assert!(
        at.controller
            .connect(2, &json!(check), &json!("Host"), None)
            .unwrap_err()
            .contains("another window")
    );
    at.controller
        .connect(1, &json!(check), &json!("Host"), None)
        .unwrap();
    assert_eq!(at.opened.borrow().len(), 1);
    assert!(
        at.controller
            .connect(1, &json!(check), &json!("Host"), None)
            .unwrap_err()
            .contains("expired")
    );
    let expired = at.check(1, json!({ "target": "fixture" }));
    at.clock.advance(CHECK_KEPT + 1);
    assert!(
        at.controller
            .connect(1, &json!(expired), &json!("Host"), None)
            .unwrap_err()
            .contains("expired")
    );
    let cancelled = at.check(1, json!({ "target": "fixture" }));
    at.controller.navigating(1);
    assert!(
        at.controller
            .connect(1, &json!(cancelled), &json!("Host"), None)
            .unwrap_err()
            .contains("expired")
    );
    let closed = at.check(1, json!({ "target": "fixture" }));
    at.controller.closed(1);
    assert!(
        at.controller
            .connect(1, &json!(closed), &json!("Host"), None)
            .unwrap_err()
            .contains("expired")
    );
}

#[test]
fn pins_workspace_and_socket_authority_and_ignores_callbacks_from_an_older_tunnel() {
    let at = confirmations();
    let check = at.check(1, json!({ "target": "fixture" }));
    at.controller
        .connect(1, &json!(check), &json!("Host"), None)
        .unwrap();
    let current = at.opened.borrow()[0].workspace.clone();
    at.controller.register(3, current.clone()).unwrap();
    let old = at.controller.begin(3).unwrap();
    let next = at.controller.begin(3).unwrap();
    assert!(
        !at.controller
            .connected(3, old.generation, &identity(), None)
            .unwrap()
    );
    let window = with_role(&identity(), ClientRole::Window);
    assert!(
        at.controller
            .connected(3, next.generation, &window, None)
            .unwrap_err()
            .contains("authority")
    );
    let elsewhere = ClientIdentity {
        workspace_id: format!("home_{}", "8".repeat(32)),
        ..identity()
    };
    assert!(
        at.controller
            .connected(3, next.generation, &elsewhere, None)
            .unwrap_err()
            .contains("identity")
    );
    assert!(
        at.controller
            .connected(3, next.generation, &identity(), None)
            .unwrap()
    );
    at.controller.disconnected(3, old.generation, None);
    assert_eq!(
        at.controller.state(3).connection,
        ConnectionState::Connected
    );
    at.controller.disconnected(3, next.generation, None);
    assert_eq!(
        at.controller.state(3).connection,
        ConnectionState::Disconnected
    );
    let failed = at.controller.begin(3).unwrap();
    at.controller.disconnected(
        3,
        failed.generation,
        Some("private error from user@fixture".into()),
    );
    at.controller.disconnected(3, failed.generation, None);
    let connection = |outcome| UsageEvent::Connection {
        transport: WorkspaceKind::Ssh,
        outcome,
    };
    assert_eq!(
        *at.events.borrow(),
        vec![
            UsageEvent::SshCheck(Outcome::Done),
            connection(ConnectionOutcome::Connected),
            connection(ConnectionOutcome::Disconnected),
            connection(ConnectionOutcome::Failed),
        ]
    );
    let saved = at.controller.list().unwrap()[0].clone();
    at.controller
        .open(1, &json!(saved.id), None, None, None, None)
        .unwrap();
    assert_eq!(at.last_opened().workspace, current);
    at.controller.forget(1, &json!(saved.id)).unwrap();
    assert!(
        at.controller
            .open(1, &json!(saved.id), None, None, None, None)
            .unwrap_err()
            .contains("forgotten")
    );
    assert_eq!(at.controller.state(3).current, current);
    at.controller
        .open(1, &json!("local"), None, None, None, None)
        .unwrap();
    assert_eq!(at.last_opened().workspace, WindowWorkspace::Local);
}

#[test]
fn takes_the_persons_device_over_ssh_only_as_the_owner_main_signed_in_as_and_never_in_a_sockets_place()
 {
    let at = confirmations();
    let check = at.check(1, json!({ "target": "fixture" }));
    at.controller
        .connect(1, &json!(check), &json!("Host"), None)
        .unwrap();
    let current = at.opened.borrow()[0].workspace.clone();
    at.controller.register(3, current).unwrap();
    let owner = format!("dev_{}", "7".repeat(32));
    let person = ClientIdentity {
        device_id: owner.clone(),
        ..with_role(&identity(), ClientRole::PairedDevice)
    };
    let next = at.controller.begin(3).unwrap();
    // Given no owner, or another, the person's device is no identity this window asked for.
    assert!(
        at.controller
            .connected(3, next.generation, &person, None)
            .unwrap_err()
            .contains("identity")
    );
    let another = format!("dev_{}", "6".repeat(32));
    assert!(
        at.controller
            .connected(3, next.generation, &person, Some(&another))
            .unwrap_err()
            .contains("identity")
    );
    let window = with_role(&person, ClientRole::Window);
    assert!(
        at.controller
            .connected(3, next.generation, &window, Some(&owner))
            .unwrap_err()
            .contains("authority")
    );
    assert!(
        at.controller
            .connected(3, next.generation, &person, Some(&owner))
            .unwrap()
    );
    assert_eq!(at.controller.state(3).identity, Some(person));
    // Given as the owner, a workspace that answers as its socket is taken as that, as one from before owners does.
    let again = at.controller.begin(3).unwrap();
    assert!(
        at.controller
            .connected(3, again.generation, &identity(), Some(&owner))
            .unwrap()
    );
    assert_eq!(at.controller.state(3).identity, Some(identity()));
}

/// An inspect that answers only once the test says.
fn held() -> (Inspected, Cancel, Rc<RefCell<Option<Cancel>>>) {
    let gate = Cancel::new();
    let heard = Rc::new(RefCell::new(None));
    let (waiting, hearing) = (gate.clone(), heard.clone());
    let inspect: Inspected = Rc::new(move |_, cancel| {
        *hearing.borrow_mut() = Some(cancel);
        let waiting = waiting.clone();
        Box::pin(async move {
            waiting.cancelled().await;
            Ok(status())
        })
    });
    (inspect, gate, heard)
}

#[test]
fn cancels_active_checks_and_refuses_new_work_during_shutdown_without_changing_a_windows_workspace()
{
    let (inspect, gate, heard) = held();
    let at = fixture_with(inspect, None);
    let remote = RemoteWorkspace {
        id: format!("remote_{}", "4".repeat(32)),
        name: "VPS".into(),
        workspace_id: workspace_id(),
        reach: althar_client::elsewhere::model::Reach::Ssh {
            ssh: Default::default(),
        },
    };
    at.controller
        .register(5, WindowWorkspace::of(remote))
        .unwrap();
    let target = json!({ "target": "fixture" });
    let mut checking = Box::pin(at.controller.inspect(5, &target));
    assert!(block_on(poll_once(&mut checking)).is_none());
    at.controller.stopping();
    assert!(heard.borrow().as_ref().unwrap().is_cancelled());
    gate.cancel();
    assert!(block_on(checking).unwrap_err().contains("expired"));
    assert!(
        block_on(at.controller.inspect(5, &target))
            .unwrap_err()
            .contains("closing")
    );
    assert!(
        at.controller
            .open(5, &json!("local"), None, None, None, None)
            .unwrap_err()
            .contains("closing")
    );
    assert_eq!(at.controller.state(5).current.key(), workspace_id());
    assert!(at.opened.borrow().is_empty());
}

#[test]
fn refuses_incompatible_hosts_before_saving_and_discards_late_checks_after_their_window_closes() {
    let incompatible = fixture_with(
        answering(|| HostStatus {
            api_version: API_VERSION + 1,
            ..status()
        }),
        None,
    );
    let refused = block_on(
        incompatible
            .controller
            .inspect(1, &json!({ "target": "fixture" })),
    )
    .unwrap_err();
    assert_eq!(
        refused,
        "This workspace runs a newer Althar than this one. Update this one, then connect again."
    );
    assert!(incompatible.controller.list().unwrap().is_empty());
    let (inspect, gate, _) = held();
    let at = fixture_with(inspect, None);
    let target = json!({ "target": "fixture" });
    let mut checking = Box::pin(at.controller.inspect(1, &target));
    assert!(block_on(poll_once(&mut checking)).is_none());
    at.controller.closed(1);
    gate.cancel();
    assert!(block_on(checking).unwrap_err().contains("expired"));
    assert_eq!(
        *incompatible.events.borrow(),
        vec![UsageEvent::SshCheck(Outcome::Failed)]
    );
    assert_eq!(
        *at.events.borrow(),
        vec![UsageEvent::SshCheck(Outcome::Cancelled)]
    );
}

#[test]
fn reports_pairing_outcomes_and_counts_a_verified_https_window_connection_separately() {
    let workspace: RemoteWorkspace = serde_json::from_value(json!({
        "id": format!("remote_{}", "4".repeat(32)),
        "name": "Private workspace",
        "workspaceId": workspace_id(),
        "https": {
            "origin": "https://private.test",
            "homeId": workspace_id(),
            "deviceId": identity().device_id,
            "tlsKeyPin": "7".repeat(64),
            "tlsCertificate": "certificate",
        },
    }))
    .unwrap();
    let profile = tempfile::tempdir().unwrap();
    let events = Rc::new(RefCell::new(Vec::new()));
    let mut options = Options::new(
        SavedWorkspaces::new(profile.path()),
        answering(status),
        Rc::new(|_| {}),
    );
    let counting = events.clone();
    options.usage = Rc::new(move |event| counting.borrow_mut().push(event));
    let paired = workspace.clone();
    options.pair = Some(Rc::new(move |code, _name, cancel| {
        let paired = paired.clone();
        Box::pin(async move {
            match code.as_str() {
                "expired" => Err("This pairing code expired.".to_owned()),
                "cancelled" => {
                    cancel.cancelled().await;
                    Err("Pairing was cancelled.".to_owned())
                }
                _ => Ok(paired),
            }
        })
    }));
    let controller = Controller::new(options);
    controller.register(1, WindowWorkspace::Local).unwrap();
    let name = json!("Private workspace");
    assert!(
        block_on(controller.pair(1, &json!("expired"), &name))
            .unwrap_err()
            .contains("expired")
    );
    let code = json!("cancelled");
    let mut cancelled = Box::pin(controller.pair(1, &code, &name));
    assert!(block_on(poll_once(&mut cancelled)).is_none());
    controller.cancel(1);
    assert!(block_on(cancelled).unwrap_err().contains("cancelled"));
    block_on(controller.pair(1, &json!("current"), &name)).unwrap();
    controller
        .register(2, WindowWorkspace::of(workspace))
        .unwrap();
    let begun = controller.begin(2).unwrap();
    // Paired over the network, the window is its workspace's socket: never its owner, whatever device it is.
    let device = with_role(&identity(), ClientRole::PairedDevice);
    assert!(
        controller
            .connected(2, begun.generation, &device, Some(&identity().device_id))
            .unwrap_err()
            .contains("identity")
    );
    assert!(
        controller
            .connected(2, begun.generation, &identity(), None)
            .unwrap()
    );
    assert_eq!(
        *events.borrow(),
        vec![
            UsageEvent::Pairing(Outcome::Failed),
            UsageEvent::Pairing(Outcome::Cancelled),
            UsageEvent::Pairing(Outcome::Done),
            UsageEvent::Connection {
                transport: WorkspaceKind::Https,
                outcome: ConnectionOutcome::Connected
            },
        ]
    );
}

#[test]
fn ranks_how_a_workspace_stands_by_the_best_of_its_windows() {
    let at = fixture();
    let workspace = at.saved("VPS");
    at.controller
        .register(2, WindowWorkspace::of(workspace.clone()))
        .unwrap();
    at.controller
        .register(3, WindowWorkspace::of(workspace.clone()))
        .unwrap();
    let overview = at.controller.overview().unwrap();
    assert_eq!(overview.windows["local"], ConnectionState::Local);
    assert_eq!(
        overview.windows[&workspace_id()],
        ConnectionState::Connecting
    );
    let begun = at.controller.begin(3).unwrap();
    at.controller
        .connected(3, begun.generation, &identity(), None)
        .unwrap();
    assert_eq!(
        at.controller.overview().unwrap().windows[&workspace_id()],
        ConnectionState::Connected
    );
    assert_eq!(at.controller.owners_on(&workspace.id), vec![2, 3]);
    at.controller.closed(3);
    assert_eq!(
        at.controller.overview().unwrap().windows[&workspace_id()],
        ConnectionState::Connecting
    );
}
