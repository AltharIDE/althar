//! Connect a workspace (`connectWorkspace.test.tsx`, `setUpWorkspace.test.tsx`, `wslWorkspace.test.tsx`): a server
//! checked and connected under its host's name, a pairing code read for where it leads, a setup shown from its press and
//! as the app says it goes, and on a PC, its distros.

mod support;

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::{Rc, Weak};

use althar_client::elsewhere::model::{
    CheckedWorkspace, PairingInfo, SetupAction, SetupIdentity, SetupPhase, SetupTarget,
    WorkspaceSetup, WslDistro, WslLook,
};
use althar_contract::transport::ssh::SshTarget;
use althar_window::features::workspaces::connect::{
    Connect, ConnectHost, Method, Stage, View, name_from,
};
use althar_window::features::workspaces::setup::{Secondary, started};
use futures_lite::future::BoxedLocal;

use support::{Opened, opened};
use workers::Asks;

#[path = "support/workers.rs"]
mod workers;

#[derive(Default)]
struct Host {
    checks: Asks<Result<CheckedWorkspace, String>>,
    asked: RefCell<Vec<SetupTarget>>,
    cancelled: Cell<u32>,
    connected: RefCell<Vec<(String, String)>>,
    pairs: Asks<Result<(), String>>,
    setup: RefCell<Option<WorkspaceSetup>>,
    hears: RefCell<Option<Weak<dyn Fn()>>>,
    set_up: RefCell<Vec<SetupTarget>>,
    refuses: RefCell<Option<String>>,
    acts: RefCell<Vec<SetupAction>>,
    distros: Option<Vec<WslDistro>>,
    saved: HashSet<String>,
}

impl Host {
    /// The app says how the setup stands.
    fn say(&self, setup: Option<WorkspaceSetup>) {
        *self.setup.borrow_mut() = setup;
        let hears = self.hears.borrow().as_ref().and_then(Weak::upgrade);
        if let Some(hears) = hears {
            hears();
        }
    }
}

impl ConnectHost for Host {
    fn inspect(&self, target: &SetupTarget) -> BoxedLocal<Result<CheckedWorkspace, String>> {
        self.asked.borrow_mut().push(target.clone());
        self.checks.wait()
    }
    fn cancel_check(&self) {
        self.cancelled.set(self.cancelled.get() + 1);
    }
    fn connect(&self, check_id: &str, name: &str, _folder: Option<&str>) -> Result<(), String> {
        (self.connected.borrow_mut()).push((check_id.into(), name.into()));
        Ok(())
    }
    fn pairing_info(&self, code: &str) -> Result<PairingInfo, String> {
        let origin = match code {
            "good" => "https://studio.example.com:8443",
            "other" => "https://attic.example.com:8443",
            _ => return Err("Use a new pairing code from the host.".into()),
        };
        Ok(PairingInfo {
            origin: origin.into(),
            workspace_id: identity("home", "1"),
            expires_at: 0,
            relayed: Some(false),
        })
    }
    fn pair(&self, _code: &str, name: &str) -> BoxedLocal<Result<(), String>> {
        (self.connected.borrow_mut()).push(("paired".into(), name.into()));
        self.pairs.wait()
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
        self.refuses.borrow().clone().map_or(Ok(()), Err)
    }
    fn setup_act(&self, action: SetupAction) {
        self.acts.borrow_mut().push(action);
    }
    fn wsl(&self, _fresh: bool) -> Option<BoxedLocal<Result<WslLook, String>>> {
        let distros = self.distros.clone()?;
        Some(Box::pin(async move {
            Ok(WslLook {
                installed: true,
                distros,
            })
        }))
    }
    fn saved_distros(&self) -> HashSet<String> {
        self.saved.clone()
    }
}

fn identity(kind: &str, digit: &str) -> String {
    format!("{kind}_{}", digit.repeat(32))
}

fn checked() -> CheckedWorkspace {
    CheckedWorkspace {
        check_id: "check-1".into(),
        workspace_id: identity("home", "1"),
        host_device_id: identity("dev", "2"),
        api_version: 2,
        version: "1.0".into(),
        target: "ops@kestrel.example".into(),
    }
}

fn ssh(target: &str) -> SetupTarget {
    SetupTarget::Ssh(SshTarget {
        target: target.into(),
        profile: None,
        launcher: None,
        config_file: None,
        port: None,
    })
}

fn form(host: &Rc<Host>, first: bool) -> (Opened, Rc<Connect>) {
    let on = opened();
    let form = Connect::new(host.clone(), first, &on.scope);
    on.runtime.run();
    (on, form)
}

fn main_says(form: &Connect) -> (String, bool, bool) {
    let main = form.footer(&form.setup()).main.unwrap();
    (main.label, main.disabled, main.busy)
}

#[test]
fn checks_a_server_then_connects_under_the_name_it_starts_from_and_goes() {
    let host = Rc::new(Host::default());
    let (on, form) = form(&host, false);
    form.choose_method(Method::Ssh);
    assert!(main_says(&form).1, "nothing typed, nothing to check");
    form.set_target(" ops@kestrel.example ");
    assert_eq!(form.name(), "kestrel");
    form.submit();
    assert_eq!(form.stage(), Stage::Checking, "says so at once");
    on.runtime.run();
    host.checks.give(Ok(checked()));
    on.runtime.run();
    assert_eq!(form.stage(), Stage::Found);
    assert_eq!(*host.asked.borrow(), [ssh("ops@kestrel.example")]);
    form.submit();
    assert_eq!(form.stage(), Stage::Connected);
    assert_eq!(
        *host.connected.borrow(),
        [("check-1".into(), "kestrel".into())]
    );
    assert!(!form.over());
    on.runtime.adjust(800);
    assert!(form.over());
    assert_eq!(name_from("root@my-vps.example.com"), "my-vps");
}

#[test]
fn says_why_a_server_was_refused_and_an_edit_calls_a_check_off() {
    let host = Rc::new(Host::default());
    let (on, form) = form(&host, false);
    form.choose_method(Method::Ssh);
    form.set_target("ops@gone.example");
    form.submit();
    on.runtime.run();
    host.checks.give(Err("The SSH host did not answer.".into()));
    on.runtime.run();
    assert_eq!(
        form.problem().as_deref(),
        Some("The SSH host did not answer.")
    );
    // Typing another clears it; another check's answer, once edited, is no longer the form's.
    form.set_target("ops@other.example");
    assert_eq!((form.problem(), form.stage()), (None, Stage::Draft));
    form.submit();
    on.runtime.run();
    form.set_target("ops@third.example");
    host.checks.give(Ok(checked()));
    on.runtime.run();
    assert_eq!(form.stage(), Stage::Draft);
    assert!(host.cancelled.get() > 0);
}

#[test]
fn reads_where_a_pairing_code_leads_and_says_why_one_wont_do() {
    let host = Rc::new(Host::default());
    let (on, form) = form(&host, false);
    assert_eq!(form.method(), Method::Pair);
    form.set_code("old");
    assert_eq!(form.stage(), Stage::Refused);
    assert!(form.problem().is_some());
    form.set_code("good");
    assert_eq!((form.stage(), form.problem()), (Stage::Found, None));
    assert_eq!(form.name(), "studio");
    form.set_name("Studio");
    form.submit();
    assert_eq!(form.stage(), Stage::Connecting);
    on.runtime.run();
    host.pairs.give(Err("It didn't answer.".into()));
    on.runtime.run();
    assert_eq!(form.problem().as_deref(), Some("It didn't answer."));
    assert_eq!(host.connected.borrow()[0].1, "Studio");
}

#[test]
fn a_first_workspace_opens_on_what_one_is_and_sets_a_server_up_from_there() {
    let host = Rc::new(Host::default());
    let (on, form) = form(&host, true);
    assert_eq!(form.view(), View::Intro);
    assert!(form.footer(&form.setup()).not_now);
    form.submit();
    assert_eq!((form.view(), form.route()), (View::Setup, Method::Ssh));
    form.submit();
    assert_eq!((form.view(), form.method()), (View::Form, Method::Ssh));
    form.set_target("root@build-box");
    form.submit();
    // Shown running from the press, on its first step; then as the app says it goes.
    assert_eq!(*host.set_up.borrow(), [ssh("root@build-box")]);
    let setup = form.setup();
    assert_eq!(setup.phase, Some(SetupPhase::Running));
    assert!(form.installing(&setup) && form.outlives());
    assert_eq!(form.footer(&setup).secondary, Secondary::Stop);
    // Althar makes its user there: the form follows it.
    let mut made = started(ssh("althar@build-box"));
    made.at = 3;
    host.say(Some(made.clone()));
    assert_eq!(
        (form.target(), form.setup().at),
        ("althar@build-box".into(), 3)
    );

    // Stopped shows from its press, and Resume goes on from there.
    form.stop();
    assert_eq!(form.setup().phase, Some(SetupPhase::Stopped));
    made.phase = SetupPhase::Stopped;
    host.say(Some(made.clone()));
    form.submit();
    assert_eq!(form.setup().phase, Some(SetupPhase::Running));
    assert_eq!(
        *host.acts.borrow(),
        [SetupAction::Stop, SetupAction::Resume]
    );

    // Done, its identity is read, and it is the one it made.
    made.phase = SetupPhase::Done;
    made.identity = Some(SetupIdentity {
        workspace_id: checked().workspace_id,
        host_device_id: checked().host_device_id,
    });
    host.say(Some(made));
    assert_eq!(form.stage(), Stage::Checking);
    on.runtime.run();
    host.checks.give(Ok(checked()));
    on.runtime.run();
    let setup = form.setup();
    assert!(!setup.stranger && form.stage() == Stage::Found);
    assert_eq!(form.name(), "build-box");
    // Connected, the setup is let go of at once: Althar quitting now doesn't open on it again. The dialog shows it still.
    form.submit();
    assert_eq!(form.stage(), Stage::Connected);
    assert_eq!(host.acts.borrow().last(), Some(&SetupAction::Dismiss));
    host.say(None);
    assert_eq!(form.setup().phase, Some(SetupPhase::Done));
}

#[test]
fn says_why_a_setup_couldnt_start() {
    let host = Rc::new(Host::default());
    let (_on, form) = form(&host, true);
    form.submit();
    form.submit();
    form.set_target("-oProxyCommand=x");
    *host.refuses.borrow_mut() = Some("That isn't an SSH address.".into());
    form.submit();
    assert_eq!(
        form.refused().as_deref(),
        Some("That isn't an SSH address.")
    );
    assert_eq!(form.setup().phase, None);
}

#[test]
fn on_a_pc_a_distro_that_can_be_a_workspace_is_the_way_chosen_until_the_person_chooses() {
    let distro = |name: &str, version, running, default| WslDistro {
        name: name.into(),
        version,
        running,
        default,
    };
    let host = Rc::new(Host {
        distros: Some(vec![
            distro("Old", 1, false, true),
            distro("Mine", 2, true, false),
            distro("Ubuntu", 2, false, false),
        ]),
        saved: HashSet::from(["Mine".to_owned()]),
        ..Host::default()
    });
    let (_on, form) = form(&host, false);
    assert_eq!(form.method(), Method::Wsl);
    // Neither its default, on WSL 1, nor the one that is a workspace already.
    assert_eq!(form.wsl().picked.unwrap().name, "Ubuntu");
    form.submit();
    let set_up = host.set_up.borrow().clone();
    assert_eq!(set_up.len(), 1);
    assert!(set_up[0].is_wsl() && set_up[0].name() == "Ubuntu");
}

#[test]
fn a_press_that_changes_the_page_turns_it_and_says_from_which() {
    let host = Rc::new(Host::default());
    let (_on, connect) = form(&host, true);
    assert_eq!(connect.turned(), None);
    let intro = connect.page();
    connect.submit();
    assert_eq!(connect.turned(), Some((1, intro)));
    // The way already chosen turns nothing; another does.
    connect.choose_route(Method::Ssh);
    assert_eq!(connect.turned(), Some((1, intro)));
    let setup = connect.page();
    connect.submit();
    assert_eq!(connect.view(), View::Form);
    // One turn, though it changes the method too.
    assert_eq!(connect.turned(), Some((2, setup)));
    let ssh = connect.page();
    connect.choose_method(Method::Pair);
    assert_eq!(connect.turned(), Some((3, ssh)));
    // Read as the page before, only while that is drawn again.
    let was = connect.as_on(ssh, || (connect.view(), connect.method()));
    assert_eq!(was, (View::Form, Method::Ssh));
    assert_eq!(connect.method(), Method::Pair);
}

#[test]
fn wsl_offered_by_itself_turns_nothing() {
    let host = Rc::new(Host {
        distros: Some(vec![]),
        ..Host::default()
    });
    let (_on, connect) = form(&host, false);
    assert_eq!(connect.turned(), None);
}

/// The name in its field is the one it connects under: another code's, where the person gave it none.
#[cfg(feature = "views")]
#[gpui_kit::test]
fn the_name_shown_follows_the_code(cx: &mut gpui_kit::TestAppContext) {
    use althar_window::features::workspaces::connect_view::ConnectWorkspace;

    cx.update(|cx| {
        gpui_kit::init(cx);
        althar_window::views::init(cx);
    });
    let host = Rc::new(Host::default());
    let (_on, form) = form(&host, false);
    form.set_code("good");
    let model = form.clone();
    let (_, cx) = cx.add_window_view(|_, _| {
        let telling = gpui_kit::Task::ready(());
        ConnectWorkspace::new(model, false, |_, _| {}, Rc::new(|_, _| {}), telling)
    });
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(900.), gpui_kit::px(700.)));
    let shows = |name: &str, cx: &mut gpui_kit::VisualTestContext| {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let tree = cx.update(|window, cx| window.read_accessibility_tree(cx));
        (tree.expect("the tree").nodes.iter()).any(|(_, node)| node.value() == Some(name))
    };
    assert!(shows("studio", cx));
    form.set_code("other");
    assert_eq!(form.name(), "attic");
    assert!(shows("attic", cx), "the name it would connect under");
    form.set_name("Mine");
    form.set_code("good");
    assert!(shows("Mine", cx), "what the person typed stays");
}
