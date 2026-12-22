//! Workspaces elsewhere in the app (Electron's `main/workspaces/main.ts`): the workspaces saved in the profile, which
//! one each window follows, and their connections, made over the shell's transports. The OS window holds a window for
//! each workspace it has shown ([`Frame`]): opening a workspace shows its window in the place of the one shown, made the
//! first time, and parks the other, which keeps following its own.
//!
//! Each window is an owner the controller knows by a number; this computer's first window is the first. A window asked
//! for `apart` opens in the same OS window here: GPUI's windows aren't opened beside one another yet.
//!
//! Decided here, for the plan's open questions 5 and 6: a workspace elsewhere is connected while a window follows it,
//! one connection however many follow it, and closed with the last; and the app holds what reaches it (the device's key
//! sealed with the keyring on a thread of its own, the SSH and TLS it dials), so a window follows a workspace elsewhere
//! with no local runtime. The person's Althar account itself is still the runtime's; whether it is on (the Accounts
//! flag) says whether a paired workspace is dialed through Althar's relay too: turned off while the app runs, those
//! reached through it are dialed again without (`relays_off`).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use althar_client::elsewhere::attention::{
    AttentionPort, Heard, HomeAttentionEvents, WorkspaceAttention, from_client,
};
use althar_client::elsewhere::cancel::Cancel;
use althar_client::elsewhere::connections::{self, Connections};
use althar_client::elsewhere::controller::{self, Controller, Opening, Owner};
use althar_client::elsewhere::glances::WorkspaceGlances;
use althar_client::elsewhere::model::{
    PairingInfo, SetupAction, SetupTarget, WindowWorkspace, WorkspaceSetup, WslLook,
};
use althar_client::elsewhere::pairing::{Pairing, pairer};
use althar_client::elsewhere::ports::{Keys, Transports};
use althar_client::elsewhere::store::SavedWorkspaces;
use althar_client::{HERE, Standing, Workspaces};
use althar_contract::HeardAttention;
use althar_contract::transport::https::decode_pairing_code;
use althar_shell::preferences::flags::HeldFlags;
use althar_shell::services::Services;
use althar_shell::system::open::open_external;
use althar_shell::workspaces::transports::ShellTransports;
use althar_store::sync::{Options, Pages, Runtime};
use althar_words::words;
use futures_lite::future::BoxedLocal;
use gpui_kit::App;

use crate::keys::ThreadedKeys;
use crate::setups::AppSetups;
use crate::workspace_updates::AppUpdates;

/// How many items a page of a thread reads, as this computer's workspace reads them.
const ITEMS_PAGE: i64 = 100;

fn unopened() -> String {
    words()
        .main
        .app
        .workspace_connections
        .could_not_start
        .to_owned()
}

/// This computer's name, as a workspace it pairs with lists the device: its host name, 120 characters at most.
fn computer_name() -> String {
    #[cfg(unix)]
    {
        let mut name = [0u8; 256];
        // SAFETY: the buffer is as long as said; gethostname NUL-terminates what fits.
        if unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len()) } == 0 {
            let end = name
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(name.len());
            let name: String = String::from_utf8_lossy(&name[..end])
                .chars()
                .take(120)
                .collect();
            if !name.is_empty() {
                return name;
            }
        }
    }
    words()
        .main
        .app
        .workspace_connections
        .computer_name
        .to_owned()
}

/// A workspace elsewhere heard through its own connection, the one its windows' screens read through.
struct OwnConnection(Rc<Workspaces>);

impl AttentionPort for OwnConnection {
    fn open(&self, id: &str, _cancel: Cancel) -> BoxedLocal<Result<Heard, String>> {
        let heard = self
            .0
            .connected(id)
            .and_then(|link| link.client())
            .map(|client| from_client(&client))
            .ok_or_else(unopened);
        Box::pin(async move { heard })
    }
}

/// What a workspace elsewhere says needs the person, told to the shell's notifications and count as this computer's is.
struct Told(Arc<Services>);

impl HomeAttentionEvents for Told {
    fn heard(&self, id: &str, event: &HeardAttention) {
        self.0.attention().workspace_heard(id, event);
    }

    fn gone(&self, id: &str) {
        self.0.attention().workspace_gone(id);
    }

    fn failed(&self, id: &str, reason: &str) {
        self.0.attention().workspace_gone(id);
        eprintln!("a workspace elsewhere isn't heard: {reason}");
    }
}

/// The workspaces elsewhere, as the app has them.
pub struct Elsewhere {
    pub connections: Rc<Connections>,
    /// What each workspace elsewhere says needs the person, heard while it's connected.
    attention: Rc<WorkspaceAttention>,
    /// Each window the OS window holds, by its id there (`here`, or the saved workspace's id), as its owner.
    owners: RefCell<HashMap<String, Owner>>,
    next: Cell<Owner>,
    /// A workspace being set up, one for the whole app.
    pub setups: Rc<AppSetups>,
    /// Older workspaces updated from their windows.
    pub updates: Rc<AppUpdates>,
}

/// The first window's owner: this computer's.
pub const FIRST: Owner = 1;

impl Elsewhere {
    /// Made with the profile they're saved in and what the app's stores run on: what each opening asks of the app comes
    /// on `openings`.
    pub fn new(
        profile: &Path,
        window: &Path,
        workspaces: Rc<Workspaces>,
        runtime: Runtime,
        services: Arc<Services>,
        flags: Arc<HeldFlags>,
        cx: &App,
    ) -> (Rc<Elsewhere>, async_channel::Receiver<Opening>) {
        let threaded = ThreadedKeys::start(profile.to_owned(), window.to_owned());
        let setups = AppSetups::new(
            profile.to_owned(),
            ssh_tools(),
            threaded.owners(),
            computer_name(),
            services.clone(),
            cx,
        );
        let updates = AppUpdates::new(
            ssh_tools(),
            threaded.owners(),
            computer_name(),
            services.clone(),
        );
        let attention = WorkspaceAttention::new(
            Rc::new(OwnConnection(workspaces.clone())),
            Rc::new(Told(services)),
            runtime.clone(),
        );
        {
            // Heard while connected, as Electron's main heard each workspace with a window connected to it.
            let attention = attention.clone();
            let standing = Rc::downgrade(&workspaces);
            workspaces.subscribe(move |id| {
                let Some(workspaces) = standing.upgrade() else {
                    return;
                };
                if id == HERE {
                    return;
                }
                match workspaces.standing(id) {
                    Some(Standing::Connected) => attention.watch(id),
                    Some(Standing::Disconnected { .. } | Standing::Failed { .. }) => {
                        attention.forget(id);
                    }
                    _ => {}
                }
            });
        }
        let (open, openings) = async_channel::unbounded();
        let mut options = controller::Options::new(
            SavedWorkspaces::new(profile),
            Rc::new(|_, _| Box::pin(async { Err(unopened()) })),
            Rc::new(move |opening| {
                let _ = open.try_send(opening);
            }),
        );
        let transports: Rc<dyn Transports> = Rc::new(ShellTransports::new(ssh_tools()));
        let checking = transports.clone();
        options.inspect = Rc::new(move |target, _cancel| {
            let checked = checking.inspect(&target);
            Box::pin(async move {
                checked
                    .await
                    .map_err(|error| althar_client::Failed::of(error).words())
            })
        });
        let now: Rc<dyn Fn() -> i64> = Rc::new(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_millis() as i64)
        });
        options.now = now.clone();
        let keys: Rc<dyn Keys> = Rc::new(threaded);
        // The controller, once it's made: what pairing and the glances ask of it.
        let made: Rc<RefCell<Weak<Controller>>> = Rc::new(RefCell::new(Weak::new()));
        let wanting = made.clone();
        options.pair = Some(pairer(Pairing {
            keys: keys.clone(),
            transports: transports.clone(),
            // A key of a code run out is kept for a workspace saved, or one that can be put back.
            used: Rc::new(move || match wanting.borrow().upgrade() {
                Some(controller) => Ok(controller.wanted()?.0.into_iter().collect()),
                None => Ok(Vec::new()),
            }),
            computer_name: computer_name(),
            now,
        }));
        // What Manage workspaces draws each workspace by, kept across launches: wanted for the workspaces saved, and
        // those that can be put back, which the controller knows once it's made.
        let asked = made.clone();
        let glances = Rc::new(WorkspaceGlances::new(
            profile,
            options.now.clone(),
            Rc::new(move || match asked.borrow().upgrade() {
                Some(controller) => controller.wanted(),
                None => Ok(Default::default()),
            }),
        ));
        options.glances = Some(glances);
        let controller = Controller::new(options);
        *made.borrow_mut() = Rc::downgrade(&controller);
        let connections = Connections::new(connections::Options {
            controller,
            workspaces,
            transports,
            keys,
            // Through Althar's relay too only while the person's account is on (the Accounts flag), as Electron's main.
            relayed: Rc::new(move || flags.now().accounts),
            runtime,
            // The system's opener is told on a thread of its own: it may wait on the browser.
            open_page: Rc::new(|url| {
                let url = url.to_owned();
                std::thread::spawn(move || {
                    if let Err(why) = open_external(&url) {
                        eprintln!("a confirmation's page didn't open: {why}");
                    }
                });
            }),
            store: Rc::new(|| Options {
                kept: None,
                pages: Pages {
                    items: Some(ITEMS_PAGE),
                    ..Pages::default()
                },
            }),
        });
        connections
            .follow(FIRST, WindowWorkspace::Local)
            .expect("the first window follows this computer's workspace");
        let elsewhere = Rc::new(Elsewhere {
            connections,
            attention,
            owners: RefCell::new(HashMap::from([(HERE.to_owned(), FIRST)])),
            next: Cell::new(FIRST + 1),
            setups,
            updates,
        });
        (elsewhere, openings)
    }

    pub fn controller(&self) -> &Rc<Controller> {
        self.connections.controller()
    }

    /// The window by its id in the OS window, as its owner.
    pub fn owner_of(&self, id: &str) -> Option<Owner> {
        self.owners.borrow().get(id).copied()
    }

    /// A window made for a workspace the OS window didn't hold: it follows it from now.
    pub fn made(&self, id: &str, workspace: WindowWorkspace) -> Result<Owner, String> {
        let owner = self.next.get();
        self.next.set(owner + 1);
        self.connections.follow(owner, workspace)?;
        self.owners.borrow_mut().insert(id.to_owned(), owner);
        Ok(owner)
    }

    /// The OS window closed with every window it held: each workspace elsewhere is let go, its connection with it.
    pub fn windows_closed(&self) {
        let gone: Vec<(String, Owner)> = {
            let mut owners = self.owners.borrow_mut();
            let gone = owners.extract_if(|id, _| id != HERE).collect();
            gone
        };
        for (id, owner) in gone {
            self.attention.forget(&id);
            self.connections.closed(owner);
        }
    }

    /// The person asks to connect a workspace elsewhere again.
    pub fn reconnect(&self, id: &str) {
        self.connections.reconnect(id);
    }

    /// The app quits: no connection is made again.
    pub fn close(&self) {
        self.attention.stop();
        self.updates.stop();
        self.setups.stop();
        self.connections.close();
    }
}

/// The window's id in the OS window for what an opening shows: `here`, or the saved workspace's id.
pub fn id_of(opening: &Opening) -> String {
    opening
        .workspace
        .workspace()
        .map_or_else(|| HERE.to_owned(), |saved| saved.id.clone())
}

/// Another folder's OpenSSH, in a build from source, as the end-to-end specs give a server of their own: never in a
/// release.
fn ssh_tools() -> Option<PathBuf> {
    if cfg!(any(feature = "test-hooks", debug_assertions)) {
        std::env::var_os("ALTHAR_SSH_TOOLS").map(PathBuf::from)
    } else {
        None
    }
}

/// The app's workspaces, as a window's Manage workspaces reaches them (the renderer's `window.althar.workspaces`): for
/// the window it is shown in, by its owner.
pub struct AppWorkspaces {
    pub elsewhere: Rc<Elsewhere>,
    pub owner: Owner,
}

impl AppWorkspaces {
    /// Goes to a workspace, on a project where one is named; why it can't, where it can't be gone to.
    pub fn go(&self, id: &str, project_id: Option<&str>) -> Result<(), String> {
        self.goes(id, project_id, false)
    }

    fn goes(&self, id: &str, project_id: Option<&str>, fresh: bool) -> Result<(), String> {
        let project = project_id.map(|project| serde_json::json!(project));
        self.elsewhere.controller().open(
            self.owner,
            &serde_json::json!(id),
            project.as_ref(),
            Some(&serde_json::json!(fresh)),
            None,
            None,
        )
    }
}

impl althar_window::features::workspaces::manage::WorkspacesHost for AppWorkspaces {
    fn overview(&self) -> Option<althar_client::elsewhere::model::WorkspacesOverview> {
        self.elsewhere.controller().overview().ok()
    }

    fn here(&self) -> Option<althar_client::elsewhere::model::WorkspaceState> {
        Some(self.elsewhere.controller().state(self.owner))
    }

    fn open(&self, id: &str, project_id: Option<&str>) {
        if let Err(why) = self.go(id, project_id) {
            eprintln!("a workspace didn't open: {why}");
        }
    }

    fn open_new(&self, id: &str) {
        if let Err(why) = self.goes(id, None, true) {
            eprintln!("a workspace didn't open on New project: {why}");
        }
    }

    fn enroll_approval_key(&self) -> Option<BoxedLocal<Result<(), String>>> {
        let here = self.elsewhere.controller().state(self.owner).current;
        let id = &here.workspace()?.id;
        Some(self.elsewhere.connections.enroll_approval_key(id))
    }

    fn rename(&self, id: &str, name: &str) -> Result<(), String> {
        self.elsewhere.controller().rename(
            self.owner,
            &serde_json::json!(id),
            &serde_json::json!(name),
        )
    }

    fn forget(&self, id: &str) -> BoxedLocal<Result<(), String>> {
        let connections = self.elsewhere.connections.clone();
        let (owner, id) = (self.owner, serde_json::json!(id));
        Box::pin(async move { connections.forget(owner, &id).await })
    }

    fn restore(&self, id: &str) -> BoxedLocal<Result<(), String>> {
        let connections = self.elsewhere.connections.clone();
        let (owner, id) = (self.owner, serde_json::json!(id));
        Box::pin(async move { connections.restore(owner, &id).await })
    }
}

impl althar_window::features::workspaces::connect::ConnectHost for AppWorkspaces {
    fn inspect(
        &self,
        target: &SetupTarget,
    ) -> BoxedLocal<Result<althar_client::elsewhere::model::CheckedWorkspace, String>> {
        let controller = self.elsewhere.controller().clone();
        let (owner, target) = (self.owner, serde_json::to_value(target).unwrap_or_default());
        Box::pin(async move { controller.inspect(owner, &target).await })
    }

    fn cancel_check(&self) {
        self.elsewhere.controller().cancel(self.owner);
    }

    fn pairing_info(&self, code: &str) -> Result<PairingInfo, String> {
        let code = decode_pairing_code(code).map_err(|error| error.message.clone())?;
        let now = jiff::Timestamp::now().as_millisecond();
        if code.expires_at <= now {
            let said = &words().main.app.workspace_connections;
            return Err(said.code_expired.to_owned());
        }
        Ok(PairingInfo {
            relayed: Some(code.relays.is_some_and(|relays| !relays.is_empty())),
            origin: code.origin,
            workspace_id: code.workspace_id,
            expires_at: code.expires_at,
        })
    }

    fn sets_up(&self) -> bool {
        true
    }

    fn setup(&self) -> Option<WorkspaceSetup> {
        self.elsewhere.setups.now()
    }

    fn hear_setup(&self, told: Weak<dyn Fn()>) {
        self.elsewhere.setups.hear(told);
    }

    fn set_up(&self, target: SetupTarget) -> Result<(), String> {
        self.elsewhere.setups.start(target)
    }

    fn setup_act(&self, action: SetupAction) {
        self.elsewhere.setups.act(action);
    }

    fn wsl(&self, _fresh: bool) -> Option<BoxedLocal<Result<WslLook, String>>> {
        self.elsewhere.setups.wsl()
    }

    fn saved_distros(&self) -> HashSet<String> {
        (self
            .elsewhere
            .controller()
            .list()
            .unwrap_or_default()
            .iter())
        .filter_map(|one| one.wsl().map(|wsl| wsl.distro.clone()))
        .collect()
    }

    fn connect(&self, check_id: &str, name: &str) -> Result<(), String> {
        self.elsewhere.controller().connect(
            self.owner,
            &serde_json::json!(check_id),
            &serde_json::json!(name),
            None,
        )
    }

    fn pair(&self, code: &str, name: &str) -> BoxedLocal<Result<(), String>> {
        let controller = self.elsewhere.controller().clone();
        let (owner, code, name) = (self.owner, serde_json::json!(code), serde_json::json!(name));
        Box::pin(async move { controller.pair(owner, &code, &name).await })
    }
}

impl althar_window::features::workspaces::edit::EditHost for AppWorkspaces {
    fn inspect(
        &self,
        target: &althar_contract::transport::ssh::SshTarget,
    ) -> BoxedLocal<Result<althar_client::elsewhere::model::CheckedWorkspace, String>> {
        let controller = self.elsewhere.controller().clone();
        let (owner, target) = (self.owner, serde_json::to_value(target).unwrap_or_default());
        Box::pin(async move { controller.inspect(owner, &target).await })
    }

    fn change(&self, id: &str, check_id: &str) -> Result<(), String> {
        let (id, check_id) = (serde_json::json!(id), serde_json::json!(check_id));
        self.elsewhere
            .controller()
            .change(self.owner, &id, &check_id)
    }

    fn save(&self, check_id: &str, name: &str) -> Result<(), String> {
        let (check_id, name) = (serde_json::json!(check_id), serde_json::json!(name));
        self.elsewhere
            .controller()
            .save(self.owner, &check_id, &name)
    }
}
