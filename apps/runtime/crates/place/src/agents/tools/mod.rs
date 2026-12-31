//! The person's own MCP servers and skills (packages/runtime/src/agents/tools; docs/decisions/097): each server found in
//! Claude Code's, Codex's or OpenCode's settings and each skill in their folders, with the roles that get it; the two
//! switches that keep those agents the same; how each stands in its agent, as the agent says it; whether the person's setup
//! loads; and Althar's own skill store. What Althar serves its agents itself is `althar-rt-tools`'.
//!
//! Its files are the person's and its commands the agents' own, so what is written goes one step at a time, on work that
//! finishes what it has begun (`AgentTools::step`), and everything is read off the threads that answer.

mod acts;
mod command;
mod found;
mod given;
pub mod health;
pub mod lines;
pub mod probe;
pub mod records;
pub mod repositories;
pub mod servers;
pub mod setup;
pub mod skill_sync;
pub mod skills;
pub mod sync;
mod talking;
mod view;
pub mod worker;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use althar_agents::registry::Registry;
use althar_agents::servers::SyncedAgent;
use althar_agents::system::{Computer, Variables};
use althar_kit::clock::iso_of_millis;
use althar_rt_store::reads::Lane;
use althar_rt_store::{ActError, ReadError};
use althar_skills::github::GitHub;
use althar_skills::store::SkillStore;
use althar_web::Web;
use futures_util::FutureExt as _;
use futures_util::future::{BoxFuture, Shared};
use rusqlite::Connection;

pub use self::acts::{SkillActError, turned_skill};
use self::command::Commands;
pub use self::command::{Runs, Said, command_env};
pub use self::found::SkillFound;
pub use self::given::{GivenServers, HeldSkills, expanded_spec};
pub use self::probe::{Limits, Probe, Probed, Probes};
use self::repositories::Kept;
use self::setup::{SetupHealth, Talks};
use self::sync::{SyncRecord, Way};
use super::installs::Installs;
use super::{Base, off_thread};

/// What a step reads and writes: the person's agents' settings, where Althar keeps what is its own of them, and what runs
/// the agents' commands, at one time.
#[derive(Clone)]
pub struct Io {
    /// This computer as the person's agents' settings are read on it: their home, and the variables that say where each
    /// keeps them.
    pub theirs: Arc<Computer>,
    /// Althar's own folder of them.
    pub folder: Arc<Path>,
    pub run: Arc<dyn Runs>,
    pub now: Arc<str>,
    /// Held while what the agents said of their servers is changed.
    pub health: Arc<Mutex<()>>,
    /// Whether Althar is stopping: a step finishes the write it is at, and begins no other.
    pub stopping: Arc<dyn Fn() -> bool + Send + Sync>,
}

/// Where the person's agents' settings are, and where Althar keeps what is its own of them.
pub struct ToolsGiven {
    /// This computer, as they are read on it.
    pub theirs: Computer,
    /// Althar's own folder.
    pub folder: PathBuf,
    /// Althar's skill store: never inside a project.
    pub skills: PathBuf,
}

type Checking = Shared<BoxFuture<'static, ()>>;

struct Parts {
    base: Base,
    theirs: Arc<Computer>,
    folder: Arc<Path>,
    run: Arc<dyn Runs>,
    health: Arc<Mutex<()>>,
    /// Held by the step that is writing.
    steps: tokio::sync::Mutex<()>,
    /// The check of the servers under way.
    checking: Mutex<Option<Checking>>,
    probes: Probes,
    setup: SetupHealth,
    store: SkillStore,
    github: GitHub,
}

/// The person's servers and skills. Cloning it shares them.
#[derive(Clone)]
pub struct AgentTools(Arc<Parts>);

/// A step not begun, as Althar was stopping: nothing was changed.
fn stopping() -> ActError {
    let why = "Althar is stopping, so nothing was changed.";
    ActError::Read(ReadError::unreadable("the agents' settings", why))
}

impl AgentTools {
    /// Them over what a host gives, their rounds begun.
    pub fn begin(
        base: &Base,
        given: ToolsGiven,
        registry: Arc<Registry>,
        installs: Installs,
        web: &Web,
    ) -> Self {
        let theirs = Arc::new(given.theirs);
        let folder: Arc<Path> = given.folder.into();
        let commands = Arc::new(Commands {
            theirs: theirs.clone(),
            inherited: base.computer.clone(),
            registry,
            installs,
            spawner: base.spawner.clone(),
        });
        let talks = Arc::new(Talks {
            commands: commands.clone(),
            background: base.background.clone(),
            scope: base.scope.clone(),
            under: folder.clone(),
        });
        let runs = (&base.background, &*base.scope);
        let setup = SetupHealth::begin(runs, theirs.clone(), folder.clone(), talks);
        let probes = Probes::new(Probe {
            computer: base.computer.clone(),
            web: web.clone(),
            background: base.background.clone(),
            scope: base.scope.clone(),
            limits: Limits::default(),
        });
        let tools = Self(Arc::new(Parts {
            base: base.clone(),
            theirs,
            folder,
            run: commands,
            health: Arc::default(),
            steps: tokio::sync::Mutex::default(),
            checking: Mutex::default(),
            probes,
            setup,
            store: SkillStore::new(given.skills),
            github: GitHub::new(web.clone()),
        }));
        let (gate, tidying) = (base.after_open.clone(), tools.clone().tidies());
        (base.background).after_open("AgentTools.tidy", &base.scope, gate, tidying);
        tools
    }

    /// Finishes what a stop left part-way, once: a write into the person's agents, and the skills laid out for runs that are
    /// over.
    async fn tidies(self) {
        let store = self.0.store.clone();
        if let Err(error) = off_thread(move || store.sweep()).await {
            tracing::warn!(%error, "Finished runs' skills weren't all taken away");
        }
        let folder = self.0.folder.clone();
        let begun = off_thread(move || {
            let servers = SyncRecord::read(&folder).unwrap_or_default();
            let skills = skill_sync::SkillRecord::read(&folder).unwrap_or_default();
            !servers.began.is_empty() || skills.linked.iter().any(|link| link.began)
        });
        if begun.await {
            self.refresh().await;
        }
    }

    /// Althar's own skill store. It works on the disk: never on a thread that answers.
    pub fn store(&self) -> &SkillStore {
        &self.0.store
    }

    /// GitHub, where its skills come from.
    pub fn github(&self) -> &GitHub {
        &self.0.github
    }

    fn theirs(&self) -> &Arc<Computer> {
        &self.0.theirs
    }

    fn folder(&self) -> &Arc<Path> {
        &self.0.folder
    }

    /// The environment Althar runs in.
    fn env(&self) -> &Variables {
        &self.0.base.computer.env
    }

    fn probes(&self) -> &Probes {
        &self.0.probes
    }

    fn io(&self) -> Io {
        let now = iso_of_millis(self.0.base.clock().now_millis());
        let scope = self.0.base.scope.clone();
        Io {
            theirs: self.0.theirs.clone(),
            folder: self.0.folder.clone(),
            run: self.0.run.clone(),
            now: now.into(),
            health: self.0.health.clone(),
            stopping: Arc::new(move || scope.is_closed()),
        }
    }

    async fn reads<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        self.0.base.reads.run(Lane::Interactive, read).await
    }

    /// Starts work nobody waits for.
    fn begins(&self, name: &'static str, work: impl Future<Output = ()> + Send + 'static) {
        self.0.base.background.fork(name, &self.0.base.scope, work);
    }

    /// Does one step on the person's agents' settings, once the one before it is over: finished once it is begun, whatever
    /// becomes of the call that asked, Althar quitting among it, as it may be half way through writing them. One still
    /// waiting its turn as Althar stops leaves everything as it was.
    async fn step<T, Doing>(
        &self,
        step: impl FnOnce(Io) -> Doing + Send + 'static,
    ) -> Result<T, ActError>
    where
        T: Send + 'static,
        Doing: Future<Output = T> + Send,
    {
        let tools = self.clone();
        let Base {
            background, scope, ..
        } = &self.0.base;
        let work = background.finish("AgentTools.step", scope, async move {
            let _one = tools.0.steps.lock().await;
            if tools.0.base.scope.is_closed() {
                return None;
            }
            Some(step(tools.io()).await)
        });
        work.join().await.done().flatten().ok_or_else(stopping)
    }

    /// The same for a step of the skills', which is the disk's work alone.
    async fn skill_step(
        &self,
        step: impl FnOnce(&Io) -> std::io::Result<()> + Send + 'static,
    ) -> Result<(), ActError> {
        let done = self.step(move |io| off_thread(move || step(&io)));
        done.await?.map_err(servers::kept)
    }

    /// Turns the switch that keeps the person's servers the same in each of their agents on, or off: what it added stays
    /// there, or is taken back.
    pub async fn sync_servers(&self, on: bool, take_back: bool) -> Result<(), ActError> {
        let step = self.step(move |io| async move {
            match on {
                true => sync::turn_on(&io).await.map(drop),
                false => sync::turn_off(&io, take_back).await.map(drop),
            }
        });
        step.await?.map_err(servers::kept)
    }

    /// The same for their skills.
    pub async fn sync_skills(&self, on: bool, take_back: bool) -> Result<(), ActError> {
        let step = self.skill_step(move |io| match on {
            true => skill_sync::turn_on(io),
            false => skill_sync::turn_off(io, take_back),
        });
        step.await
    }

    /// Keeps a server out of an agent, or puts it back.
    pub async fn keep_server_out(
        &self,
        agent: SyncedAgent,
        name: &str,
        out: bool,
    ) -> Result<(), ActError> {
        let name = name.to_owned();
        let step = self.step(move |io| async move {
            match out {
                true => sync::keep_out(&io, agent, &name).await,
                false => sync::put_back(&io, agent, &name).await.map(drop),
            }
        });
        step.await?.map_err(servers::kept)
    }

    /// The same for a skill.
    pub async fn keep_skill_out(
        &self,
        agent: SyncedAgent,
        name: &str,
        out: bool,
    ) -> Result<(), ActError> {
        let name = name.to_owned();
        let step = self.skill_step(move |io| match out {
            true => skill_sync::keep_out(io, agent, &name),
            false => skill_sync::put_back(io, agent, &name),
        });
        step.await
    }

    /// Picks whose way a server set up two ways runs everywhere, or leaves each as it is.
    pub async fn pick_server(&self, name: &str, way: Way) -> Result<(), ActError> {
        let name = name.to_owned();
        let step = self.step(move |io| async move { sync::pick_way(&io, &name, way).await });
        step.await?.map(drop).map_err(servers::kept)
    }

    /// The same for a skill in two versions.
    pub async fn pick_skill(&self, name: &str, way: Way) -> Result<(), ActError> {
        let name = name.to_owned();
        self.skill_step(move |io| skill_sync::pick(io, &name, way))
            .await
    }

    /// Undoes a line under Since.
    pub async fn undo(&self, id: &str) -> Result<(), ActError> {
        let id = id.to_owned();
        let step = self.step(move |io| async move { sync::undo_since(&io, &id).await });
        step.await?.map_err(servers::kept)
    }

    /// The line that signs the person in to a server in one agent, for their terminal; none where the agent does it itself.
    pub async fn sign_in(
        &self,
        agent: SyncedAgent,
        name: &str,
    ) -> Result<Option<String>, ActError> {
        let name = name.to_owned();
        let step = self.step(move |io| async move { sync::sign_in(&io, agent, &name).await });
        step.await?.map_err(servers::kept)
    }

    /// Asks each agent how the person's servers stand in it, for the tiles. One asked while another runs has that one's
    /// answer.
    pub async fn check_servers(&self) {
        let checking = {
            let mut kept = (self.0.checking.lock()).unwrap_or_else(PoisonError::into_inner);
            let running = kept.take().filter(|one| one.peek().is_none());
            let running = running.unwrap_or_else(|| {
                let io = self.io();
                let Base {
                    background, scope, ..
                } = &self.0.base;
                let work = background.fork("AgentTools.checkServers", scope, async move {
                    health::check(&io).await;
                });
                work.join().map(drop).boxed().shared()
            });
            *kept = Some(running.clone());
            running
        };
        checking.await;
    }

    /// Reads the person's own setup again, and asks their agents what of it they load, where it is time to.
    pub async fn check_setup(&self) {
        self.0.setup.check().await;
    }

    /// Brings the person's agents in step where a switch is on: as Settings reads them, and as a session starts, which is
    /// when an agent reads its settings. What can't be done is kept, and said in Settings.
    async fn refresh(&self) {
        let folder = self.0.folder.clone();
        let on = off_thread(move || {
            // One that can't be read is off: Settings says it.
            let servers = SyncRecord::read(&folder).unwrap_or_default();
            let skills = skill_sync::SkillRecord::read(&folder).unwrap_or_default();
            // A write that Althar stopped part-way through is finished whether the switch is on or not.
            (servers.on || !servers.began.is_empty(), skills.on)
        });
        let (servers, skills) = on.await;
        let mut failed = None;
        if servers {
            // Turned off since, it is left off: `reconcile` reads the record again.
            let step = self.step(|io| async move { sync::reconcile(&io).await.map(drop) });
            let done = step.await.and_then(|done| done.map_err(servers::kept));
            failed = done.err();
        }
        if skills {
            let done = self.skill_step(skill_sync::reconcile).await;
            failed = failed.or(done.err());
        }
        if let Some(error) = failed {
            tracing::warn!(%error, "The person's agents weren't brought in step");
        }
    }

    /// The same, not waited for.
    fn refresh_soon(&self) {
        let tools = self.clone();
        self.begins("AgentTools.refresh", async move { tools.refresh().await });
    }

    /// The person's choices, and every skill of theirs, as a project sees them.
    async fn found(&self, project_id: Option<&str>) -> Result<(Kept, Vec<SkillFound>), ReadError> {
        let project_id = project_id.map(str::to_owned);
        let of = project_id.clone();
        let kept = self.reads(move |connection| Kept::read(connection, of.as_deref()));
        let kept = kept.await?;
        let (theirs, folder) = (self.0.theirs.clone(), self.0.folder.clone());
        let store = self.0.store.clone();
        Ok(off_thread(move || {
            let project_id = project_id.as_deref();
            let found = found::skills_found(&theirs, &folder, &kept, project_id, &store);
            (kept, found)
        })
        .await)
    }
}
