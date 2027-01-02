//! The layers below, made into one service over an open profile (docs/plans/native/runtime.md, 1.4), as `startHost` makes
//! the TypeScript's: it opens the store, which holds the profile against another runtime, says what stopped it, and brings an
//! earlier one up to date; records its launch and settles what an earlier one left; and serves its clients until it stops.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use althar_agents::system::Variables;
use althar_domain::{MovePolicy, kinds};
use althar_git::push_guard::Guards;
use althar_git::{Git, Parts};
use althar_kit::background::{AfterOpen, Background, Over, Queue, Scope};
use althar_kit::machine::name::name;
use althar_kit::machine::spawner::Lanes;
use althar_protocol::Ended;
use althar_protocol::frames::{Incoming, Outgoing};
use althar_protocol::pipe::Role;
use althar_record::{Cause, Envelope, Ledger, Making, OpenError, Options, Store, fields};
use althar_rt_api::errors::{change_said, code_said};
use althar_rt_api::{ApiCommands, GrantedFolders, PreviewSockets, Services};
use althar_rt_coordinator::canvases::look::Draws;
use althar_rt_coordinator::canvases::saves::{self, CanvasSaves};
use althar_rt_coordinator::drafting::{self, Drafting};
use althar_rt_coordinator::helpers::{self, Helpers};
use althar_rt_coordinator::moving::Moves;
use althar_rt_coordinator::overlaps::{self, Overlaps};
use althar_rt_coordinator::picks::Picks;
use althar_rt_coordinator::saying::{self, Coordinator};
use althar_rt_coordinator::settings::{self, Settings};
use althar_rt_coordinator::situations::{self, Situations};
use althar_rt_coordinator::tools::app::App as AgentsApp;
use althar_rt_coordinator::tools::computer::Holding;
use althar_rt_coordinator::tools::planner::{Planner, Planning};
use althar_rt_place::agents::judging::CoordinatorJudges;
use althar_rt_place::agents::reaching::AgentStderr;
use althar_rt_place::cloud::{self, Accounts, CloudAccount, asking};
use althar_rt_place::connections::fetches::Fetches;
use althar_rt_place::connections::services::Services as AgentsAnswer;
use althar_rt_place::elsewhere::places::Places as ToolPlaces;
use althar_rt_place::going::{Going, NothingGoes};
use althar_rt_place::launches::terminals::{self, Computers, Terminals};
use althar_rt_place::launches::{self, Launches, LaunchesGo};
use althar_rt_place::policy::permissions::{self, Permissions};
use althar_rt_place::policy::questions::Questions;
use althar_rt_place::policy::revisions::Policies;
use althar_rt_place::projects::Projects;
use althar_rt_place::projects::opening::{Open, OpenedProject};
use althar_rt_place::projects::tasks::{self, Tasks};
use althar_rt_place::secrets::Secrets;
use althar_rt_place::setups::{self, Setups};
use althar_rt_place::workers::back::{self, WorkBack};
use althar_rt_place::workers::choice::Choices;
use althar_rt_place::workers::fetching::{Sources, WorkerFetches};
use althar_rt_place::workers::opening::Openings;
use althar_rt_place::workers::snapshots::{self, Snapshots};
use althar_rt_place::workers::tells::{self, Tells};
use althar_rt_place::worktrees::bring_back::{self, Folders};
use althar_rt_place::worktrees::copies::Copies;
use althar_rt_place::worktrees::cut_short::settle_cut_short;
use althar_rt_place::worktrees::local::{self, Local};
use althar_rt_place::worktrees::repair::{self, Mends, WorktreeRepair};
use althar_rt_place::worktrees::room::Room;
use althar_rt_reach::approvals::approvers::Approvers;
use althar_rt_reach::approvals::challenges::ApprovalChallenges;
use althar_rt_reach::identities::ClientIdentities;
use althar_rt_reach::local::{CommandLine, LocalGround};
use althar_rt_reach::network::Listens;
use althar_rt_reach::pairings::DevicePairings;
use althar_rt_reach::phones::Phones;
use althar_rt_reach::relay::here::RelayHere;
use althar_rt_reach::relay::reaches::RelayReaches;
use althar_rt_read::card_watcher::watch_cards;
use althar_rt_read::host::store_size;
#[cfg(not(feature = "testing"))]
use althar_rt_read::load::ThisComputer;
use althar_rt_read::load::{self, MachineLoad};
use althar_rt_read::storage_sizes::{Places, StorageSizes};
use althar_rt_read::workers::WorkerLists;
use althar_rt_read::{Queries, Reading, feed, finder};
use althar_rt_sessions::out_of_usage::{self, OutOfUsage};
use althar_rt_sessions::sessions::Sessions;
use althar_rt_sessions::sessions::beside::Later;
use althar_rt_sessions::stalls::{StallOptions, StallParts, Stalls};
use althar_rt_store::artifacts::handed::Keeper;
use althar_rt_store::follow_ups::FollowUps;
use althar_rt_store::launch::LaunchError;
use althar_rt_store::presence::Presence;
use althar_rt_store::search_rows::fill_index;
use althar_rt_store::{
    ActError, Artifacts, Config, Cpu, Failures, Instance, Lane, Launch, Live, ReadError, Reads,
};
use althar_rt_workers::WorkersError;
use althar_rt_workers::execution::Execution;
use althar_rt_workers::network;
use althar_rt_workflow::automations::running::{self, Automations};
use althar_rt_workflow::busy::{self, Busy};
use althar_rt_workflow::changes::ship::kept::KeptShips;
use althar_rt_workflow::changes::{self, Catalog, Changes};
use althar_rt_workflow::chats::{self, Chats};
use althar_rt_workflow::course::{self, Course};
use althar_rt_workflow::drafts::tools::IssueTools;
use althar_rt_workflow::drafts::{self, Drafts, settle_left};
use althar_rt_workflow::elsewhere::{self, Elsewhere};
use althar_rt_workflow::errands::{Errands, tools::ErrandTools};
use althar_rt_workflow::folders::{self, Cleanup, Disks};
use althar_rt_workflow::integrations::{self, IntegrationTools};
use althar_rt_workflow::line::{self, MergeLine};
use althar_rt_workflow::plans::{self, Grown, Plans};
use althar_rt_workflow::pull_requests::{self, tools::PullRequestTools};
use althar_rt_workflow::reviews::after_merge::{self, MergeReviews};
use althar_rt_workflow::reviews::of_others::{self, Reviews};
use althar_rt_workflow::runs::checkouts::{self, Checkouts};
use althar_rt_workflow::runs::tools::RunTools;
use althar_rt_workflow::runs::{self, Runs, TurnsBegin, mend_stranded_ships};
use althar_rules::system::Machine;
use althar_web::{Proxies, Web};
use althar_wire::generated::{ClientIdentity, ClientRole};
use futures_util::future::{self, BoxFuture, OptionFuture};
use tokio::sync::watch;

use crate::agents::{self, Standing};
use crate::connections;
use crate::environment::worker_release;
use crate::environment::{Environment, RunFor, opened_by};
use crate::going::{self, AllGo, SessionsGo};
use crate::ground::Ground;
use crate::hearing::Threads;
use crate::leads::Leads;
use crate::left_behind::marked::Beside;
use crate::reach::{OwnNetwork, Serving, Signed, attestations, switched};
use crate::sessions;
use crate::tools::{self, NoTools};

/// Why the runtime didn't start.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// The store didn't open.
    #[error(transparent)]
    Store(#[from] OpenError),
    /// The profile's folder couldn't be made.
    #[error("The profile's folder, {}, couldn't be made: {error}", .folder.display())]
    Folder {
        folder: PathBuf,
        error: std::io::Error,
    },
    /// Where the feed stands, or how much the store holds, couldn't be read.
    #[error("The change feed couldn't be read: {0}")]
    Feed(ReadError),
    /// The agents, or those the person connected, couldn't be read.
    #[error("The agents couldn't be read: {0}")]
    Agents(ReadError),
    /// This launch couldn't be recorded, or what an earlier one left couldn't be settled.
    #[error("The runtime's launch couldn't be recorded: {0}")]
    Launch(#[from] LaunchError),
    /// Althar's own tools couldn't be served to its agents.
    #[error("The agents' tools couldn't be served: {0}")]
    Tools(NoTools),
    /// The workers a service is set up for couldn't be listened for.
    #[error(transparent)]
    Workers(WorkersError),
    /// What the sessions carry on from an earlier launch couldn't be read.
    #[error("The agents' sessions couldn't be opened: {0}")]
    Sessions(ActError),
}

/// What a start has under way, for one that is stopped before it is done: its launch, and its agents' sessions once they are open.
#[derive(Default)]
pub struct UnderWay {
    launch: OnceLock<(Launch, Ledger)>,
    /// And what stands on them, as far as it was begun.
    sessions: OnceLock<(Sessions, Arc<Scope>)>,
}

impl UnderWay {
    /// Stops what agents it had started. Before its scope closes, as [`Runtime::quit`].
    pub async fn quit(&self) {
        if let Some((sessions, above)) = self.sessions.get() {
            sessions.stop_all(above.over().await).await;
        }
    }

    /// Records that its launch ended, as quitting a runtime that is open does: told to stop, it didn't crash.
    pub async fn stop(&self) {
        if let Some((launch, ledger)) = self.launch.get() {
            ends(launch, ledger).await;
        }
    }
}

/// Records that a launch ended, once nothing of it runs any more, and lets go of the profile: what the runtime was made of
/// holds on to itself, so its store would stay open for as long as this process.
async fn ends(launch: &Launch, ledger: &Ledger) {
    if let Err(error) = launch.ended(ledger).await {
        tracing::warn!(error = %error, "The end of the launch couldn't be recorded");
    }
    let store = ledger.store().clone();
    let _ = tokio::task::spawn_blocking(move || store.close()).await;
}

/// What only the runtime's host can do, which the runtime asks of it: Althar's app, or a workspace's own service.
pub struct App {
    /// Where the person's secrets are kept: sealed by the app's keychain, or in the service's vault.
    pub secrets: Arc<dyn Secrets>,
    /// Where what agents write to their stderr goes, where its host hears it itself; else the app's log of it.
    pub stderr: Option<AgentStderr>,
    /// What lets it open a store an update holds (`Options::maintenance_token`): only the service that update started.
    pub permit: Option<String>,
    /// Its window for screenshots: none where no app hosts the runtime.
    pub draws: Option<Arc<dyn Draws>>,
    /// What agents' tools ask of it: pages, and this computer's apps.
    pub agents: Option<Arc<dyn AgentsApp>>,
}

/// A runtime over an open profile: what its clients are served from. Dropped, the profile is let go of.
pub struct Runtime {
    serving: Arc<Serving>,
    command_line: CommandLine,
    /// Where the app's person is, what they switch from a window of its: the listener phones come in by, and its link to
    /// Althar's relay.
    switched: Option<(Arc<Phones>, RelayHere)>,
    /// What a service reaches its devices by, as its operator set it up.
    own_network: OwnNetwork,
    launch: Launch,
    ledger: Ledger,
    follow_ups: FollowUps,
    /// Where what stands on the sessions runs.
    above: Arc<Scope>,
    sessions: Sessions,
    failures: Failures,
    /// The network its own requests go over.
    web: Web,
    /// The port its agents' tools are served on.
    tools_port: u16,
    /// Woken as the store grows, for what tells the app of itself (`host_answers.rs`): the tasks that are over, and usage data.
    settles: Queue<()>,
    used: Queue<()>,
    /// Worktrees whose link to their repository broke, mended while it runs.
    _mends: Mends,
}

impl Runtime {
    /// Opens the profile, records this launch and makes the services over it, on `ground`. Its loops start through
    /// `background` and go on until `scope` closes, which its host does before it stops it. What it has `under_way` is kept there,
    /// for a host that stops before it is done.
    pub async fn start(
        environment: &Environment,
        ground: Ground,
        (asks, under_way): (App, &UnderWay),
        after_open: AfterOpen,
        background: &Background,
        scope: &Scope,
    ) -> Result<Self, StartError> {
        let folder = environment.profile.clone();
        let version = environment.app_version.clone();
        let options = Options::file(environment.database()).backups(environment.backups());
        let options = match asks.permit {
            Some(permit) => options.maintenance_token(permit),
            None => options,
        };
        let has_app = environment.has_app();
        #[cfg(feature = "testing")]
        let options = environment.specs.store(options);
        // It makes the folder of a new person's profile, takes the lock, copies and migrates, all of which block. Not
        // background work: the start waits for it.
        let opened = tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&folder).map_err(|error| StartError::Folder {
                folder: folder.clone(),
                error,
            })?;
            let store = Store::open(options)?;
            if has_app && let Err(error) = opened_by(&folder, &version) {
                tracing::warn!(%error, "Which version opened the store could not be kept");
            }
            Ok::<_, StartError>(store)
        });
        let store = match opened.await {
            Ok(opened) => opened?,
            Err(failed) => std::panic::resume_unwind(failed.into_panic()),
        };

        let reads = Reads::new(store.clone());
        says_size(&reads, environment.database()).await;
        let Ground {
            clock,
            random,
            machine,
            pressure,
            connectivity,
            ..
        } = ground;
        let (grown, growing) = watch::channel(0);
        let reads_clock = clock.clone();
        let making = Making::random_by(
            Arc::new(move || reads_clock.now_millis()),
            MovePolicy::for_runtime(!cfg!(any(debug_assertions, feature = "testing"))),
            random,
        );
        // What moves the cards wakes their watcher too: once, however much came since it last looked.
        let cards = Queue::sliding(1);
        let card_wake = cards.clone();
        // And the plans' countdown, while one that is due waits for another task.
        let grows = Grown::default();
        let plans_wake = grows.clone();
        // And what follows the coordinators' drafts, while one could be discarded.
        let discards = Grown::default();
        let drafts_wake = discards.clone();
        let settles = Queue::sliding(1);
        let used = Queue::sliding(1);
        let nudged = Queue::sliding(1);
        let told_wake = [settles.clone(), used.clone(), nudged.clone()];
        let ledger = Ledger::new(store, making, move || {
            grown.send_modify(|grown| *grown += 1);
            card_wake.offer(());
            plans_wake.grew();
            drafts_wake.grew();
            for wake in &told_wake {
                wake.offer(());
            }
        });
        let launch = Launch::begin(&ledger, &environment.app_version, &name()).await?;
        // Each is given once, by the one start there is.
        let _ = under_way.launch.set((launch.clone(), ledger.clone()));
        let identities = ClientIdentities::new(
            ledger.clone(),
            reads.clone(),
            launch.instance.clone(),
            clock.clone(),
        );
        let config = Config {
            worktree_root: environment.worktrees.clone(),
            artifacts: Artifacts::new(environment.artifacts()),
            app_version: environment.app_version.clone(),
            machine,
        };
        let mut reading = Reading::new(launch.instance.clone(), config, clock);
        environment.connections.picture(&mut reading);
        finder::index(background, scope, reads.clone(), ledger.clone());
        let commands = ApiCommands::begin(
            ledger.clone(),
            background.clone(),
            scope.child(),
            launch.id.clone(),
        )
        .await
        .map_err(LaunchError::from)?;
        let git = Git::new(Parts {
            spawner: Arc::new(Lanes::new()),
            clock: reading.clock.clone(),
            opened: after_open.clone(),
            environment: althar_git::environment::Environment::of_this_process(),
        });
        // Had by what is made before the sessions are, and none goes on until they are open.
        let later = Later::default();
        let workers = Execution::new(
            network::Opens {
                profile: environment.profile.clone(),
                worktrees: environment.worktrees.clone(),
                workspace_id: launch.instance.workspace_id.clone(),
                background: background.clone(),
                release: worker_release(),
                connects: None,
            },
            git.clone(),
            scope,
        );
        reading.minding.workers_are(Arc::new(workers.clone()));
        let work_back = WorkBack::new(back::Parts {
            sends: Arc::new(workers.clone()),
            ledger: ledger.clone(),
            reads: reads.clone(),
            instance: launch.instance.clone(),
            git: git.clone(),
            clock: reading.clock.clone(),
            not_back: reading.not_back.clone(),
            says: code_said,
        });
        let busy = Busy::new(busy::Parts {
            ledger: ledger.clone(),
            machine,
            connectivity: connectivity.clone(),
            minding: reading.minding.clone(),
            agents: Arc::new(later.clone()),
            gives: true,
            pressure,
        });
        // What an earlier launch was in the middle of, settled before the feed is listened to and anyone is answered.
        settle_cut_short(&git, &ledger, &launch.instance).await?;
        // Nothing of this runtime's goes on yet, so there is nothing for it to stop.
        settle_left(&ledger, &NothingGoes, &launch.instance.system_id).await;
        let repair = WorktreeRepair::new(repair::Parts {
            git: git.clone(),
            ledger: ledger.clone(),
            instance: launch.instance.clone(),
            worktree_root: environment.worktrees.clone(),
            clock: reading.clock.clone(),
        });
        let mends = repair.begin(background, scope, after_open.clone());
        let queries = Queries::new(reading, reads.clone(), git.clone());
        let follow_ups = FollowUps::new(
            ledger.clone(),
            background.clone(),
            scope.child(),
            launch.id.clone(),
        );
        let live = Live::new();
        let presence = Presence::begin(live.clone(), background, scope);
        let policies = Policies::new(ledger.clone(), reads.clone(), launch.instance.clone());
        let over = connections::Ground {
            ledger: ledger.clone(),
            reads: reads.clone(),
            instance: launch.instance.clone(),
            git: git.clone(),
            after_open: after_open.clone(),
        };
        let failures = Failures::default();
        let standing = Standing {
            failures: failures.clone(),
            ledger: ledger.clone(),
            reads: reads.clone(),
            launch: launch.clone(),
            after_open: after_open.clone(),
            secrets: asks.secrets,
            stderr: asks.stderr,
        };
        let agents = agents::begin(environment, standing, background, scope).await;
        let agents = agents.map_err(StartError::Agents)?;
        let credited = agents.services.base.agents.clone();
        let agents_answer = AgentsAnswer::new(
            connectivity,
            background.clock().clone(),
            Arc::new(agents.outside.web.clone()),
        );
        let given = &environment.connections;
        let web = agents.outside.web.clone();
        let asks_over = web.clone();
        let accounts = Accounts::default();
        accounts.turn(environment.accounts);
        let cloud = CloudAccount::begin(cloud::Parts {
            accounts,
            asks: asking::over(web.clone()),
            origin: environment.cloud_origin.clone(),
            device_name: name(),
            secrets: agents.outside.secrets.clone(),
            live: live.clone(),
            open_page: agents.open_page,
            background: background.clone(),
            scope: scope.child(),
        });
        let connections = given.begin(over, agents.outside, background, scope).await;
        let guards: Arc<Guards> = Arc::default();
        let questions = Questions::new(
            ledger.clone(),
            launch.instance.clone(),
            live.clone(),
            follow_ups.clone(),
            background.clone(),
            scope.child(),
        );
        questions.link_queued().await;
        let permissions = Permissions::new(permissions::Parts {
            ledger: ledger.clone(),
            reads: reads.clone(),
            instance: launch.instance.clone(),
            live: live.clone(),
            follow_ups: follow_ups.clone(),
            judges: Arc::new(CoordinatorJudges::new(&agents.services)),
            git: git.clone(),
            guards: guards.clone(),
            machine: Machine::local(),
            cpu: Cpu::default(),
            background: background.clone(),
            scope: scope.child(),
        });
        let projects = Projects::new(ledger.clone(), queries.git.clone(), launch.instance.clone());
        let setups = Setups::open(setups::Parts {
            ledger: ledger.clone(),
            instance: launch.instance.clone(),
            workers: Arc::new(workers.clone()),
            launch: launch.id.as_str().into(),
            processes: agents.processes.clone(),
            shell: std::env::var("SHELL").ok(),
            within: None,
            teardown_within: None,
            background: background.clone(),
            scope: scope.child(),
        })
        .await;
        let tasks = Arc::new(Tasks::new(tasks::Parts {
            git: queries.git.clone(),
            ledger: ledger.clone(),
            instance: launch.instance.clone(),
            worktree_root: environment.worktrees.clone(),
            room: Room::default(),
            setups: setups.clone(),
        }));
        let task_folders = Arc::new(Folders::new(bring_back::Parts {
            git: queries.git.clone(),
            ledger: ledger.clone(),
            instance: launch.instance.clone(),
            worktree_root: environment.worktrees.clone(),
            room: Room::default(),
        }));
        let folders = GrantedFolders::new(std::env::home_dir().unwrap_or_default());
        let doing = althar_rt_coordinator::tools::Parts {
            ledger: ledger.clone(),
            reads: reads.clone(),
            instance: launch.instance.clone(),
            policies: policies.clone(),
            limits: agents.services.limits.clone(),
            plan_usage: agents.services.plan_usage.clone(),
            says: tools::SAYS,
        };
        // The tools that plan stand on what is made below.
        let (planner, run_tools) = (Planning::default(), RunTools::default());
        let (pull_tools, issue_tools) = (PullRequestTools::default(), IssueTools::default());
        let integration_tools = IntegrationTools::default();
        let errands = Arc::new(Errands::new(
            ledger.clone(),
            launch.instance.clone(),
            launch.id.clone(),
            background.clock().clone(),
        ));
        let errand_tools = ErrandTools {
            errands: errands.clone(),
            says: tools::change_worded,
        };
        let served = tools::serve(
            &queries,
            (
                &doing,
                &planner,
                &run_tools,
                &pull_tools,
                &errand_tools,
                &issue_tools,
                &integration_tools,
            ),
            &agents.services,
            asks.agents.is_some(),
            background,
            scope,
        )
        .await;
        let served = Arc::new(served.map_err(StartError::Tools)?);
        let tools_port = served.port();
        // What a turn begins on is the runs' to keep, which are made below.
        let begins = TurnsBegin::default();
        let openings = Openings {
            execution: workers.clone(),
            setups: setups.clone(),
            reads: reads.clone(),
            instance: launch.instance.clone(),
            tool_port: tools_port,
        };
        let shared = sessions::Shared {
            ledger: ledger.clone(),
            reads: reads.clone(),
            launch: launch.clone(),
            git: git.clone(),
            live: live.clone(),
            failures: failures.clone(),
            follow_ups: follow_ups.clone(),
            guards,
            permissions: permissions.clone(),
            questions: questions.clone(),
            policies: policies.clone(),
            agents: agents.services.clone(),
            connections: connections.clone(),
            setups: setups.clone(),
            folders: task_folders.clone(),
            grants: folders.grants.clone(),
            tools: served,
            later: later.clone(),
            busy: busy.clone(),
            begins: begins.clone(),
            openings: openings.clone(),
            web: asks_over,
        };
        let sessions = sessions::open(environment, shared, background, scope).await;
        let sessions = sessions.map_err(StartError::Sessions)?;
        // What stands on the sessions, and follows what becomes of them: over before they stop, as the app quits, so nothing of
        // it takes their stop for an end of theirs.
        let above = Arc::new(scope.child());
        let _ = under_way.sessions.set((sessions.clone(), above.clone()));
        let coordinator = Coordinator::new(saying::Parts {
            sessions: sessions.clone(),
            limits: agents.services.limits.clone(),
            reads: reads.clone(),
            instance: launch.instance.clone(),
        });
        coordinator.follow(&follow_ups, &above);
        let choices = Choices {
            reads: reads.clone(),
            workers: Arc::new(workers.clone()),
        };
        let out_of_usage = OutOfUsage::new(out_of_usage::Parts {
            sessions: sessions.clone(),
            agents: agents.services.clone(),
            policies: policies.clone(),
            ledger: ledger.clone(),
            reads: reads.clone(),
            workers: Some(choices.clone()),
        });
        out_of_usage.follow(&follow_ups, &above);
        let fetches = Fetches::new(
            connections.clone(),
            queries.git.clone(),
            reads.clone(),
            &launch.instance,
        );
        // What the workers' side asks of the tasks here, given once: until then none of a task's folder opens on a worker.
        let sources = Sources {
            git: queries.git.clone(),
            connections: connections.clone(),
        };
        workers.task_folders(Arc::new(Tells::new(tells::Parts {
            ledger: ledger.clone(),
            sources: sources.clone(),
            openings: openings.clone(),
        })));
        workers.workspace_tools(tools_port);
        let launches = Launches::begin(launches::Parts {
            ledger: ledger.clone(),
            reads: reads.clone(),
            instance: launch.instance.clone(),
            launch: launch.id.as_str().into(),
            git: queries.git.clone(),
            worktree_root: environment.worktrees.clone(),
            processes: agents.processes,
            copies: Copies::new(queries.git.clone(), queries.reading.clock.clone()),
            folders: task_folders.clone(),
            setups: setups.clone(),
            fetches: fetches.clone(),
            openings: openings.clone(),
            after_open: after_open.clone(),
            background: background.clone(),
            scope: scope.child(),
        })
        .await;
        let runs = launches.clone();
        #[cfg(feature = "testing")]
        let computer = environment.specs.computer();
        #[cfg(not(feature = "testing"))]
        let computer = Arc::new(ThisComputer);
        let load = MachineLoad::begin(load::Parts {
            reads: reads.clone(),
            launch_id: launch.id.clone(),
            agents: credited.clone(),
            runs: Arc::new(move || runs.running()),
            computer,
            app: app().filter(|_| has_app),
            clock: background.clock().clone(),
            background: background.clone(),
            scope: above.child(),
        });
        let terminals = Terminals::begin(terminals::Parts {
            places: Arc::new(launches.clone()),
            opens: Arc::new(Computers),
            env: Variables::of_this_process(),
            background: background.clone(),
            scope: above.child(),
        });
        let sessions_go = SessionsGo::new(going::Parts {
            sessions: later,
            reads: reads.clone(),
            ledger: ledger.clone(),
            beside: Beside::here(),
            background: background.clone(),
            scope: above.child(),
        });
        sessions_go.sweeps();
        let going: Arc<dyn Going> = Arc::new(AllGo {
            launches: LaunchesGo {
                launches: launches.clone(),
                terminals: terminals.clone(),
            },
            sessions: sessions_go,
        });
        let local = Arc::new(Local::new(local::Parts {
            git: queries.git.clone(),
            ledger: ledger.clone(),
            instance: launch.instance.clone(),
            worktree_root: environment.worktrees.clone(),
            room: Room::default(),
            folders: task_folders.clone(),
            setups: setups.clone(),
        }));
        let kept_ships = KeptShips::default();
        let course = Arc::new(Course::new(course::Parts {
            ledger: ledger.clone(),
            queries: queries.clone(),
            instance: launch.instance.clone(),
            local: local.clone(),
            folders: task_folders.clone(),
            setups: setups.clone(),
            going: going.clone(),
            follow_ups: follow_ups.clone(),
            live: live.clone(),
            kept_ships: kept_ships.clone(),
        }));
        let checkouts = Checkouts::new(checkouts::Parts {
            ledger: ledger.clone(),
            instance: launch.instance.clone(),
            local: local.clone(),
            setups: setups.clone(),
            going: going.clone(),
            course: course.clone(),
            work_back: work_back.clone(),
        });
        checkouts.begin(background, &above);
        let cleanup = Cleanup::new(folders::Parts {
            git: queries.git.clone(),
            ledger: ledger.clone(),
            queries: queries.clone(),
            instance: launch.instance.clone(),
            worktree_root: environment.worktrees.clone(),
            folders: task_folders.clone(),
            going: going.clone(),
            setups: setups.clone(),
            disks: Disks::default(),
            background: background.clone(),
            scope: above.child(),
            work_back: work_back.clone(),
        });
        cleanup.begin();
        let chats = Chats::begin(chats::Parts {
            ledger: ledger.clone(),
            queries: queries.clone(),
            instance: launch.instance.clone(),
            git: queries.git.clone(),
            projects: projects.clone(),
            course: course.clone(),
            profile: environment.profile.clone(),
            // A place for chats with no project only where the computer is the person's own.
            computer: has_app.then_some(agents.computer_name),
        })
        .await;
        chats.put_away_quiet(background, &above);
        // From where the feed stands once the place is made, as nobody has read a card before.
        let stands = queries
            .read(Lane::Interactive, |connection, _| feed::cursor(connection))
            .await
            .map_err(StartError::Feed)?;
        watch_cards(
            background,
            &above,
            queries.clone(),
            ledger.clone(),
            cards,
            stands,
        );
        busy.begin(background, &above, &live, &follow_ups);
        let models = agents.services.models.clone();
        let catalog: Catalog = Arc::new(move || -> BoxFuture<'static, _> {
            let models = models.clone();
            Box::pin(async move { models.catalog().await.unwrap_or_default() })
        });
        let lead = Arc::new(Leads {
            sessions: sessions.clone(),
            instance: launch.instance.clone(),
        });
        let drafts = Drafts::new(drafts::Parts {
            ledger: ledger.clone(),
            instance: launch.instance.clone(),
            connections: connections.clone(),
            git: queries.git.clone(),
            clock: background.clock().clone(),
            agents: credited.clone(),
            going: going.clone(),
            lead: lead.clone(),
            follow_ups: follow_ups.clone(),
            launch_id: launch.id.clone(),
        });
        drafts.follow(&above);
        let changes = Changes::new(changes::Parts {
            ledger: ledger.clone(),
            instance: launch.instance.clone(),
            connections: connections.clone(),
            git: queries.git.clone(),
            clock: background.clock().clone(),
            queries: queries.clone(),
            policies: policies.clone(),
            follow_ups: follow_ups.clone(),
            going: going.clone(),
            lead: lead.clone(),
            launch_id: launch.id.clone(),
            agents: credited.clone(),
            models: catalog.clone(),
            local: local.clone(),
            background: background.clone(),
            scope: above.child(),
            after_open: after_open.clone(),
            says: Arc::new(change_said),
            busy: busy.clone(),
            kept_ships,
            work_back: work_back.clone(),
        });
        let merge_reviews = MergeReviews::new(after_merge::Parts {
            ledger: ledger.clone(),
            instance: launch.instance.clone(),
            git: git.clone(),
            sessions: sessions.clone(),
            agents: credited.clone(),
            models: catalog,
            says: Arc::new(change_said),
            background: background.clone(),
            scope: above.child(),
        });
        merge_reviews.follow(&follow_ups, &above);
        changes.reviewed_after(merge_reviews.clone());
        changes.moves_issues_with(drafts.clone());
        changes.reconcile().await;
        changes.begin();
        changes.follow_ends();
        changes.follow_closes();
        changes.follow_screenshots();
        changes.sweep();
        let runs = Runs::new(runs::Parts {
            ledger: ledger.clone(),
            instance: launch.instance.clone(),
            launch_id: launch.id.clone(),
            after_crash: launch.after_crash,
            busy: busy.clone(),
            sessions: sessions.clone(),
            agents: agents.services.clone(),
            policies: policies.clone(),
            connections: connections.clone(),
            git: git.clone(),
            artifacts: queries.reading.config.artifacts.clone(),
            services: agents_answer,
            out_of_usage: out_of_usage.clone(),
            checkouts: checkouts.clone(),
            changes: changes.clone(),
            merge_reviews: merge_reviews.clone(),
            workers: Some(choices),
            work_back: work_back.clone(),
            execution: workers.clone(),
            says: Arc::new(change_said),
            follow_ups: follow_ups.clone(),
            background: background.clone(),
            scope: above.child(),
        });
        let watched = StallParts {
            live: live.clone(),
            reads: reads.clone(),
            ledger: ledger.clone(),
            background: background.clone(),
            scope: Arc::new(above.child()),
            sessions: Arc::new(sessions.clone()),
            steps: runs.steps(),
        };
        runs.watched_by(Stalls::watch(watched, StallOptions::default()));
        begins.is(&runs);
        runs.follow(&follow_ups, &above);
        // Ships under way on a task that is done are put right before any step is carried on.
        mend_stranded_ships(&ledger, &launch.instance, true).await;
        // What the last launch was at waits for its place again before any is given.
        runs.carries_on_left().await;
        runs.begin();
        issue_tools.stand_on(drafts.clone(), tools::change_worded);
        integration_tools.stand_on(integrations::Parts {
            ledger: ledger.clone(),
            reads: reads.clone(),
            instance: launch.instance.clone(),
            connections: connections.clone(),
            git: queries.git.clone(),
            drafts: drafts.clone(),
            files: sessions.files().clone(),
            errands: errand_tools.clone(),
            says: tools::change_worded,
        });
        run_tools.stand_on(runs::tools::Parts {
            runs: runs.clone(),
            keeper: Keeper {
                artifacts: queries.reading.config.artifacts.clone(),
                ledger: ledger.clone(),
            },
            worktree_root: environment.worktrees.clone(),
            says: tools::SAYS,
        });
        let reviews = Reviews::new(of_others::Parts {
            ledger: ledger.clone(),
            instance: launch.instance.clone(),
            connections: connections.clone(),
            git: git.clone(),
            worktree_root: environment.worktrees.clone(),
            room: Room::default(),
            sessions: sessions.clone(),
            agents: credited.clone(),
        });
        let plans = Plans::new(plans::Parts {
            ledger: ledger.clone(),
            instance: launch.instance.clone(),
            local: local.clone(),
            checkouts: checkouts.clone(),
            limits: agents.services.limits.clone(),
            plan_usage: agents.services.plan_usage.clone(),
            busy: busy.clone(),
            runs: runs.clone(),
            queries: queries.clone(),
            execution: workers.clone(),
            reviews: reviews.clone(),
            failures: failures.clone(),
            grown: grows,
        });
        plans.settle_left().await;
        plans.begin(background, &above);
        let computer = &agents.services.base.computer;
        let elsewhere = Elsewhere::new(elsewhere::Parts {
            ledger: ledger.clone(),
            instance: launch.instance.clone(),
            git: queries.git.clone(),
            projects: projects.clone(),
            plans: plans.clone(),
            changes: changes.clone(),
            limits: agents.services.limits.clone(),
            spawner: agents.services.base.spawner.clone(),
            system: computer.system,
            places: ToolPlaces::of(computer.home.as_ref(), &computer.env, computer.system),
            worktree_root: environment.worktrees.clone(),
        });
        let automations = Automations::new(running::Parts {
            ledger: ledger.clone(),
            instance: launch.instance.clone(),
            tasks: tasks.clone(),
            plans: plans.clone(),
            course,
            changes: changes.clone(),
            runs: runs.clone(),
            reviews: reviews.clone(),
            says: Arc::new(change_said),
            connections: connections.clone(),
            limits: agents.services.limits.clone(),
            live: live.clone(),
            background: background.clone(),
        });
        let picks = Picks {
            limits: agents.services.limits.clone(),
            plan_usage: agents.services.plan_usage.clone(),
            reads: reads.clone(),
            says: tools::SAYS,
        };
        let drafting = Drafting::new(drafting::Parts {
            live: live.clone(),
            ledger: ledger.clone(),
            reads: reads.clone(),
            plans: plans.clone(),
            picks: picks.clone(),
            grown: discards,
            background: background.clone(),
            scope: above.child(),
        });
        drafting.begin();
        let moves = Moves {
            ledger: ledger.clone(),
            queries: queries.clone(),
            instance: launch.instance.clone(),
            sessions: sessions.clone(),
            busy: busy.clone(),
            plans: plans.clone(),
            runs: runs.clone(),
            checkouts: checkouts.clone(),
            changes: changes.clone(),
            picks: picks.clone(),
            says: change_said,
            answering: Arc::default(),
        };
        let settings = Settings::new(settings::Parts {
            cloud: cloud.clone(),
            ledger: ledger.clone(),
            queries: queries.clone(),
            instance: launch.instance.clone(),
            projects: projects.clone(),
            policies: policies.clone(),
            permissions: permissions.clone(),
            changes: changes.clone(),
            agents: agents.services.clone(),
            connections: connections.clone(),
            sessions: sessions.clone(),
            busy: busy.clone(),
            cleanup: cleanup.clone(),
            automations: automations.clone(),
            setups: setups.clone(),
        });
        let moving = sessions.clone();
        let canvas_saves = CanvasSaves::new(saves::Parts {
            ledger: ledger.clone(),
            reads: reads.clone(),
            instance: launch.instance.clone(),
            launch_id: launch.id.clone(),
            artifacts: queries.reading.config.artifacts.clone(),
            connections: connections.clone(),
            git: queries.git.clone(),
            worktree_root: environment.worktrees.clone(),
            host_moved: Arc::new(move |project_id| moving.host_moved(project_id)),
            background: background.clone(),
            scope: above.child(),
        });
        let helpers = Helpers::new(helpers::Parts {
            ledger: ledger.clone(),
            reads: reads.clone(),
            instance: launch.instance.clone(),
            git: queries.git.clone(),
            sessions: sessions.clone(),
            limits: agents.services.limits.clone(),
            plan_usage: agents.services.plan_usage.clone(),
            work_back: work_back.clone(),
            follow_ups: follow_ups.clone(),
            background: background.clone(),
            scope: Arc::new(above.child()),
        });
        let helpers = helpers.await.map_err(StartError::Agents)?;
        helpers.follow(&above);
        let overlaps = Overlaps::new(overlaps::Parts {
            ledger: ledger.clone(),
            reads: reads.clone(),
            instance: launch.instance.clone(),
            git: queries.git.clone(),
            sessions: sessions.clone(),
            live: live.clone(),
            background: background.clone(),
            scope: above.child(),
        });
        planner.is(Planner {
            parts: doing,
            queries: queries.clone(),
            tasks: tasks.clone(),
            local,
            plans: plans.clone(),
            automations: automations.clone(),
            busy: busy.clone(),
            sessions: sessions.clone(),
            coordinator: coordinator.clone(),
            drafting: drafting.clone(),
            picks,
            runs: runs.clone(),
            merge_reviews: merge_reviews.clone(),
            reviews: reviews.clone(),
            goals: Default::default(),
            helpers: helpers.clone(),
            planning: Arc::default(),
            moves: moves.clone(),
            settings: settings.clone(),
            setups: setups.clone(),
            launches: launches.clone(),
            fetches: fetches.clone(),
            work_back: work_back.clone(),
            workers: workers.clone(),
            computer: Holding::begin(asks.agents.clone(), reads.clone(), background, &above),
            app: asks.agents,
            saves: canvas_saves.clone(),
            draws: asks.draws,
            says_change: tools::change_worded,
            background: background.clone(),
            scope: Arc::new(above.child()),
        });
        let merge_line = MergeLine::new(line::Parts {
            ledger: ledger.clone(),
            instance: launch.instance.clone(),
            errands: errands.clone(),
            connections: connections.clone(),
            git: queries.git.clone(),
            clock: background.clock().clone(),
            changes: changes.clone(),
            hears: Arc::new(Threads {
                coordinator: coordinator.clone(),
                sessions: sessions.clone(),
                instance: launch.instance.clone(),
                ledger: ledger.clone(),
                reads: reads.clone(),
            }),
            background: background.clone(),
            scope: above.child(),
            after_open: after_open.clone(),
        });
        pull_tools.stand_on(pull_requests::tools::Parts {
            changes: changes.clone(),
            drafts: drafts.clone(),
            ledger: ledger.clone(),
            reads: reads.clone(),
            instance: launch.instance.clone(),
            connections: connections.clone(),
            git: queries.git.clone(),
            clock: background.clock().clone(),
            line: merge_line.clone(),
            errands,
            worktree_root: environment.worktrees.clone(),
            says: tools::change_worded,
        });
        merge_line.begin();
        // A Ship whose work is going up carries on.
        changes.carry_ships_on(launch.after_crash);
        busy.launched();
        // What an earlier launch owed after an end and didn't finish comes first, now every reaction there is listens; then
        // what waited in the threads as it ended goes to their agents.
        follow_ups.resume().await;
        runs.catches_up_asides();
        sessions.recover_queued();
        coordinator.carry_on(background, &above);
        automations.begin(&above);
        helpers.begin(&above);
        canvas_saves.begin();
        let situations = Situations::new(situations::Parts {
            ledger: ledger.clone(),
            reads: reads.clone(),
            instance: launch.instance.clone(),
            sessions: sessions.clone(),
            permissions: permissions.clone(),
        });
        situations.begin(background, &above);
        overlaps.begin();
        sessions.recover_goals();
        out_of_usage.begin(background, &above);
        fill_index(
            (ledger.clone(), reads.clone()),
            after_open.clone(),
            background,
            &above,
        );
        let verifier = attestations(environment, &web, background, &above);
        let approvers = Approvers::new(
            ledger.clone(),
            reads.clone(),
            launch.instance.clone(),
            background.clock().clone(),
            verifier,
        );
        let device_id = launch.instance.device_id.clone();
        let worker_fetches = WorkerFetches::new(
            workers.clone(),
            sources,
            reads.clone(),
            device_id,
            background,
            &above,
        );
        let snapshots = Snapshots::new(snapshots::Parts {
            git: git.clone(),
            reads: reads.clone(),
            instance: launch.instance.clone(),
            workers: workers.clone(),
            work_back: work_back.clone(),
            background: background.clone(),
            scope: above.child(),
        });
        let worker_lists = WorkerLists::new(queries.clone(), worker_fetches, background, &above);
        if environment.run_for != RunFor::SettingUp {
            let listening = workers.listen().await;
            // What an operator set up stops their workspace where it can't be, rather than leave it serving without.
            if let Err(error) = listening {
                if !has_app {
                    return Err(StartError::Workers(error));
                }
                tracing::warn!(%error, "The worker listener could not start");
            }
        }
        let (named, installs) = (
            agents.services.base.agents.clone(),
            agents.services.installs.clone(),
        );
        workers.wants_installed(move || {
            let mut installed = named.all();
            installed.retain(|agent| installs.is_installed(agent));
            installed.iter().map(|agent| agent.id.clone()).collect()
        });
        let services = Services {
            failures: failures.clone(),
            says_late: environment.says_late,
            queries,
            workers: workers.clone(),
            worker_lists,
            snapshots,
            projects,
            tasks,
            busy,
            plans,
            elsewhere,
            automations,
            helpers,
            runs,
            moves,
            settings,
            checkouts,
            task_folders,
            setups,
            cleanup,
            storage: environment.agents.logs.clone().map(|logs| {
                StorageSizes::new(Places {
                    profile: environment.profile.clone(),
                    logs,
                    worktrees: environment.worktrees.clone(),
                })
            }),
            chats,
            changes,
            merge_reviews,
            reviews: reviews.clone(),
            drafts,
            merge_line,
            identities: identities.clone(),
            pairings: DevicePairings::new(identities.clone(), background.clock().clone(), {
                let workers = workers.clone();
                Some(Arc::new(move |names: &[String]| workers.relay_names(names)))
            }),
            approvals: ApprovalChallenges::new(
                approvers.clone(),
                reads.clone(),
                background.clock().clone(),
            ),
            approvers,
            nudges: Default::default(),
            cloud: cloud.clone(),
            relay: RelayReaches::new(identities.clone(), {
                let cloud = cloud.clone();
                Arc::new(move || cloud.is_on())
            }),
            folders,
            going,
            launches,
            load,
            terminals,
            previews: PreviewSockets::new(background.clone(), above.child()),
            fetches,
            after_open,
            ledger: ledger.clone(),
            commands: Arc::new(commands),
            permissions,
            questions,
            sessions: sessions.clone(),
            coordinator,
            drafting,
            canvas_saves,
            policies,
            agents: agents.services,
            connections,
            open_terminal: agents.open_terminal,
            editors: agents.editors,
            live,
            presence,
            saying_presence: Default::default(),
            background: background.clone(),
            watches: above.child(),
            grown: growing,
        };
        let pairings = services.pairings.clone();
        let reaches = services.relay.clone();
        let nudges = services.nudges.clone();
        let serving = Arc::new(Serving::new(services, launch.id.clone()));
        nudges.begin(serving.api.0.clone(), nudged, &above);
        let listens = Listens {
            identities,
            pairings,
            serves: serving.clone(),
            clock: background.clock().clone(),
            background: background.clone(),
        };
        let reached = LocalGround {
            profile: environment.profile.clone(),
            identities: listens.identities.clone(),
            serves: serving.clone(),
            background: background.clone(),
            admin: !has_app,
        };
        let command_line = CommandLine::new(reached, scope.child());
        let switched = if has_app {
            let cloud = Arc::new(Signed(cloud));
            let relays = (workers, reaches);
            Some(switched(environment, listens.clone(), cloud, relays, scope).await)
        } else {
            None
        };
        Ok(Self {
            serving,
            command_line,
            switched,
            own_network: OwnNetwork::new(listens.clone(), scope.child()),
            launch,
            ledger,
            follow_ups,
            above,
            sessions,
            failures,
            web,
            tools_port,
            settles,
            used,
            _mends: mends,
        })
    }

    /// The workspace this is.
    pub fn instance(&self) -> &Instance {
        &self.launch.instance
    }

    /// What everything it writes goes through.
    pub fn ledger(&self) -> &Ledger {
        &self.ledger
    }

    /// What its clients are served from.
    pub(crate) fn services(&self) -> &Services {
        &self.serving.api.0
    }

    /// The person's Althar account.
    pub(crate) fn cloud(&self) -> &CloudAccount {
        &self.services().cloud
    }

    /// The store's readers.
    pub(crate) fn reads(&self) -> Reads {
        Reads::new(self.ledger.store().clone())
    }

    /// Asks the store what the app is to know now.
    pub(crate) async fn queried<T: Send + 'static>(
        &self,
        read: impl FnOnce(&althar_rt_read::Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        self.reads().run(Lane::Interactive, read).await
    }

    /// Woken as the store grows, for telling the app what is over.
    pub(crate) fn settles(&self) -> &Queue<()> {
        &self.settles
    }

    /// Woken as the store grows, for telling it usage data.
    pub(crate) fn used(&self) -> &Queue<()> {
        &self.used
    }

    /// Opens a folder as a project on the host's own word, as its operator sets a workspace up: no client's command.
    pub async fn open_project(&self, path: String) -> Result<OpenedProject, ActError> {
        let instance = self.instance();
        let command_id = (self.ledger)
            .write(None, |writing| writing.id::<kinds::Command>())
            .await?;
        let cause = Cause {
            actor_id: instance.person_id.clone(),
            command_id: Some(command_id.clone()),
        };
        let envelope = Envelope {
            command_id,
            command_type: "project.open",
            actor_id: instance.person_id.clone(),
            on_behalf_of: None,
            device_id: instance.device_id.clone(),
            aggregate_id: None,
            payload: fields! { "path" => path.as_str() },
        };
        let open = Open {
            envelope,
            path,
            name: None,
            repositories: None,
            project_id: None,
            bring_back: false,
            ink: None,
            computer: false,
        };
        self.services().projects.open(&cause, open).await
    }

    /// Has its own requests go by these proxies from here on.
    pub fn follow(&self, proxies: Proxies) {
        self.web.follow(proxies);
    }

    /// The private socket the person's command line comes in by, and their switch for it.
    pub(crate) fn command_line(&self) -> &CommandLine {
        &self.command_line
    }

    /// How hard the computer works, read on its own while the app says the meter is on.
    pub fn load(&self) -> &MachineLoad {
        &self.serving.api.0.load
    }

    /// What follows from what ends in it, owed and given by name.
    pub fn follow_ups(&self) -> &FollowUps {
        &self.follow_ups
    }

    /// What failed in it that the app is to hear of.
    pub fn failures(&self) -> &Failures {
        &self.failures
    }

    /// What a service reaches its devices by.
    pub fn own_network(&self) -> &OwnNetwork {
        &self.own_network
    }

    /// The port its workers connect to, while it takes any.
    pub fn worker_port(&self) -> Option<u16> {
        self.services().workers.port()
    }

    /// The ports it listens on for its agents, which no canvas may reach (ADR-104).
    pub fn ports(&self) -> Vec<u16> {
        let workers = self.services().workers.port();
        [self.tools_port].into_iter().chain(workers).collect()
    }

    /// Stops every agent, as quitting does: their turns end and are recorded, for the next launch to carry on. Before its
    /// scope closes, which would leave them nothing to be recorded by.
    pub async fn quit(&self) {
        // No device comes in any more, nor asks anything.
        tokio::join!(
            self.command_line.close(),
            self.own_network.close(),
            OptionFuture::from(
                (self.switched.as_ref())
                    .map(|(phones, relay)| future::join(phones.end(), relay.end()))
            ),
        );
        let over = self.stands_down().await;
        self.sessions.stop_all(over).await;
        self.services().workers.close().await;
    }

    /// Puts away what stands on its agents' sessions, before they stop: so what they free starts nothing, and nothing takes their
    /// end for one of its own, which is the next launch's.
    pub(crate) async fn stands_down(&self) -> Over {
        self.serving.api.0.busy.closes();
        self.follow_ups.close().await;
        self.above.over().await
    }

    /// Records that it ended, once nothing of it runs any more, and closes its store.
    pub async fn stop(&self) {
        ends(&self.launch, &self.ledger).await;
    }

    /// Who one of the app's connections is: a window's, or the app's own, each the person's.
    pub fn person(&self, role: Role) -> ClientIdentity {
        let instance = self.instance();
        ClientIdentity {
            workspace_id: instance.workspace_id.clone(),
            actor_id: instance.person_id.clone(),
            device_id: instance.device_id.clone(),
            role: match role {
                Role::Window => ClientRole::Window,
                Role::Internal => ClientRole::Internal,
            },
            extra: Default::default(),
        }
    }

    /// The API over one of the app's connections, until it closes, as `identity` may use it.
    pub fn serve(
        &self,
        identity: ClientIdentity,
        incoming: impl Incoming,
        outgoing: impl Outgoing,
    ) -> impl Future<Output = Ended> {
        self.serving.serve(identity, incoming, outgoing, true)
    }

    /// The same over the connection of the command line's own task, where that is what hosts the runtime.
    pub(crate) fn serve_command_line<I: Incoming, O: Outgoing>(
        &self,
        identity: ClientIdentity,
        incoming: I,
        outgoing: O,
    ) -> impl Future<Output = Ended> + use<I, O> {
        self.serving
            .serve_command_line(identity, incoming, outgoing)
    }
}

/// Says in the log how much the store holds, which a slow start is read by.
async fn says_size(reads: &Reads, database: PathBuf) {
    let size = move |connection: &althar_rt_read::Connection| {
        let bytes = std::fs::metadata(&database).map_or(0, |file| file.len());
        Ok((store_size(connection)?, bytes))
    };
    match reads.run(Lane::Interactive, size).await {
        Ok((size, bytes)) => tracing::info!(
            projects = size.projects,
            tasks = size.tasks,
            threads = size.threads,
            database_bytes = bytes,
            "Startup profile"
        ),
        Err(error) => tracing::warn!(%error, "What the store holds couldn't be counted"),
    }
}

/// The app that started this program, which Althar itself is on the load meter, with what it started; none on Windows, where
/// no process is read for it.
fn app() -> Option<u32> {
    #[cfg(unix)]
    let app = Some(std::os::unix::process::parent_id());
    #[cfg(not(unix))]
    let app = None;
    app
}
