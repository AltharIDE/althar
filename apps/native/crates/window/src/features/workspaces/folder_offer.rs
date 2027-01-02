//! A folder chosen on this PC that is in a WSL distro, answered where it was chosen, on New project (the renderer's
//! `WslFolderOffer.tsx`): its code is in Linux, so its project belongs in the distro, where tasks, git and terminals run
//! beside it, not here through Windows' file share. Where the distro is a workspace already, its window opens on New
//! project with the folder in it; where it isn't, Althar sets it up first, its steps here in the offer's place (the same
//! run Connect a workspace shows), then opens it so. Or another folder, or this one kept on this PC after all.

use std::rc::Rc;

use althar_client::elsewhere::model::{SetupPhase, WslFolder};
use althar_words::words;

use super::connect::{Act, Connect, ConnectHost, Stage, WslAction, is_of, same_distro};
use super::setup::SetupView;
use crate::model::{Scope, State};

/// The offer.
pub struct FolderOffer {
    pub folder: WslFolder,
    connect: Rc<Connect>,
    host: Rc<dyn ConnectHost>,
    /// Why the distro's window didn't open.
    problem: State<Option<String>>,
    done: Rc<dyn Fn()>,
}

/// The offer as it stands.
pub struct Offered {
    /// The distro, as WSL names it.
    pub name: String,
    /// It is a workspace already.
    pub saved: bool,
    /// Its setup, where one runs or waits: its steps stand in the offer's place.
    pub setup: Option<SetupView>,
    /// Another setup is under way, of this server or distro: it is said, and the offer waits.
    pub elsewhere: Option<String>,
    /// It is on WSL 1, which a workspace can't be.
    pub version_one: bool,
    pub problem: Option<String>,
    pub act: Option<Act>,
    /// Something is under way: neither another folder nor keeping this one here is offered.
    pub busy: bool,
}

impl FolderOffer {
    /// `done`: its window is open, on New project with the folder.
    pub fn new(
        host: Rc<dyn ConnectHost>,
        folder: WslFolder,
        done: impl Fn() + 'static,
        scope: &Scope,
    ) -> FolderOffer {
        let done: Rc<dyn Fn()> = Rc::new(done);
        let opened = done.clone();
        FolderOffer {
            connect: Connect::for_folder(host.clone(), folder.clone(), move || opened(), scope),
            folder,
            host,
            problem: State::new(None, scope),
            done,
        }
    }

    pub fn shown(&self) -> Offered {
        let t = &words().app.connections.wsl.folder;
        let (wsl, stage) = (self.connect.wsl(), self.connect.stage());
        let distro = (wsl.distros().iter())
            .find(|one| same_distro(&one.name, &self.folder.distro))
            .cloned();
        let name = (distro.as_ref()).map_or(&self.folder.distro, |one| &one.name);
        let saved = self.host.workspace_in(name).is_some();
        let standing = self.connect.standing();
        let ours = (standing.as_ref()).is_some_and(|one| is_of(&one.target, name));
        let setup = self.connect.setup();
        let elsewhere = (standing.is_some() && !ours).then(|| setup.target.clone());
        let opening = matches!(
            stage,
            Stage::Checking | Stage::Connecting | Stage::Connected
        );
        let running = ours
            && matches!(
                setup.phase,
                Some(SetupPhase::Running | SetupPhase::Reconnecting)
            );
        let act = if elsewhere.is_some() {
            None
        } else if opening {
            Some(Act {
                label: t.opening(name),
                disabled: true,
                busy: true,
                signal: true,
            })
        } else if ours {
            self.connect.footer(&setup).main
        } else {
            let ready = matches!(wsl.action(), Some(WslAction::SetUp | WslAction::Start))
                && (wsl.picked.as_ref()).is_some_and(|picked| picked.name == *name);
            Some(Act {
                label: if saved { t.open(name) } else { t.set_up(name) },
                disabled: !saved && !ready,
                busy: false,
                signal: true,
            })
        };
        let problem = self.problem.get().clone();
        Offered {
            name: name.clone(),
            saved,
            elsewhere,
            version_one: !ours && !saved && distro.is_some_and(|one| one.version == 1),
            problem: problem.or_else(|| {
                let refused = || self.connect.refused().or_else(|| self.connect.problem());
                (!ours).then(refused).flatten()
            }),
            act,
            busy: opening || running,
            setup: ours.then_some(setup),
        }
    }

    /// The offer's button: the distro's window opened, the distro set up, or its setup gone on with.
    pub fn act(&self) {
        let shown = self.shown();
        if shown.setup.is_some() || !shown.saved {
            return self.connect.submit();
        }
        let Some(id) = self.host.workspace_in(&shown.name) else {
            return;
        };
        match self.host.open_with(&id, &self.folder.id) {
            Ok(()) => (self.done)(),
            Err(why) => self.problem.set(Some(why)),
        }
    }

    /// Another folder is asked for in its place: a setup of its distro that waits on the person goes.
    pub fn let_go(&self) {
        let shown = self.shown();
        if shown.setup.is_some() && !shown.busy {
            self.connect.dismiss();
        }
    }

    /// The person left: a check under way is called off.
    pub fn closed(&self) {
        self.connect.closed();
    }
}
