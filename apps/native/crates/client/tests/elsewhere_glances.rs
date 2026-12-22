//! What Manage workspaces draws each workspace by (apps/desktop/tests/workspaces/workspaces.test.ts, "keys a window's
//! projects by its own workspace…" and "keeps names and inks across launches…"): a window's projects keyed by its own
//! workspace, live only while it is connected and remembered after it, a report refused unless it is whole, and names and
//! inks kept across launches, pruned when their workspace is forgotten, and written over a cache that can't be read.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::fs;
use std::rc::{Rc, Weak};

use althar_client::elsewhere::cancel::Cancel;
use althar_client::elsewhere::controller::{Controller, Glances, Options};
use althar_client::elsewhere::glances::{WorkspaceGlances, reported_projects};
use althar_client::elsewhere::model::{
    ConnectionState, HostStatus, RemoteWorkspace, SetupTarget, WindowWorkspace, WorkspaceProject,
    WorkspaceProjectRemote, WorkspaceProjects,
};
use althar_client::elsewhere::store::SavedWorkspaces;
use althar_contract::{API_VERSION, ClientIdentity};
use futures_lite::future::block_on;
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

fn project(id: &str, working: u32, yours: u32) -> WorkspaceProject {
    WorkspaceProject {
        id: id.into(),
        name: id.into(),
        ink: "clay".into(),
        working,
        yours,
        remotes: None,
    }
}

fn told(id: &str, working: u32, yours: u32) -> Value {
    json!({ "id": id, "name": id, "ink": "clay", "working": working, "yours": yours })
}

struct At {
    controller: Rc<Controller>,
    glances: Rc<WorkspaceGlances>,
    profile: tempfile::TempDir,
    overviews: Rc<Cell<u32>>,
    clock: Rc<Cell<i64>>,
}

fn fixture() -> At {
    let profile = tempfile::tempdir().unwrap();
    let overviews = Rc::new(Cell::new(0));
    let clock = Rc::new(Cell::new(1_000));
    let held: Rc<RefCell<Weak<Controller>>> = Rc::new(RefCell::new(Weak::new()));
    let asking = held.clone();
    let glances = Rc::new(WorkspaceGlances::new(
        profile.path(),
        {
            let clock = clock.clone();
            Rc::new(move || clock.get())
        },
        Rc::new(move || match asking.borrow().upgrade() {
            Some(controller) => controller.wanted(),
            None => Ok((HashSet::new(), HashSet::new())),
        }),
    ));
    let mut options = Options::new(
        SavedWorkspaces::new(profile.path()),
        Rc::new(|_: SetupTarget, _: Cancel| Box::pin(async { Ok(status()) })),
        Rc::new(|_| {}),
    );
    let counting = overviews.clone();
    options.overview_changed = Rc::new(move || counting.set(counting.get() + 1));
    let heard = overviews.clone();
    glances.on_changed(Rc::new(move || heard.set(heard.get() + 1)));
    options.glances = Some(glances.clone());
    let now = clock.clone();
    options.now = Rc::new(move || now.get());
    let controller = Controller::new(options);
    *held.borrow_mut() = Rc::downgrade(&controller);
    controller.register(1, WindowWorkspace::Local).unwrap();
    At {
        controller,
        glances,
        profile,
        overviews,
        clock,
    }
}

impl At {
    fn saved(&self) -> RemoteWorkspace {
        let check = block_on(self.controller.inspect(1, &json!({ "target": "fixture" })))
            .unwrap()
            .check_id;
        self.controller
            .save(1, &json!(check), &json!("Saved"))
            .unwrap();
        self.controller.list().unwrap().pop().unwrap()
    }

    fn file(&self) -> Value {
        self.glances.flush();
        let text = fs::read_to_string(self.profile.path().join("home-glances.json")).unwrap();
        serde_json::from_str(&text).unwrap()
    }
}

fn remote(url: &str, host: &str, path: &str) -> Value {
    json!({ "url": url, "product": "github", "host": host, "path": path })
}

#[test]
fn keys_a_windows_projects_by_its_own_workspace_live_only_while_it_is_connected_and_remembers_them_afterwards()
 {
    let at = fixture();
    let workspace = at.saved();
    at.controller
        .register(
            2,
            WindowWorkspace::Ssh {
                workspace: workspace.clone(),
            },
        )
        .unwrap();
    at.controller
        .report(1, &json!([told("althar", 2, 1)]))
        .unwrap();
    at.controller
        .report(2, &json!([told("ledger", 1, 0)]))
        .unwrap();
    let mut overview = at.controller.overview().unwrap();
    assert_eq!(overview.windows["local"], ConnectionState::Local);
    assert_eq!(
        overview.windows[&workspace_id()],
        ConnectionState::Connecting
    );
    assert_eq!(
        overview.projects["local"],
        WorkspaceProjects {
            live: true,
            list: vec![project("althar", 2, 1)]
        }
    );
    assert_eq!(
        overview.projects[&workspace_id()],
        WorkspaceProjects {
            live: false,
            list: vec![project("ledger", 0, 0)]
        }
    );
    let generation = at.controller.begin(2).unwrap().generation;
    at.controller
        .connected(2, generation, &identity(), None)
        .unwrap();
    overview = at.controller.overview().unwrap();
    assert_eq!(
        overview.windows[&workspace_id()],
        ConnectionState::Connected
    );
    assert_eq!(
        overview.projects[&workspace_id()],
        WorkspaceProjects {
            live: true,
            list: vec![project("ledger", 1, 0)]
        }
    );
    assert_eq!(overview.opened[&workspace.id], 1_000);
    // A check called off leaves what the window reads live; loading its page again doesn't, until it reads again.
    at.controller.cancel(1);
    assert!(at.controller.overview().unwrap().projects["local"].live);
    at.controller.navigating(1);
    assert!(!at.controller.overview().unwrap().projects["local"].live);
    at.controller.closed(2);
    overview = at.controller.overview().unwrap();
    assert!(!overview.windows.contains_key(&workspace_id()));
    assert_eq!(
        overview.projects[&workspace_id()],
        WorkspaceProjects {
            live: false,
            list: vec![project("ledger", 0, 0)]
        }
    );
    assert!(at.overviews.get() > 4);
    let mut x = told("x", 0, 0);
    let with = |key: &str, value: Value| {
        let mut one = x.clone();
        one[key] = value;
        json!([one])
    };
    let with_remotes = |remotes: Value| with("remotes", remotes);
    let bad = vec![
        json!("not a list"),
        with("ink", json!("neon")),
        with("name", json!("bad\u{7}")),
        with("id", json!("../x")),
        with("working", json!(-1)),
        Value::Array((0..201).map(|i| told(&format!("p{i}"), 0, 0)).collect()),
        // Where its code is: a page on a host, never an address with a sign-in in it, or anything but https.
        with_remotes(json!([remote(
            "https://token@github.com/acme/site",
            "github.com",
            "acme/site"
        )])),
        with_remotes(json!([remote(
            "git@github.com:acme/site.git",
            "github.com",
            "acme/site"
        )])),
        with_remotes(json!([remote(
            "https://github.com/acme/site",
            "github.com",
            "../etc"
        )])),
        with_remotes(json!([remote(
            "https://github.com/acme/site",
            "a b",
            "acme/site"
        )])),
        with_remotes(Value::Array(
            (0..9)
                .map(|_| {
                    json!({
                        "url": "https://github.com/acme/site",
                        "product": null,
                        "host": "github.com",
                        "path": "acme/site",
                    })
                })
                .collect(),
        )),
    ];
    for one in &bad {
        assert!(at.controller.report(1, one).is_err(), "{one}");
        assert!(reported_projects(one).is_err(), "{one}");
    }
    x = told("a", 0, 0);
    assert_eq!(
        reported_projects(&json!([x.clone(), x.clone()]))
            .unwrap()
            .len(),
        1
    );
    let mut with_remote = x.clone();
    with_remote["remotes"] = json!([remote(
        "https://github.com/acme/site",
        "github.com",
        "acme/site"
    )]);
    let mut expected = project("a", 0, 0);
    expected.remotes = Some(vec![WorkspaceProjectRemote {
        url: "https://github.com/acme/site".into(),
        product: Some("github".into()),
        host: "github.com".into(),
        path: "acme/site".into(),
    }]);
    assert_eq!(
        reported_projects(&json!([with_remote])).unwrap(),
        vec![expected]
    );
}

#[test]
fn keeps_names_and_inks_across_launches_prunes_forgotten_workspaces_and_ignores_a_cache_it_cant_read()
 {
    let at = fixture();
    let workspace = at.saved();
    at.controller
        .register(
            2,
            WindowWorkspace::Ssh {
                workspace: workspace.clone(),
            },
        )
        .unwrap();
    at.controller
        .report(2, &json!([told("ledger", 3, 2)]))
        .unwrap();
    let written = at.file();
    assert_eq!(
        written["projects"][workspace_id()],
        json!([{ "id": "ledger", "name": "ledger", "ink": "clay" }])
    );
    let again = WorkspaceGlances::new(
        at.profile.path(),
        Rc::new(|| 0),
        Rc::new(|| Err("unwanted".into())),
    );
    assert_eq!(
        again.projects_of(&workspace_id(), &|_| false),
        Some(WorkspaceProjects {
            live: false,
            list: vec![project("ledger", 0, 0)]
        })
    );
    at.controller.forget(1, &json!(workspace.id)).unwrap();
    at.clock.set(at.clock.get() + 30_001);
    at.glances.opened(&format!("remote_{}", "a".repeat(32)));
    assert!(at.file()["projects"].get(workspace_id()).is_none());
    // A cache that doesn't read is ignored, and written over.
    let path = at.profile.path().join("home-glances.json");
    fs::write(&path, "not json").unwrap();
    #[cfg(unix)]
    fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    let broken = WorkspaceGlances::new(
        at.profile.path(),
        Rc::new(|| 0),
        Rc::new(|| Err("unwanted".into())),
    );
    assert!(broken.keys().is_empty());
    broken
        .report(1, "local", &json!([told("althar", 0, 0)]))
        .unwrap();
    broken.flush();
    assert_eq!(at.file()["projects"]["local"].as_array().unwrap().len(), 1);
}
