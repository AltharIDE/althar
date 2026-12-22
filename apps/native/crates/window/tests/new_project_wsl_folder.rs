//! A folder in a WSL distro, chosen on New project (the renderer's `WslFolderOffer.tsx`, and `draft.ts`'s part in it):
//! offered as a project in its distro, whose workspace opens on it, set up first where there is none; or kept here.

mod support;

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use althar_client::elsewhere::model::{
    CheckedWorkspace, PairingInfo, SetupAction, SetupIdentity, SetupPhase, SetupTarget,
    WorkspaceSetup, WslDistro, WslFolder, WslLook,
};
use althar_contract::transport::ssh::SshTarget;
use althar_store::testing::FakeWorkspace;
use althar_window::features::new_project::draft::Way;
use althar_window::features::new_project::model::NewProjectModel;
use althar_window::features::workspaces::connect::ConnectHost;
use althar_window::features::workspaces::folder_offer::FolderOffer;
use althar_window::features::workspaces::setup::started;
use althar_window::host::FakeHost;
use futures_lite::future::BoxedLocal;
use serde_json::json;

use support::{Opened, opened, opened_as};

/// The app's workspaces, on a PC.
#[derive(Default)]
struct Distros {
    distros: Vec<WslDistro>,
    saved: Option<String>,
    setup: RefCell<Option<WorkspaceSetup>>,
    hears: RefCell<Option<Weak<dyn Fn()>>>,
    set_up: RefCell<Vec<SetupTarget>>,
    acts: RefCell<Vec<SetupAction>>,
    connected: RefCell<Vec<(String, Option<String>)>>,
    opened: RefCell<Vec<(String, String)>>,
    refuses: Cell<bool>,
}

impl Distros {
    fn say(&self, setup: WorkspaceSetup) {
        *self.setup.borrow_mut() = Some(setup);
        let hears = self.hears.borrow().as_ref().and_then(Weak::upgrade);
        if let Some(hears) = hears {
            hears();
        }
    }
}

impl ConnectHost for Distros {
    fn inspect(&self, target: &SetupTarget) -> BoxedLocal<Result<CheckedWorkspace, String>> {
        let checked = CheckedWorkspace {
            check_id: "check-1".into(),
            workspace_id: "home_1".into(),
            host_device_id: "dev_2".into(),
            api_version: 2,
            version: "1.0".into(),
            target: target.name().into(),
        };
        Box::pin(async move { Ok(checked) })
    }
    fn connect(&self, _check_id: &str, name: &str, folder: Option<&str>) -> Result<(), String> {
        let with = folder.map(str::to_owned);
        self.connected.borrow_mut().push((name.into(), with));
        Ok(())
    }
    fn pairing_info(&self, _code: &str) -> Result<PairingInfo, String> {
        Err("no codes here".into())
    }
    fn pair(&self, _code: &str, _name: &str) -> BoxedLocal<Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
    fn sets_up(&self) -> bool {
        true
    }
    fn setup(&self) -> Option<WorkspaceSetup> {
        self.setup.borrow().clone()
    }
    fn hear_setup(&self, told: Weak<dyn Fn()>) {
        *self.hears.borrow_mut() = Some(told);
    }
    fn set_up(&self, target: SetupTarget) -> Result<(), String> {
        self.set_up.borrow_mut().push(target);
        Ok(())
    }
    fn setup_act(&self, action: SetupAction) {
        self.acts.borrow_mut().push(action);
    }
    fn wsl(&self, _fresh: bool) -> Option<BoxedLocal<Result<WslLook, String>>> {
        let distros = self.distros.clone();
        let look = WslLook {
            installed: true,
            distros,
        };
        Some(Box::pin(async move { Ok(look) }))
    }
    fn workspace_in(&self, distro: &str) -> Option<String> {
        let saved = self.saved.as_ref()?;
        (saved == distro).then(|| "saved-1".into())
    }
    fn open_with(&self, id: &str, folder: &str) -> Result<(), String> {
        self.opened.borrow_mut().push((id.into(), folder.into()));
        match self.refuses.get() {
            true => Err("This workspace is no longer saved.".into()),
            false => Ok(()),
        }
    }
}

fn distro(name: &str, version: u8) -> WslDistro {
    WslDistro {
        name: name.into(),
        version,
        running: true,
        default: false,
    }
}

/// New project on this PC, with `~/code/site` in ubuntu picked, and offered.
fn offered(distros: Distros) -> (Opened, Rc<NewProjectModel>, Rc<Distros>, Rc<FolderOffer>) {
    let (on, distros) = (opened(), Rc::new(distros));
    on.calls.answer("ReadFolder", |asked| {
        let grant = asked["grant"].as_str().unwrap();
        let path = format!("/{grant}");
        Ok(json!({ "kind": "repository", "name": "site", "project": null, "repositories": [{
            "path": path, "folder": null, "name": "site", "branch": "main", "remote": null, "commits": true,
        }] }))
    });
    let folder = WslFolder {
        id: "wslfolder_1".into(),
        distro: "ubuntu".into(),
        name: "site".into(),
        place: "~/code/site".into(),
    };
    let host = FakeHost {
        wsl_folders: vec![("in-wsl".into(), folder)],
        distros: Some(distros.clone()),
        ..FakeHost::default()
    };
    *host.picks_several.borrow_mut() = vec![vec!["in-wsl".into()], vec!["other".into()]];
    let model = NewProjectModel::new(on.workspace.clone(), Rc::new(host), None, &on.scope);
    model.choose_folders();
    on.runtime.run();
    let offer = model.offer().expect("offered as a project in its distro");
    on.runtime.run();
    assert!(on.calls.made_of("ReadFolder").is_empty(), "not read here");
    (on, model, distros, offer)
}

#[test]
fn a_distro_that_is_a_workspace_opens_on_the_folder() {
    let (_on, model, distros, offer) = offered(Distros {
        distros: vec![distro("Ubuntu", 2)],
        saved: Some("Ubuntu".into()),
        ..Distros::default()
    });
    let shown = offer.shown();
    assert_eq!((shown.name.as_str(), shown.saved), ("Ubuntu", true));
    assert!(!shown.act.unwrap().disabled);
    // Refused, it says why, and the offer stays.
    distros.refuses.set(true);
    offer.act();
    assert_eq!(
        offer.shown().problem.as_deref(),
        Some("This workspace is no longer saved.")
    );
    distros.refuses.set(false);
    offer.act();
    let asked = ("saved-1".to_owned(), "wslfolder_1".to_owned());
    assert_eq!(*distros.opened.borrow(), [asked.clone(), asked]);
    assert!(model.offer().is_none(), "gone to its window: let go here");
}

#[test]
fn a_distro_that_is_none_is_set_up_then_opens_on_the_folder_at_once() {
    let (on, model, distros, offer) = offered(Distros {
        distros: vec![distro("Debian", 2), distro("Ubuntu", 2)],
        ..Distros::default()
    });
    assert!(!offer.shown().saved);
    offer.act();
    let target = distros.set_up.borrow()[0].clone();
    assert_eq!(target.name(), "Ubuntu");
    let shown = offer.shown();
    assert!(shown.setup.is_some() && shown.busy, "its steps, at once");
    let mut setup = started(target);
    distros.say(setup.clone());
    setup.phase = SetupPhase::Done;
    setup.identity = Some(SetupIdentity {
        workspace_id: "home_1".into(),
        host_device_id: "dev_2".into(),
    });
    distros.say(setup);
    on.runtime.run();
    let with = Some("wslfolder_1".to_owned());
    assert_eq!(*distros.connected.borrow(), [("Ubuntu".to_owned(), with)]);
    on.runtime.adjust(800);
    assert!(model.offer().is_none());
}

#[test]
fn a_distro_on_wsl_1_cant_be_set_up_and_another_setup_under_way_is_waited_for() {
    let (_on, _model, distros, offer) = offered(Distros {
        distros: vec![distro("Ubuntu", 1)],
        ..Distros::default()
    });
    let shown = offer.shown();
    assert!(shown.version_one && shown.act.unwrap().disabled);
    distros.say(started(SetupTarget::Ssh(SshTarget {
        target: "root@build-box".into(),
        profile: None,
        launcher: None,
        config_file: None,
        port: None,
    })));
    let shown = offer.shown();
    assert_eq!(shown.elsewhere.as_deref(), Some("root@build-box"));
    assert!(shown.act.is_none() && shown.setup.is_none());
}

#[test]
fn kept_here_it_is_read_as_any_folder_is_and_another_takes_its_place() {
    let ubuntu = || Distros {
        distros: vec![distro("Ubuntu", 2)],
        ..Distros::default()
    };
    let (on, model, ..) = offered(ubuntu());
    model.keep_here();
    assert!(model.offer().is_none());
    assert_eq!(model.draft().reading[0].name.as_deref(), Some("site"));
    on.runtime.run();
    assert_eq!(model.draft().folders[0].path, "/in-wsl");

    let (on, model, ..) = offered(ubuntu());
    model.choose_again();
    on.runtime.run();
    assert!(model.offer().is_none());
    assert_eq!(model.draft().folders[0].path, "/other");
}

#[test]
fn a_window_opened_with_a_folder_adds_it_by_its_path() {
    let on = opened_as("saved-1", FakeWorkspace::new());
    on.calls.answer("GrantWorkspaceFolder", |asked| {
        assert_eq!(asked["path"], "/home/you/code/site");
        Ok(json!({ "grant": "g1", "where": "~/code/site" }))
    });
    on.calls.answer("ReadFolder", |_| {
        Ok(json!({ "kind": "repository", "name": "site", "project": null, "repositories": [{
            "path": "/home/you/code/site", "folder": null, "name": "site", "branch": "main", "remote": null,
            "commits": true,
        }] }))
    });
    let host = Rc::new(FakeHost::default());
    let model = NewProjectModel::new(on.workspace.clone(), host, Some("Ubuntu"), &on.scope);
    model.add_path("/home/you/code/site");
    let draft = model.draft();
    assert_eq!(draft.way, Some(Way::Folder));
    assert_eq!(draft.reading[0].name.as_deref(), Some("site"));
    on.runtime.run();
    assert_eq!(model.draft().folders[0].path, "/home/you/code/site");
}
