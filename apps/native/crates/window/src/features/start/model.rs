//! The start screen's view model (the renderer's `features/start/useStart.ts`): the agents on this computer, each with its
//! accounts and how each is signed in (ADR-012), and the projects. The first project is the first screen's own
//! (`first_project`). Signing an account in is the accounts' own model (`features::accounts`), which reads the agents from
//! here. An account renamed, moved, signed out or removed shows so at once, and the agents are read again behind it, as
//! the runtime has them: what didn't go through comes back with that read, and the error says why. One signed out or
//! removed offers its agent's models no more, so they are read again too.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use althar_client::reads::{Again, Watch, keys};
use althar_client::{Failed, Pressed, Presses, Workspace, command_id, refusal_of};
use althar_contract::{
    AgentStatus, InstallAgentPayload, Lane, OrderAccountsPayload, ProjectList, ProjectSummary,
    RemoveAccountPayload, RenameAccountPayload, SignIn, SignOutAccountPayload, Status,
    StatusPayload, calls,
};
use futures_lite::future::{BoxedLocal, FutureExt};
use indexmap::IndexMap;

use crate::model::{Scope, State};
use crate::shared::unsent::Unsent;

/// Which way an account moves in its agent's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveTo {
    Up,
    Down,
}

/// An account change as it shows before the runtime says so: each agent as it changes it, and what it changes (an
/// account's name, an agent's order of accounts), which a later change of the same, once kept, takes the place of.
#[derive(Clone)]
struct Change {
    of: String,
    show: Rc<dyn Fn(&mut AgentStatus)>,
}

#[derive(Default)]
struct Inner {
    /// Account changes still waiting for a read after their answer, by press: each drawn over every read of the agents,
    /// so a read begun before one (a recheck as the window got focus) never takes it back.
    held: IndexMap<u64, Change>,
    failed: Option<String>,
    /// An account whose removal couldn't sign it out, which can be removed anyway.
    unremoved: Option<String>,
    install_failed: HashMap<String, String>,
    /// Those pressed to download and not answered yet: each shows as downloading from the press, since the read sent
    /// after it may land before the runtime has started.
    started: HashSet<String>,
    /// How many times the agents were read here: a read that found nothing changed moves it on too.
    checked: u64,
    /// The person asked for them to be looked for again, and they are.
    checking: bool,
}

/// The agents, their accounts, and the projects.
pub struct StartModel {
    workspace: Rc<Workspace>,
    status: Watch<Status>,
    projects: Watch<ProjectList>,
    inner: State<Inner>,
    /// Accounts' names that didn't hold, by account.
    unsent: Unsent,
    presses: Presses,
}

/// Reads the agents again: each asked afresh (`recheckStatus`), or as the runtime last knew them.
fn reload(workspace: &Rc<Workspace>, inner: &State<Inner>, again: bool) -> BoxedLocal<()> {
    let (workspace, inner) = (workspace.clone(), inner.clone());
    async move {
        let read = keys::status();
        let failed = if again {
            let asked = workspace
                .calls()
                .call::<calls::Status>(StatusPayload {
                    recheck: Some(true),
                    ..Default::default()
                })
                .await;
            match asked {
                Ok(status) => {
                    workspace.reads().set::<Status>(&read.key, |_| Some(status));
                    models_again(&workspace);
                    None
                }
                Err(failed) => Some(failed),
            }
        } else {
            workspace.reads().fetch(&read, Lane::Immediate).await.err()
        };
        inner.update(|inner| {
            inner.checked += 1;
            if let Some(failed) = failed {
                inner.failed = Some(failed.words());
            }
        });
    }
    .boxed_local()
}

/// The agents' models again, once their accounts changed.
fn models_again(workspace: &Workspace) {
    workspace
        .reads()
        .invalidate(&keys::models().key, Again::All, Lane::Background);
}

/// Whether what it says of itself stands: signed in where any of its accounts is, as the runtime says it.
fn sign_in_of(agent: &AgentStatus) -> SignIn {
    let any = |state: SignIn| agent.accounts.iter().any(|one| one.sign_in == state);
    if any(SignIn::SignedIn) {
        SignIn::SignedIn
    } else if any(SignIn::Unknown) {
        SignIn::Unknown
    } else {
        SignIn::SignedOut
    }
}

impl StartModel {
    /// `recheck` asks every agent again as the screen opens, rather than trust the runtime's last answer: where the
    /// person signs in, so after they did.
    pub fn new(
        workspace: Rc<Workspace>,
        scope: &Scope,
        shown: bool,
        recheck: bool,
    ) -> Rc<StartModel> {
        let told = |scope: &Scope| {
            let scope = scope.clone();
            move || scope.changed()
        };
        let model = StartModel {
            status: workspace.reads().watch(&keys::status(), shown, told(scope)),
            projects: workspace
                .reads()
                .watch(&keys::projects(), shown, told(scope)),
            inner: State::new(Inner::default(), scope),
            unsent: Unsent::new(scope),
            presses: Presses::new(),
            workspace,
        };
        if recheck {
            model.recheck();
        }
        Rc::new(model)
    }

    pub fn workspace(&self) -> &Rc<Workspace> {
        &self.workspace
    }

    /// The agents, as last read; none until read.
    pub fn status(&self) -> Option<Rc<Status>> {
        self.status.data()
    }

    /// The agents as they stand, with what was pressed and isn't read yet; none until read.
    pub fn agents(&self) -> Option<Vec<AgentStatus>> {
        let status = self.status.data()?;
        let mut agents = status.agents.clone();
        self.inner.read(|inner| {
            for change in inner.held.values() {
                for agent in &mut agents {
                    (change.show)(agent);
                }
            }
            for agent in &mut agents {
                let pressed = inner.started.contains(&agent.id);
                if let Some(download) = agent.download.as_mut().filter(|_| pressed) {
                    download.installing = true;
                }
            }
        });
        Some(agents)
    }

    pub fn agent(&self, agent_id: &str) -> Option<AgentStatus> {
        self.agents()?.into_iter().find(|one| one.id == agent_id)
    }

    /// The projects; none until read.
    pub fn projects(&self) -> Option<Vec<ProjectSummary>> {
        self.projects.data().map(|list| list.projects.clone())
    }

    /// What went wrong, in words: a change that didn't go through, else a read that failed.
    pub fn error(&self) -> Option<String> {
        self.inner
            .read(|inner| inner.failed.clone())
            .or_else(|| self.projects.failed().map(|failed| failed.words()))
            .or_else(|| self.status.failed().map(|failed| failed.words()))
    }

    pub fn set_shown(&self, shown: bool) {
        self.status.set_shown(shown);
        self.projects.set_shown(shown);
    }

    /// Asks each agent again how its accounts are signed in.
    pub fn recheck(&self) {
        let asking = self.rechecking();
        self.inner.scope().detach(asking);
    }

    /// The person asks for them to be looked for again: it says it is looking until it has.
    pub fn check_again(&self) {
        self.inner.update(|inner| inner.checking = true);
        let (asking, inner) = (self.rechecking(), self.inner.clone());
        self.inner.scope().detach(async move {
            asking.await;
            inner.update(|inner| inner.checking = false);
        });
    }

    /// Whether they are being looked for again, as the person asked.
    pub fn checking(&self) -> bool {
        self.inner.get().checking
    }

    /// The same, done once it is read. The projects too, where they couldn't be read.
    pub fn rechecking(&self) -> BoxedLocal<()> {
        self.inner
            .update_if(|inner| std::mem::take(&mut inner.failed).is_some());
        if self.projects.failed().is_some() {
            self.workspace
                .reads()
                .refetch(&keys::projects().key, Lane::Immediate);
        }
        reload(&self.workspace, &self.inner, true)
    }

    /// How many times the agents were read here: what a sign-in in Terminal waits to move.
    pub fn checked(&self) -> u64 {
        self.inner.get().checked
    }

    /// Why each agent's last download didn't finish, by its id.
    pub fn install_failed(&self, agent_id: &str) -> Option<String> {
        self.inner.get().install_failed.get(agent_id).cloned()
    }

    /// An account whose removal couldn't sign it out, which can be removed anyway; none when there's none.
    pub fn unremoved(&self) -> Option<String> {
        self.inner.get().unremoved.clone()
    }

    /// Downloads an agent Althar can fetch, then asks the agents again; its row says it downloads from the press until
    /// the download is answered.
    pub fn install(&self, agent_id: &str) {
        self.inner.update(|inner| {
            inner.install_failed.remove(agent_id);
            inner.started.insert(agent_id.to_owned());
        });
        let done = self
            .workspace
            .calls()
            .call::<calls::InstallAgent>(InstallAgentPayload {
                agent_id: agent_id.to_owned(),
                command_id: command_id(),
                ..Default::default()
            });
        let first = reload(&self.workspace, &self.inner, false);
        let last = reload(&self.workspace, &self.inner, true);
        let (inner, agent_id) = (self.inner.clone(), agent_id.to_owned());
        self.inner.scope().detach(async move {
            // The first read is waited for before the last, so it can never land after it and say the agent still
            // downloads.
            let (done, ()) = futures_lite::future::zip(done, first).await;
            if let Err(failed) = done {
                inner.update(|inner| {
                    inner
                        .install_failed
                        .insert(agent_id.clone(), failed.words());
                });
            }
            last.await;
            inner.update(|inner| {
                inner.started.remove(&agent_id);
            });
        });
    }

    /// Runs an account change, shown first as it will be, says what went wrong if it did, and shows the agents as they are
    /// after it.
    fn changing(
        &self,
        change: Option<Change>,
        send: BoxedLocal<Result<(), Failed>>,
        refused: impl FnOnce(&mut Inner, &Failed) + 'static,
        kept: impl FnOnce(&Workspace) + 'static,
    ) {
        let of = change.as_ref().map(|change| change.of.clone());
        let (showing, failing, keeping) =
            (self.inner.clone(), self.inner.clone(), self.inner.clone());
        let (after_failed, after_kept) = (self.workspace.clone(), self.workspace.clone());
        let pressed = Pressed::new(
            move |press| {
                showing.update(|inner| {
                    inner.failed = None;
                    if let Some(change) = change {
                        inner.held.insert(press, change);
                    }
                });
            },
            send,
            move |failed: Failed, press| {
                let words = failed.words();
                failing.update(|inner| {
                    refused(inner, &failed);
                    inner.failed = Some(words);
                });
                // Failed, only its own goes, once the agents are read as they are.
                let (inner, reading) = (failing.clone(), reload(&after_failed, &failing, false));
                failing.scope().detach(async move {
                    reading.await;
                    inner.update_if(|inner| inner.held.shift_remove(&press).is_some());
                });
            },
        )
        .kept(move |(), press| {
            kept(&after_kept);
            // Read after the answer: what it shows from here is the runtime's. Kept, it also takes the place of every
            // earlier change of its account still waiting, which would otherwise show again over it.
            let (inner, reading) = (keeping.clone(), reload(&after_kept, &keeping, false));
            keeping.scope().detach(async move {
                reading.await;
                inner.update_if(|inner| {
                    let before = inner.held.len();
                    inner.held.retain(|one, it| {
                        *one != press && (*one > press || Some(&it.of) != of.as_ref())
                    });
                    before != inner.held.len()
                });
            });
        });
        self.presses
            .press(self.workspace.runtime().spawn.as_ref(), pressed);
    }

    pub fn rename_account(&self, account_id: &str, name: &str) {
        let (id, named) = (account_id.to_owned(), name.to_owned());
        let sending = self.unsent.say(account_id, name);
        let send = self
            .workspace
            .calls()
            .call::<calls::RenameAccount>(RenameAccountPayload {
                account_id: id.clone(),
                name: named.clone(),
                command_id: command_id(),
                ..Default::default()
            });
        self.changing(
            Some(Change {
                of: format!("name {id}"),
                show: Rc::new(move |agent| {
                    for account in agent.accounts.iter_mut().filter(|one| one.id == id) {
                        account.name.clone_from(&named);
                    }
                }),
            }),
            send,
            move |_, _| sending.went(false),
            |_| {},
        );
    }

    /// The name the person gave an account that didn't go through, to rename it from.
    pub fn name_unsent(&self, account_id: &str) -> Option<String> {
        self.unsent.of(account_id)
    }

    /// Moves an account in its agent's order: the models follow it (the first's own first), so they are read again.
    pub fn move_account(&self, agent_id: &str, account_id: &str, to: MoveTo) {
        let mut ids: Vec<String> = self
            .agent(agent_id)
            .map(|agent| agent.accounts.into_iter().map(|one| one.id).collect())
            .unwrap_or_default();
        let Some(at) = ids.iter().position(|id| id == account_id) else {
            return;
        };
        let moved = ids.remove(at);
        let next = match to {
            MoveTo::Up => at.saturating_sub(1),
            MoveTo::Down => (at + 1).min(ids.len()),
        };
        ids.insert(next, moved);
        let send = self
            .workspace
            .calls()
            .call::<calls::OrderAccounts>(OrderAccountsPayload {
                account_ids: ids.clone(),
                agent_id: agent_id.to_owned(),
                command_id: command_id(),
                ..Default::default()
            });
        let agent_id = agent_id.to_owned();
        self.changing(
            Some(Change {
                of: format!("order {agent_id}"),
                show: Rc::new(move |agent| {
                    if agent.id == agent_id {
                        agent
                            .accounts
                            .sort_by_key(|one| ids.iter().position(|id| *id == one.id));
                        agent.accounts.retain(|one| ids.contains(&one.id));
                    }
                }),
            }),
            send,
            |_, _| {},
            models_again,
        );
    }

    pub fn remove_account(&self, account_id: &str) {
        self.inner
            .update_if(|inner| inner.unremoved.take().is_some());
        let id = account_id.to_owned();
        let send = self.removal(account_id, None);
        let (gone, refused) = (id.clone(), id.clone());
        self.changing(
            Some(Change {
                of: format!("removed {id}"),
                show: Rc::new(move |agent| agent.accounts.retain(|one| one.id != gone)),
            }),
            send,
            move |inner, failed| {
                if refusal_of(failed.error())
                    .is_some_and(|refused| refused.is("SignOutFailed", &[]))
                {
                    inner.unremoved = Some(refused);
                }
            },
            models_again,
        );
    }

    fn removal(&self, account_id: &str, anyway: Option<bool>) -> BoxedLocal<Result<(), Failed>> {
        self.workspace
            .calls()
            .call::<calls::RemoveAccount>(RemoveAccountPayload {
                account_id: account_id.to_owned(),
                anyway,
                command_id: command_id(),
                ..Default::default()
            })
    }

    /// Removes the account whose sign-out didn't work all the same. Not instant yet, as in the renderer: the account goes
    /// once the runtime has removed it and it is read again.
    pub fn remove_anyway(&self) {
        let Some(id) = self.unremoved() else { return };
        let send = self.removal(&id, Some(true));
        let inner = self.inner.clone();
        self.changing(
            None,
            send,
            |_, _| {},
            move |workspace| {
                inner.update(|inner| inner.unremoved = None);
                models_again(workspace);
            },
        );
    }

    /// Signs an account out, shown signed out at once: the usual folder's too, which signs the agent's own command out.
    pub fn sign_out_account(&self, account_id: &str) {
        let id = account_id.to_owned();
        let send = self
            .workspace
            .calls()
            .call::<calls::SignOutAccount>(SignOutAccountPayload {
                account_id: id.clone(),
                command_id: command_id(),
                ..Default::default()
            });
        self.changing(
            Some(Change {
                of: format!("signed out {id}"),
                show: Rc::new(move |agent| {
                    let Some(account) = agent.accounts.iter_mut().find(|one| one.id == id) else {
                        return;
                    };
                    account.sign_in = SignIn::SignedOut;
                    account.out_until = None;
                    agent.sign_in = sign_in_of(agent);
                }),
            }),
            send,
            |_, _| {},
            models_again,
        );
    }
}
