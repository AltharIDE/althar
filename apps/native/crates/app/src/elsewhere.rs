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
//! with no local runtime. The
//! person's Althar account, which dials through the relay, is still the runtime's: a paired workspace is dialed at its
//! own address alone until the app holds that session too.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use althar_client::elsewhere::connections::{self, Connections};
use althar_client::elsewhere::controller::{self, Controller, Opening, Owner};
use althar_client::elsewhere::model::WindowWorkspace;
use althar_client::elsewhere::pairing::{Pairing, pairer};
use althar_client::elsewhere::ports::{Keys, Transports};
use althar_client::elsewhere::store::SavedWorkspaces;
use althar_client::{HERE, Workspaces};
use althar_shell::workspaces::transports::ShellTransports;
use althar_store::sync::{Options, Pages, Runtime};
use althar_words::words;

use crate::keys::ThreadedKeys;

/// How many items a page of a thread reads, as this computer's workspace reads them.
const ITEMS_PAGE: i64 = 100;

fn unopened() -> String {
    words().main.app.workspace_connections.could_not_start.to_owned()
}

/// This computer's name, as a workspace it pairs with lists the device: its host name, 120 characters at most.
fn computer_name() -> String {
    #[cfg(unix)]
    {
        let mut name = [0u8; 256];
        // SAFETY: the buffer is as long as said; gethostname NUL-terminates what fits.
        if unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len()) } == 0 {
            let end = name.iter().position(|byte| *byte == 0).unwrap_or(name.len());
            let name: String = String::from_utf8_lossy(&name[..end]).chars().take(120).collect();
            if !name.is_empty() {
                return name;
            }
        }
    }
    words().main.app.workspace_connections.computer_name.to_owned()
}

/// The workspaces elsewhere, as the app has them.
pub struct Elsewhere {
    pub connections: Rc<Connections>,
    /// Each window the OS window holds, by its id there (`here`, or the saved workspace's id), as its owner.
    owners: RefCell<HashMap<String, Owner>>,
    next: Cell<Owner>,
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
    ) -> (Rc<Elsewhere>, async_channel::Receiver<Opening>) {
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
        let keys: Rc<dyn Keys> = Rc::new(ThreadedKeys::start(profile.to_owned(), window.to_owned()));
        let saved = Rc::new(SavedWorkspaces::new(profile));
        options.pair = Some(pairer(Pairing {
            keys: keys.clone(),
            transports: transports.clone(),
            used: Rc::new(move || Ok(saved.list()?.into_iter().map(|one| one.id).collect())),
            computer_name: computer_name(),
            now,
        }));
        let controller = Controller::new(options);
        let connections = Connections::new(connections::Options {
            controller,
            workspaces,
            transports,
            keys,
            relayed: Rc::new(|| false),
            runtime,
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
            owners: RefCell::new(HashMap::from([(HERE.to_owned(), FIRST)])),
            next: Cell::new(FIRST + 1),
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

    /// The person asks to connect a workspace elsewhere again.
    pub fn reconnect(&self, id: &str) {
        self.connections.reconnect(id);
    }

    /// The app quits: no connection is made again.
    pub fn close(&self) {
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
