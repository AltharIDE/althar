//! The folders a project is made of, asked of the computer its workspace is on (the renderer's `foldersOnWorkspace`). On
//! this computer's, the host finds repositories, grants what is picked or dropped, and says where a clone goes. A window on
//! another computer's makes a project from what that workspace finds on its own disk: its repositories, each by a grant the
//! workspace made, which is the id it's found by, and the place a clone or a new repository goes. There is no folder picker
//! there, and nothing dropped from this computer is on it.

use std::path::PathBuf;
use std::rc::Rc;

use althar_client::{Failed, HERE, Workspace};
use althar_contract::{WorkspaceFolders, calls};
use futures_lite::future::{BoxedLocal, FutureExt as _};

use crate::host::{ClonePlace, FoundRepositories, FoundRepository, Hosted};

#[derive(Clone)]
pub struct Folders {
    host: Hosted,
    /// The workspace, where it is another computer's.
    there: Option<Rc<Workspace>>,
}

async fn asked(there: Rc<Workspace>) -> Result<WorkspaceFolders, Failed> {
    there
        .calls()
        .call::<calls::FindWorkspaceFolders>(Default::default())
        .await
}

fn place_of(found: WorkspaceFolders) -> ClonePlace {
    ClonePlace {
        grant: found.place.grant,
        place: found.place.r#where,
    }
}

impl Folders {
    pub fn of(workspace: &Rc<Workspace>, host: Hosted) -> Folders {
        Folders {
            host,
            there: (workspace.id != HERE).then(|| workspace.clone()),
        }
    }

    /// Whether they are another computer's.
    pub fn elsewhere(&self) -> bool {
        self.there.is_some()
    }

    /// Whether the workspace can say: one from before windows made projects there can't, and isn't asked.
    pub fn can_say(&self) -> bool {
        (self.there.as_ref()).is_none_or(|there| there.calls().can_call("FindWorkspaceFolders"))
    }

    fn asks(&self) -> Option<Rc<Workspace>> {
        self.there.clone().filter(|_| self.can_say())
    }

    /// The repositories where people keep code; none where it couldn't look.
    pub fn find(&self) -> BoxedLocal<Option<FoundRepositories>> {
        if self.there.is_none() {
            return self.host.find_repositories();
        }
        let asks = self.asks();
        async move {
            let Some(there) = asks else {
                return Some(FoundRepositories::default());
            };
            let found = asked(there).await.ok()?;
            Some(FoundRepositories {
                looked_in: found.looked_in,
                repositories: (found.repositories.into_iter())
                    .map(|one| FoundRepository {
                        id: one.grant,
                        name: one.name,
                        place: one.r#where,
                        branch: one.branch,
                        worked: one.worked.get() as i64,
                    })
                    .collect(),
            })
        }
        .boxed_local()
    }

    /// A grant for one found, by its id: on another computer's workspace, the id is the grant.
    pub fn grant_found(&self, id: &str) -> BoxedLocal<Option<String>> {
        match self.there {
            None => self.host.grant_found(id),
            Some(_) => {
                let grant = Some(id.to_owned());
                async { grant }.boxed_local()
            }
        }
    }

    fn place(&self) -> BoxedLocal<Option<ClonePlace>> {
        let asks = self.asks();
        async move { asked(asks?).await.ok().map(place_of) }.boxed_local()
    }

    /// Where a clone goes unless the person chooses.
    pub fn clone_place(&self) -> BoxedLocal<Option<ClonePlace>> {
        match self.there {
            None => self.host.clone_place(),
            Some(_) => self.place(),
        }
    }

    /// Another place for a clone, which only this computer's picker asks for.
    pub fn pick_clone_place(&self) -> BoxedLocal<Option<ClonePlace>> {
        match self.there {
            None => self.host.pick_clone_place(),
            Some(_) => self.place(),
        }
    }

    /// Where a new repository named `name` goes; none where the person cancels. Another computer's workspace can fail to say.
    pub fn pick_place(&self, name: &str) -> BoxedLocal<Result<Option<String>, Failed>> {
        if self.there.is_none() {
            let picked = self.host.pick_place(name);
            return async move { Ok(picked.await) }.boxed_local();
        }
        let asks = self.asks();
        async move {
            match asks {
                Some(there) => Ok(Some(asked(there).await?.place.grant)),
                None => Ok(None),
            }
        }
        .boxed_local()
    }

    /// Folders from the system's picker: none of another computer's.
    pub fn pick(&self) -> BoxedLocal<Vec<String>> {
        match self.there {
            None => self.host.pick_folders(),
            Some(_) => async { Vec::new() }.boxed_local(),
        }
    }

    /// A grant for a folder dropped on the window: nothing dropped is on another computer.
    pub fn grant_dropped(&self, path: PathBuf) -> BoxedLocal<Option<String>> {
        match self.there {
            None => self.host.grant_dropped(path),
            Some(_) => async { None }.boxed_local(),
        }
    }
}
