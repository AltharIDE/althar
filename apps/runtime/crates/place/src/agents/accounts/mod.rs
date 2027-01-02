//! Several accounts per agent (ADR-012, docs/architecture/03; packages/runtime/src/agents/accounts/accounts.ts): each one
//! sign-in of an agent, kept by the agent in a folder of its own, its home. The agent's usual folder is its first account,
//! made the first time the agent is asked for. Althar points the agent at a home through its environment and never opens
//! what the agent keeps there: a home it makes gets the person's settings linked in and the agent's own sign-in opened in
//! it, and one another tool made is adopted as it is.

pub mod copilot;
pub mod ending;
mod homes;
mod host;
mod kept;
pub mod limits;
pub mod sign_ins;
pub mod signing_in;
pub mod usage;

pub use homes::line_with;
pub use host::sign_in_host;
pub use kept::{Account, USUAL};

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use althar_agents::paths::join;
use althar_agents::processes::remove_fully;
use althar_agents::programs::version::{major_of, version_said};
use althar_agents::registry::{Accounts as Has, Agent};
use althar_agents::sign_in::sign_out;
use althar_agents::system::{System, Variables};
use althar_domain::kinds;
use althar_kit::errors::{AccountRefusal, ErrorCode};
use althar_kit::js;
use althar_record::{Cause, Writing, fields, set, sql};
use althar_rt_store::device::this_device;
use althar_rt_store::{ActError, Lane, ReadError};

use self::homes::{is_folder, kept_in, link, make, quoted, real, right_under};
use self::kept::{Making, host_key};
use super::{Base, off_thread};

/// A folder a known switcher keeps an account in, not yet an account here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The folder.
    pub path: String,
    /// What it is called there, as a name for the account.
    pub name: String,
    /// The switcher that keeps it.
    pub tool: String,
}

/// An account to add.
#[derive(Clone, Debug)]
pub struct Add {
    /// The agent's.
    pub agent_id: String,
    /// What the person calls it.
    pub name: String,
    /// The folder another tool keeps it in; none for one Althar makes.
    pub folder: Option<String>,
}

/// The key a sign-in's warning put aside is kept under, for an account.
pub(crate) fn warned_key(account_id: &str) -> String {
    format!("sign_in_ending:{account_id}")
}

fn refused(why: AccountRefusal) -> ActError {
    ErrorCode::AccountRefused { why }.into()
}

/// The agent didn't sign an account out, so it stays: the line that signs it out by hand.
fn staying(line: String) -> ActError {
    let line = Some(line);
    ErrorCode::SignOutFailed {
        staying: true,
        line,
    }
    .into()
}

/// The agent didn't sign an account about to be removed out, so it and its folder stay.
fn sign_out_failed() -> ActError {
    let words = format!(
        "Couldn't sign this account out. Try again, or remove it anyway: its sign-in may stay on {}.",
        this_device()
    );
    let code = ErrorCode::SignOutFailed {
        staying: false,
        line: None,
    };
    ActError::Said {
        code: Box::new(code),
        words,
    }
}

/// Copilot's own sign-in of an account, which Althar keeps itself: let go of with the account.
pub trait ForgetsSignIn: Send + Sync {
    /// Forgets it; false where it couldn't be.
    fn forget(&self, account_id: &str) -> futures_util::future::BoxFuture<'_, bool>;
}

/// The accounts of every agent on this device. Cloning it shares it.
#[derive(Clone)]
pub struct Accounts {
    base: Base,
    native: Arc<dyn ForgetsSignIn>,
    cause: Option<Cause>,
}

impl Accounts {
    /// Those on `base`, a native agent's sign-ins kept by `native`.
    pub fn new(base: Base, native: Arc<dyn ForgetsSignIn>) -> Self {
        Self {
            base,
            native,
            cause: None,
        }
    }

    /// The same, what is written through it caused by a command being answered.
    #[must_use]
    pub fn caused(&self, cause: Cause) -> Self {
        Self {
            cause: Some(cause),
            ..self.clone()
        }
    }

    async fn write<T: Send + 'static>(
        &self,
        write: impl FnOnce(&Writing<'_>) -> Result<T, ActError> + Send + 'static,
    ) -> Result<T, ActError> {
        self.base.ledger.write(self.cause.clone(), write).await
    }

    /// What reads and makes the accounts of an agent.
    fn making(&self, agent_id: &str) -> Making {
        let agent = self.base.agents.find(agent_id);
        Making::new(&self.base, agent_id, agent)
    }

    pub(crate) fn usual_of(&self, agent: &Agent) -> String {
        let computer = &self.base.computer;
        agent.home.usual(computer, &computer.env, &computer.home)
    }

    fn system(&self) -> System {
        self.base.computer.system
    }

    /// An agent's accounts on this device, in the person's order, its usual one made if it has none.
    ///
    /// They are read with no lock of their own. What is to be made is looked at again and made in one transaction, which
    /// the writer runs one at a time: of two first reads at once (the plan usage reader's and a session's, as the runtime
    /// starts), the second finds what the first made, and makes nothing.
    pub async fn of(&self, agent_id: &str) -> Result<Vec<Account>, ActError> {
        let making = self.making(agent_id);
        let read = making.clone();
        let known = self.base.reads.run(Lane::Interactive, move |connection| {
            let known = read.rows(connection)?;
            Ok((!read.to_make(connection, &known)?).then_some(known))
        });
        match known.await? {
            Some(known) => Ok(known),
            None => self.write(move |writing| making.made(writing)).await,
        }
    }

    /// One, by its id.
    pub async fn get(&self, account_id: &str) -> Result<Account, ActError> {
        let (base, id) = (self.base.clone(), account_id.to_owned());
        let get = move |connection: &rusqlite::Connection| match kept::one(&base, connection, &id)?
        {
            Some(account) => Ok(account),
            None => Err(ReadError::not_found("account", id)),
        };
        Ok(self.base.reads.run(Lane::Interactive, get).await?)
    }

    /// The folder its agent's sign-ins are kept in here where that isn't its usual one: under Althar's own.
    fn under_root(&self, name: &str) -> Option<String> {
        let root = self.base.roots.accounts.as_deref()?;
        Some(join(self.system(), &[root, name]))
    }

    /// The profile's folder a usual account is kept in where its agent runs out on the device: the device's own CLI can't
    /// see the Flatpak's fresh home (Claude Code's), so both it and the bundled agent are pointed at that same folder.
    fn on_device(&self, agent: &Agent) -> Option<String> {
        self.base.computer.flatpak()?;
        self.under_root(agent.strategy.usual_on_device.as_deref()?)
    }

    /// What points the agent at the account's home: nothing for its usual folder.
    pub fn env(&self, account: &Account) -> Variables {
        let Some(agent) = self.base.agents.find(&account.agent_id) else {
            return Variables::none();
        };
        if agent.native.is_some() {
            return [("ALTHAR_COPILOT_ACCOUNT", account.id.as_str())]
                .into_iter()
                .collect();
        }
        let mut env = Variables::none();
        if let Some(hosted) = &agent.strategy.sign_in_host
            && let Some(host) = account.sign_in_host.as_deref().and_then(sign_in_host)
        {
            for name in &hosted.variables {
                env.set(name.as_str(), host.as_str());
            }
        }
        let home = match &account.home {
            Some(home) => Some(home.clone()),
            None if agent.home.managed == Some(true) => {
                let own = self.under_root(&format!("{}-usual", account.agent_id));
                Some(own.unwrap_or_else(|| self.usual_of(&agent)))
            }
            None => match self.on_device(&agent) {
                None => None,
                Some(home) => {
                    return [(agent.home.variable.as_str(), home.as_str())]
                        .into_iter()
                        .collect();
                }
            },
        };
        if let Some(home) = home {
            env.set(agent.home.variable.as_str(), home);
        }
        env
    }

    /// The folder of an account Althar made, where it is still under the runtime's own: never one another tool made.
    fn made_here(&self, account: &Account) -> Option<String> {
        let root = self.base.roots.accounts.as_deref()?;
        let home = account.home.as_deref()?;
        let made = account.adopted_from.is_none() && right_under(self.system(), root, home);
        made.then(|| home.to_owned())
    }

    /// Readies a home Althar made for a session: what came to the usual folder since is linked in too.
    pub async fn prepare(&self, account: &Account) {
        let Some(agent) = self.base.agents.find(&account.agent_id) else {
            return;
        };
        let usual = self.usual_of(&agent);
        let made = self.made_here(account);
        let of_its_own = account.home.is_none() && agent.home.managed == Some(true);
        let env = self.env(account);
        let managed = of_its_own
            .then(|| env.get(&agent.home.variable).map(str::to_owned))
            .flatten();
        let on_device = (made.is_none() && account.home.is_none())
            .then(|| self.on_device(&agent))
            .flatten();
        if made.is_none() && managed.is_none() && on_device.is_none() {
            return;
        }
        off_thread(move || {
            for home in managed.iter().chain(&on_device) {
                if let Err(error) = make(home) {
                    tracing::warn!(agent = agent.id, error = %error, "An account's folder couldn't be made");
                }
            }
            if let Some(home) = made.or(on_device) {
                link(&agent, &usual, &home);
            }
        })
        .await;
    }

    /// Folders known switchers keep the agent's accounts in that aren't accounts here yet.
    pub async fn found(&self, agent_id: &str) -> Result<Vec<Found>, ActError> {
        let Some(agent) = self.base.agents.find(agent_id) else {
            return Ok(Vec::new());
        };
        let making = self.making(agent_id);
        let removed = self
            .base
            .reads
            .run(Lane::Interactive, move |connection| {
                Ok(making.removed_usual(connection)?.is_some())
            })
            .await?;
        let accounts = self.of(agent_id).await?;
        let usual = self.usual_of(&agent);
        let computer = self.base.computer.clone();
        let look = move || {
            let mut taken: HashSet<String> = accounts
                .iter()
                .filter_map(|account| account.home.as_deref())
                .map(real)
                .collect();
            let mut seen = Vec::new();
            if !removed {
                taken.insert(real(&usual));
            } else if is_folder(&usual) {
                // Its usual folder's account, removed, is one to add back: the agent's own sign-in, as its own command uses it.
                seen.push(Found {
                    path: usual,
                    name: USUAL.to_owned(),
                    tool: agent.name.clone(),
                });
            }
            // Where switchers people use keep the agent's accounts, by its strategy: read by name only. Swapping switchers
            // keep no such folders, and rotating ones work inside a single home (docs/architecture/03).
            let places = agent
                .strategy
                .switchers(&computer, &computer.env, &computer.home);
            for kept in places
                .iter()
                .flat_map(|place| kept_in(computer.system, place))
            {
                if taken.insert(real(&kept.path)) {
                    let (path, name, tool) = (kept.path, kept.name, kept.tool);
                    seen.push(Found { path, name, tool });
                }
            }
            seen
        };
        Ok(off_thread(look).await)
    }

    /// Adds an account: in the folder given, as another tool made it, or in a home Althar makes.
    pub async fn add(&self, input: Add) -> Result<Account, ActError> {
        let agent = self.base.agents.get(&input.agent_id)?;
        let accounts = self.of(&agent.id).await?;
        let making = self.making(&agent.id);
        let usual_folder = self.usual_of(&agent);
        let folder = match input.folder {
            None => None,
            Some(path) => {
                let homes: Vec<String> = accounts
                    .iter()
                    .filter_map(|account| account.home.clone())
                    .collect();
                let look = move || Folder {
                    usual: real(&path) == real(&usual_folder),
                    there: is_folder(&path),
                    taken: homes.iter().any(|home| real(home) == real(&path)),
                    path,
                };
                Some(off_thread(look).await)
            }
        };
        let one = agent.home.accounts == Some(Has::One);
        let usual = folder.as_ref().is_some_and(|folder| folder.usual);
        // The usual folder's account the person removed comes back as it was: chosen by its folder, or added to an agent whose
        // sign-in isn't kept in a folder of its own, which has that one account or none.
        if usual || (one && accounts.is_empty()) {
            let making = making.clone();
            if let Some(back) = self
                .write(move |writing| making.restore_usual(writing))
                .await?
            {
                return Ok(back);
            }
        }
        // Its sign-in isn't kept in a folder, so a second account would sign the first out (the registry's `home.accounts`).
        if one {
            return Err(refused(AccountRefusal::One));
        }
        let name = named(&input.name)?;
        match folder {
            Some(folder) => self.adopt(making, name, folder).await,
            None => self.make_one(&agent, making, name).await,
        }
    }

    async fn adopt(
        &self,
        making: Making,
        name: String,
        folder: Folder,
    ) -> Result<Account, ActError> {
        if !folder.there {
            return Err(refused(AccountRefusal::NotAFolder));
        }
        if folder.usual {
            return Err(refused(AccountRefusal::Usual));
        }
        if folder.taken {
            return Err(refused(AccountRefusal::Taken));
        }
        let places = self.found(&making.agent_id).await?;
        let path = folder.path.clone();
        let tool = off_thread(move || {
            let mut places = places.into_iter();
            places.find(|place| real(&place.path) == real(&path))
        })
        .await
        .map_or_else(|| "a folder you chose".to_owned(), |place| place.tool);
        self.write(move |writing| {
            let home = folder.path;
            let account = making.insert(writing, &name, Some(&home), Some(&tool))?;
            let payload = fields! { "agentId" => &account.agent_id, "name" => name, "home" => home, "tool" => tool };
            making.record(writing, &account.id, "agent_account.adopted", 1, payload)?;
            Ok(account)
        })
        .await
    }

    async fn make_one(
        &self,
        agent: &Arc<Agent>,
        making: Making,
        name: String,
    ) -> Result<Account, ActError> {
        // Named by the account, so it never moves: Claude Code ties its sign-in to the folder's path.
        let id = self.base.ledger.making().id::<kinds::AgentAccount>()?;
        let home = self
            .under_root(&id)
            .ok_or_else(|| refused(AccountRefusal::NoRoom))?;
        let (agent, usual, at) = (agent.clone(), self.usual_of(agent), home.clone());
        let made = off_thread(move || {
            make(&at)?;
            link(&agent, &usual, &at);
            Ok::<(), std::io::Error>(())
        });
        made.await
            .map_err(|error| ReadError::unreadable("a new account's folder", error))?;
        self.write(move |writing| {
            let account = making.insert(writing, &name, Some(&home), None)?;
            let payload =
                fields! { "agentId" => &account.agent_id, "name" => name, "home" => home };
            making.record(writing, &account.id, "agent_account.added", 1, payload)?;
            Ok(account)
        })
        .await
    }

    /// Calls it something else.
    pub async fn rename(&self, account_id: &str, name: &str) -> Result<(), ActError> {
        let account = self.get(account_id).await?;
        let name = named(name)?;
        if name == account.name {
            return Ok(());
        }
        let making = self.making(&account.agent_id);
        self.write(move |writing| {
            let set = set!("agent_accounts"; "name" => name.clone());
            let revision = writing.change(&account.id, &set)?;
            let payload = fields! { "name" => name };
            making.record(
                writing,
                &account.id,
                "agent_account.renamed",
                revision,
                payload,
            )
        })
        .await
    }

    /// Stops using an account. One in a folder Althar made is signed out with the agent's own tool and its folder deleted;
    /// one another tool made stays as it is, signed in, that tool's; the usual folder's stays the agent's own, signed in for
    /// its own command, and isn't made again until the person adds it back from its folder. `anyway`, as when the agent's
    /// tool is gone, the folder goes even where its sign-out didn't happen.
    pub async fn remove(&self, account_id: &str, anyway: bool) -> Result<(), ActError> {
        let mut account = self.get(account_id).await?;
        let agent = self.base.agents.find(&account.agent_id);
        let native = agent.as_ref().is_some_and(|agent| agent.native.is_some());
        if account.home.is_none() && native {
            self.of(&account.agent_id).await?;
            account = self.get(account_id).await?;
        }
        let making = self.making(&account.agent_id);
        if account.home.is_none() {
            // The usual folder is the agent's own, which its own command signs in with too: Althar stops using it, and leaves
            // the folder and its sign-in as they are.
            let payload = fields! { "signedOutAndDeleted" => false, "usual" => true };
            let gone = move |writing: &Writing<'_>| making.remove(writing, &account.id, payload);
            return self.write(gone).await;
        }
        if native && !self.native.forget(&account.id).await {
            return Err(sign_out_failed());
        }
        // A folder Althar made is signed out with the agent's own tool, then goes; one another tool made stays its.
        let made = self.made_here(&account);
        if let Some(folder) = &made {
            let signed_out = match &agent {
                Some(agent) => {
                    sign_out(agent, &self.env(&account), self.base.spawner.as_ref()).await
                }
                None => true,
            };
            // Where the agent didn't sign it out, the folder stays, so no sign-in is left with nothing pointing at it: Claude
            // Code's Keychain item is named after the folder's path.
            if !signed_out && !anyway {
                return Err(sign_out_failed());
            }
            delete(folder.clone()).await?;
        }
        let payload = fields! { "signedOutAndDeleted" => made.is_some() };
        self.write(move |writing| {
            making.remove(writing, &account.id, payload)?;
            let key = host_key(&account.id);
            writing.run(sql!("DELETE FROM settings WHERE key = ?1"), [key])?;
            Ok(())
        })
        .await
    }

    /// Signs an account out with its agent's own tool, in its home, and keeps it, to sign in again, as the same sign-in or
    /// another: the usual folder's account too, which signs the agent's own command out with it, as that is where it reads
    /// its sign-in. Where the agent has no tool that signs out, it is refused; where it didn't sign out, the line that does.
    pub async fn sign_out(&self, account_id: &str) -> Result<(), ActError> {
        let account = self.get(account_id).await?;
        let agent = self.base.agents.find(&account.agent_id);
        let agent = agent.filter(|agent| agent.native.is_none());
        let logout = agent
            .as_ref()
            .and_then(|agent| agent.sign_in.logout.clone());
        let (Some(agent), Some(logout)) = (agent, logout) else {
            return Err(refused(AccountRefusal::NoSignOut));
        };
        let home = self.env(&account);
        if sign_out(&agent, &home, self.base.spawner.as_ref()).await {
            return Ok(());
        }
        let variable = &agent.home.variable;
        let line = match home.get(variable) {
            None => logout.line,
            Some(folder) => line_with(variable, folder, &logout.line, self.system()),
        };
        Err(staying(line))
    }

    /// Puts an agent's accounts in the order given; any left out keep theirs, after.
    pub async fn order(&self, agent_id: &str, account_ids: Vec<String>) -> Result<(), ActError> {
        let accounts = self.of(agent_id).await?;
        let making = self.making(agent_id);
        let given = account_ids
            .iter()
            .flat_map(|id| accounts.iter().filter(move |account| account.id == *id));
        let rest = accounts
            .iter()
            .filter(|account| !account_ids.contains(&account.id));
        let moved: Vec<(String, i64)> = given
            .chain(rest)
            .zip(0..)
            .filter(|(account, position)| account.position != *position)
            .map(|(account, position)| (account.id.clone(), position))
            .collect();
        self.write(move |writing| {
            for (id, position) in moved {
                let set = set!("agent_accounts"; "position" => position);
                let revision = writing.change(&id, &set)?;
                let payload = fields! { "position" => position };
                making.record(writing, &id, "agent_account.moved", revision, payload)?;
            }
            Ok(())
        })
        .await
    }

    /// The line that signs the account in with the agent's own tool, in its home, at the host the person names where its
    /// sign-in takes one, which is kept for it.
    pub async fn login(&self, account_id: &str, host: Option<&str>) -> Result<String, ActError> {
        let account = self.get(account_id).await?;
        let agent = self.base.agents.get(&account.agent_id)?;
        let sign_in = agent.login();
        // One that signs in only inside Althar (Antigravity, over ACP) has nothing to run in a terminal.
        if sign_in.is_empty() {
            return Err(refused(AccountRefusal::NoTerminal));
        }
        let hosted = agent.strategy.sign_in_host.as_ref();
        // Only an agent whose sign-in is to a host the person names takes one (`strategy.signInHost`).
        if host.is_some() && hosted.is_none() {
            return Err(refused(AccountRefusal::Host));
        }
        let selected = host.or(account.sign_in_host.as_deref());
        let at = match (hosted, selected) {
            (Some(hosted), Some(selected)) => {
                let host = sign_in_host(selected).ok_or_else(|| refused(AccountRefusal::Host))?;
                let (key, value) = (host_key(&account.id), host.clone());
                self.write(move |writing| {
                    writing.run(
                        sql!(
                            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
                  ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at"
                        ),
                        (key, value, writing.timestamp()?),
                    )?;
                    Ok(())
                })
                .await?;
                Some((hosted, host))
            }
            _ => None,
        };
        // The home a session gets (`env`), not the folder: the usual Claude account in a Flatpak signs in where its sessions
        // read.
        let env = self.env(&account);
        let base = self.login_of_its_version(&agent, sign_in).await;
        let line = match at {
            None => base,
            Some((hosted, host)) => {
                let page = quoted(&format!("https://{host}"), self.system());
                format!("{base} {} {page}", hosted.flag)
            }
        };
        let variable = &agent.home.variable;
        Ok(match env.get(variable) {
            None => line,
            Some(home) => line_with(variable, home, &line, self.system()),
        })
    }

    /// An older version installed runs its own line, where it differs: OpenCode 1.x's has no `--standalone`.
    async fn login_of_its_version(&self, agent: &Agent, login: String) -> String {
        let Some(before) = &agent.sign_in.login_before else {
            return login;
        };
        let Ok(Some(spec)) = agent.version() else {
            return login;
        };
        let said = version_said(&spec, &self.base.computer.env, self.base.spawner.as_ref()).await;
        match said.as_deref().and_then(major_of) {
            Some(major) if major < u64::from(before.major) => before.line.clone(),
            _ => login,
        }
    }
}

/// A folder the person chose for an account, as the disk has it.
struct Folder {
    path: String,
    /// It is the agent's usual one.
    usual: bool,
    there: bool,
    /// An account here has it.
    taken: bool,
}

/// A name as it is kept, refused where there is none.
fn named(name: &str) -> Result<String, ActError> {
    match js::trim(name) {
        "" => Err(refused(AccountRefusal::NoName)),
        name => Ok(name.to_owned()),
    }
}

/// Deletes an account's folder. One that stays, after a moment's tries where the sign-out tool still holds it, fails what it
/// is for: removing the account can't be said to have happened.
async fn delete(folder: String) -> Result<(), ActError> {
    let gone = off_thread(move || remove_fully(Path::new(&folder))).await;
    gone.map_err(|failed| ReadError::unreadable("an account's folder", failed).into())
}
