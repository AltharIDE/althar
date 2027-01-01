//! The sessions over this runtime's own services, as `runtimeLayer` puts the TypeScript's together (packages/runtime/src/
//! runtime.ts): the agents, their folders and copies, Althar's hooks and tools, and what the person is asked, each the one
//! the rest of the runtime has.

use std::path::Path;
use std::sync::Arc;

use althar_connectors::model::Product;
use althar_connectors::products::info_of;
use althar_git::Git;
use althar_git::push_guard::Guards;
use althar_git::sign_in::Target;
use althar_kit::background::{Background, Scope};
use althar_kit::files::disk_of;
use althar_kit::machine::spawner::Lanes;
use althar_kit::time::Zone;
use althar_record::Ledger;
use althar_rt_place::agents::services::AgentServices;
use althar_rt_place::connections::{Connections, signed_remote};
use althar_rt_place::policy::permissions::Permissions;
use althar_rt_place::policy::questions::Questions;
use althar_rt_place::policy::revisions::Policies;
use althar_rt_place::projects::grants::Grants;
use althar_rt_place::repository_instructions::Instructions;
use althar_rt_place::setups::Setups;
use althar_rt_place::workers::opening::Openings;
use althar_rt_place::worktrees::bring_back::Folders;
use althar_rt_place::worktrees::coordinator_folder::coordinator_folder_at;
use althar_rt_place::worktrees::copies::{Copies, NotSigned, SignIns};
use althar_rt_read::Connection;
use althar_rt_sessions::briefs::news::ModelNames;
use althar_rt_sessions::briefs::{BriefNeeds, SessionBriefs};
use althar_rt_sessions::input::files::SentFiles;
use althar_rt_sessions::sessions::beside::Later;
use althar_rt_sessions::sessions::fresh_copies::{self, FreshCopies};
use althar_rt_sessions::sessions::here::Here;
use althar_rt_sessions::sessions::ports::{FoldersReady, Times};
use althar_rt_sessions::sessions::{self, OnWorkers, Sessions};
use althar_rt_sessions::turns::checkpoints::Checkpoints;
use althar_rt_sessions::turns::undo::TurnUndo;
use althar_rt_store::evidence::for_review;
use althar_rt_store::follow_ups::FollowUps;
use althar_rt_store::reads::first;
use althar_rt_store::reserve::{Reserve, TRY_EVERY};
use althar_rt_store::{ActError, Artifacts, Failures, Lane, Launch, Live, ReadError, Reads};
use althar_rt_workflow::busy::Busy;
use althar_rt_workflow::runs::TurnsBegin;
use althar_rules::system::Machine;
use althar_tools::server::ToolServer;
use althar_web::Web;
use futures_util::future::BoxFuture;

use crate::around::Around;
use crate::environment::Environment;
use crate::outfit::Own;
use crate::running::Leading;

/// What the sessions share with the rest of the runtime.
pub struct Shared {
    pub ledger: Ledger,
    pub reads: Reads,
    pub launch: Launch,
    pub git: Git,
    pub live: Live,
    pub failures: Failures,
    pub follow_ups: FollowUps,
    pub guards: Arc<Guards>,
    pub permissions: Permissions,
    pub questions: Questions,
    pub policies: Policies,
    pub agents: AgentServices,
    pub connections: Connections,
    pub setups: Setups,
    pub folders: Arc<Folders>,
    pub grants: Grants,
    pub tools: Arc<ToolServer>,
    /// The places their turns take.
    pub busy: Busy,
    /// What is kept as their turns begin.
    pub begins: TurnsBegin,
    /// How tasks' folders open on their workers, and what an agent there reaches the person's servers over.
    pub openings: Openings,
    pub web: Web,
    /// What the services made before them have them by.
    pub later: Later,
}

/// Althar's own sign-ins to the hosts the coordinators' copies are fetched from.
struct Signed {
    connections: Connections,
    git: Git,
}

impl SignIns for Signed {
    fn reaches<'a>(
        &'a self,
        repository: &'a Path,
        remote: &'a str,
    ) -> BoxFuture<'a, Result<Option<Target>, NotSigned>> {
        Box::pin(async move {
            let found = signed_remote(&self.connections, &self.git, repository, remote).await?;
            Ok(found.map(|target| Target {
                url: target.url,
                header: target.header.map(|header| header.told().to_owned()),
            }))
        })
    }
}

/// What a brief needs beside the record.
struct Needs {
    later: Later,
    agents: AgentServices,
    copies: Arc<Copies>,
    reads: Reads,
    artifacts: Artifacts,
}

impl BriefNeeds for Needs {
    fn working(&self, thread_id: &str) -> bool {
        self.later.in_turn(thread_id)
    }

    fn models(&self) -> BoxFuture<'_, Result<ModelNames, String>> {
        Box::pin(async move {
            let named = ModelNames::read(&self.agents.limits).await;
            named.map_err(|error| error.to_string())
        })
    }

    fn evidence<'a>(&'a self, lead: &'a str, folder: &'a str, away: bool) -> BoxFuture<'a, String> {
        Box::pin(async move {
            let given = for_review::given(&self.reads, &self.artifacts, lead, (folder, away));
            given.await.unwrap_or_else(|error| {
                tracing::warn!(%error, "Could not hand a reviewer the lead's evidence");
                String::new()
            })
        })
    }

    fn while_held<'a>(
        &'a self,
        root: &'a Path,
        reading: BoxFuture<'a, Vec<Instructions>>,
    ) -> BoxFuture<'a, Vec<Instructions>> {
        Box::pin(self.copies.while_held(root, reading))
    }
}

/// The tasks' folders, as their sessions find them.
struct Ready {
    reads: Reads,
    folders: Arc<Folders>,
    setups: Setups,
    system_id: String,
}

impl FoldersReady for Ready {
    fn bring_back<'a>(&'a self, thread_id: &'a str) -> BoxFuture<'a, Result<(), ActError>> {
        Box::pin(async move {
            let id = thread_id.to_owned();
            let read = move |connection: &Connection| {
                let sql = "SELECT task_id FROM threads WHERE id = ?1";
                first(connection, sql, [id], |row| row.get::<_, Option<String>>(0))
            };
            let task: Result<_, ReadError> = self.reads.run(Lane::Interactive, read).await;
            let Some(task_id) = task?.flatten() else {
                return Ok(());
            };
            if self.folders.bring_back(&task_id, &self.system_id).await? {
                self.setups.begin(&task_id);
            }
            Ok(())
        })
    }

    fn set_up<'a>(&'a self, task_id: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(self.setups.ready(task_id))
    }

    fn told<'a>(&'a self, task_id: &'a str) -> BoxFuture<'a, Option<String>> {
        Box::pin(self.setups.told(task_id))
    }
}

/// How much of the disk a folder is on is free, in bytes.
fn free(path: &Path) -> Option<u64> {
    disk_of(path).map(|disk| disk.free)
}

/// A tracker's name as people know it, by its product; what it is kept as where there is none by it.
fn tracker(product: &str) -> String {
    let known = Product::from_text(product);
    known.map_or_else(
        || product.to_owned(),
        |known| info_of(known).name.to_owned(),
    )
}

/// The sessions, open, with nothing recovered yet.
pub async fn open(
    environment: &Environment,
    shared: Shared,
    background: &Background,
    scope: &Scope,
) -> Result<Sessions, ActError> {
    let Shared {
        ledger,
        reads,
        launch,
        git,
        live,
        failures,
        follow_ups,
        guards,
        permissions,
        questions,
        policies,
        agents,
        connections,
        setups,
        folders,
        grants,
        tools,
        later,
        busy,
        begins,
        openings,
        web,
    } = shared;
    let instance = launch.instance.clone();
    let device_id = instance.device_id.clone();
    let worktree_root = environment.worktrees.clone();
    let computer = agents.base.computer.clone();
    let copies = Copies::new(git.clone(), background.clock().clone());
    let needs = Needs {
        later: later.clone(),
        agents: agents.clone(),
        copies: copies.clone(),
        reads: reads.clone(),
        artifacts: Artifacts::new(environment.artifacts()),
    };
    let signed = Signed {
        connections,
        git: git.clone(),
    };
    let checkpoints = Checkpoints {
        reads: reads.clone(),
        ledger: ledger.clone(),
        git: git.clone(),
        device_id: device_id.clone(),
    };
    let ready = Ready {
        reads: reads.clone(),
        folders,
        setups,
        system_id: instance.system_id.clone(),
    };
    let leading = Leading(reads.clone());
    let own = Own {
        tools: agents.tools.clone(),
        reads: reads.clone(),
        instance: instance.clone(),
        failures: failures.clone(),
    };
    let under = worktree_root.clone();
    let database = environment.database();
    let times = Times::default();
    #[cfg(feature = "testing")]
    let times = Times {
        compaction_idle: (environment.specs.compaction_idle).unwrap_or(times.compaction_idle),
        ..times
    };
    let opened = Sessions::open(sessions::Parts {
        artifacts: Artifacts::new(environment.artifacts()),
        environment: computer.env.clone(),
        programs: Some(environment.profile.join("agents")),
        copies: FreshCopies::new(fresh_copies::Parts {
            copies,
            reads: reads.clone(),
            device_id: device_id.clone(),
            worktree_root: worktree_root.clone(),
            signed_in: Some(Arc::new(signed)),
            background: background.clone(),
            scope: scope.child(),
        }),
        briefs: SessionBriefs::new(
            instance,
            reads.clone(),
            policies.clone(),
            git.clone(),
            Arc::new(needs),
        ),
        reserve: Reserve::new(background.clone(), scope, Some(&database), free, TRY_EVERY),
        machine: Machine::local(),
        spawner: Arc::new(Lanes::new()),
        connector: agents.connector.clone(),
        agents: Arc::new(Here::new(agents)),
        outfit: Arc::new(own),
        workers: Some(OnWorkers { openings, web }),
        folders: Arc::new(ready),
        may_run: Arc::new(leading),
        around: Arc::new(Around { busy, begins }),
        undo: TurnUndo::over(checkpoints, background.clone(), Arc::new(scope.child())),
        files: SentFiles {
            reads: reads.clone(),
            device_id,
            coordinator_folder: Arc::new(move |slug| coordinator_folder_at(&under.now(), slug)),
            granted: Arc::new(move |grant| grants.path_blocking(grant)),
        },
        zone: Arc::new(Zone::local),
        tracker: Arc::new(tracker),
        times,
        background: background.clone(),
        scope: scope.child(),
        ledger,
        reads,
        launch,
        worktree_root,
        live,
        failures,
        follow_ups,
        permissions,
        questions,
        guards,
        git,
        policies,
        tools,
    });
    let sessions = opened.await?;
    sessions.are(&later);
    Ok(sessions)
}
