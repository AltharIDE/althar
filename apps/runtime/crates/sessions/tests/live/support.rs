//! A runtime's sessions over a store and a repository of the test's own, with the fake agent the TypeScript's tests use as
//! the process they start (`althar_rt_sessions::testing`). The store's clock is the test's to move; what the agents do takes
//! the computer's time, and is waited for by what comes of it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use althar_agents::connection::Connector;
use althar_agents::connection::Decided;
use althar_agents::processes::Processes;
use althar_agents::system::Variables;
use althar_git::push_guard::Guards;
use althar_kit::background::{Listening, Scope};
use althar_kit::machine::spawner::Lanes;
use althar_kit::time::Zone;
use althar_record::Envelope;
use althar_record::json::Json;
use althar_rt_place::agents::services::AgentServices;
use althar_rt_place::policy::permissions::judge::NobodyJudges;
use althar_rt_place::policy::permissions::{Answer, Permissions};
use althar_rt_place::policy::revisions::Policies;
use althar_rt_place::repository_instructions::Instructions;
use althar_rt_place::worktrees::copies::Copies;
use althar_rt_sessions::briefs::news::ModelNames;
use althar_rt_sessions::briefs::{BriefNeeds, SessionBriefs};
use althar_rt_sessions::input::batches::INPUT_QUIET;
use althar_rt_sessions::input::files::SentFiles;
use althar_rt_sessions::sessions::fresh_copies::{self, FreshCopies};
use althar_rt_sessions::sessions::here::Here;
use althar_rt_sessions::sessions::ports::{
    AgentsHere, Alone, AnyThread, AroundTurns, Bare, FoldersReady, MayRun, Outfit, Times, Waits,
};
use althar_rt_sessions::sessions::sending::{Accepted, Message, Sender};
use althar_rt_sessions::sessions::{Asked, Parts, Sessions};
use althar_rt_sessions::testing::{FakeAgents, Program};
use althar_rt_sessions::turns::checkpoints::Checkpoints;
use althar_rt_sessions::turns::undo::TurnUndo;
use althar_rt_store::follow_ups::{End, FollowUps};
use althar_rt_store::live::LiveEvent;
use althar_rt_store::reserve::Reserve;
use althar_rt_store::{ActError, Failures, Launch, Live, Reads};
use althar_rules::system::Machine;
use althar_tools::access::{Access, Turn};
use althar_tools::catalog::Catalog;
use althar_tools::failure::Failure;
use althar_tools::guards::Situation;
use althar_tools::registry::{Handlers, Registry};
use althar_tools::server::{Called, Host, ToolServer};
use futures_util::future::{BoxFuture, FutureExt, ready};

use crate::common::place::{asking, git};
use crate::common::repositories::run_git;
use crate::common::support::home::{Home, THREAD};
use crate::script::Script;
use crate::services;

/// The person.
pub const PERSON: &str = "act_00000000000000000000000000000001";
/// The coordinator's thread.
pub const COORDINATOR: &str = "thr_00000000000000000000000000000001";

/// The rows every test stands on (`BASE`, packages/runtime/tests/support/storeVectors.ts), and the task's repository.
const ROWS: &str = "
INSERT INTO devices (id, name, created_at) VALUES ('dev_00000000000000000000000000000001', 'Mac', '2026-11-02T08:59:00.000Z');
INSERT INTO actors (id, kind, display_name, agent_id, created_at) VALUES
  ('act_00000000000000000000000000000001', 'person', 'You', NULL, '2026-11-02T08:59:00.000Z'),
  ('act_00000000000000000000000000000002', 'system', 'Althar', NULL, '2026-11-02T08:59:00.000Z'),
  ('act_00000000000000000000000000000003', 'agent', 'Coordinator', 'coordinator', '2026-11-02T08:59:00.000Z');
INSERT INTO runtime_workspaces (singleton, id, device_id, person_id, created_at) VALUES
  (1, 'home_00000000000000000000000000000001', 'dev_00000000000000000000000000000001', 'act_00000000000000000000000000000001',
   '2026-11-02T08:59:00.000Z');
INSERT INTO projects (id, name, slug, created_by_actor_id, created_at) VALUES
  ('proj_00000000000000000000000000000001', 'Checkout', 'checkout', 'act_00000000000000000000000000000001', '2026-11-02T08:59:00.000Z');
INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at) VALUES
  ('task_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'Fix the total', 'fix-the-total', 'open',
   'act_00000000000000000000000000000001', '2026-11-02T08:59:10.000Z');
INSERT INTO threads (id, project_id, kind, task_id, owner_actor_id, created_at) VALUES
  ('thr_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'coordinator', NULL,
   'act_00000000000000000000000000000001', '2026-11-02T08:59:00.000Z'),
  ('thr_00000000000000000000000000000002', 'proj_00000000000000000000000000000001', 'task',
   'task_00000000000000000000000000000001', NULL, '2026-11-02T08:59:10.000Z');
INSERT INTO repository_bindings (id, project_id, slug, role, display_name, created_at) VALUES
  ('repo_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'app', 'primary', 'app', '2026-11-02T08:59:00.000Z');
INSERT INTO repository_locations (id, project_id, binding_id, device_id, kind, path, state, created_at) VALUES
  ('loc_00000000000000000000000000000001', 'proj_00000000000000000000000000000001', 'repo_00000000000000000000000000000001',
   'dev_00000000000000000000000000000001', 'existing', '$FOLDER/checkout', 'ready', '2026-11-02T08:59:00.000Z');
INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, branch, state, created_at) VALUES
  ('ws_00000000000000000000000000000002', 'proj_00000000000000000000000000000001', 'task_00000000000000000000000000000001',
   'repo_00000000000000000000000000000001', 'dev_00000000000000000000000000000001', 'write', '$FOLDER/app', 'main',
   'althar/fix-the-total', 'ready', '2026-11-02T08:59:20.000Z');
";

struct Nothing;

impl BriefNeeds for Nothing {
    fn working(&self, _: &str) -> bool {
        false
    }

    fn models(&self) -> BoxFuture<'_, Result<ModelNames, String>> {
        ready(Ok(ModelNames(Vec::new()))).boxed()
    }

    fn evidence<'a>(&'a self, _: &'a str, _: &'a str, _: bool) -> BoxFuture<'a, String> {
        ready(String::new()).boxed()
    }

    fn while_held<'a>(
        &'a self,
        _: &'a Path,
        reading: BoxFuture<'a, Vec<Instructions>>,
    ) -> BoxFuture<'a, Vec<Instructions>> {
        reading
    }
}

impl FoldersReady for Nothing {
    fn bring_back<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<(), ActError>> {
        ready(Ok(())).boxed()
    }

    fn set_up<'a>(&'a self, _: &'a str) -> BoxFuture<'a, ()> {
        ready(()).boxed()
    }

    fn told<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Option<String>> {
        ready(None).boxed()
    }
}

impl Host for Nothing {
    type Action = ();

    fn turn<'a>(&'a self, _: &'a Access) -> BoxFuture<'a, Result<Turn, Failure>> {
        ready(Ok(Turn::default())).boxed()
    }

    fn situation<'a>(&'a self, _: &'a Access) -> BoxFuture<'a, Result<Situation, Failure>> {
        ready(Ok(Situation::default())).boxed()
    }

    fn execute<'a>(
        &'a self,
        _: &'a str,
        _: &'a Access,
        (): (),
    ) -> BoxFuture<'a, Result<String, Failure>> {
        ready(Err(Failure::Refused("Nothing is done here.".to_owned()))).boxed()
    }

    fn called<'a>(&'a self, _: &'a Called) -> BoxFuture<'a, ()> {
        ready(()).boxed()
    }
}

/// What each launch of a runtime's is given.
#[derive(Clone)]
struct Given {
    outfit: Arc<dyn Outfit>,
    may_run: Arc<dyn MayRun>,
    around: Arc<dyn AroundTurns>,
    /// The sessions have the agents' own services, over the scripted agents.
    services: bool,
    /// What a coordinator's turns' ends owe, as the whole runtime owes it.
    followed: bool,
}

impl Default for Given {
    fn default() -> Self {
        Self {
            outfit: Arc::new(Bare),
            may_run: Arc::new(AnyThread),
            around: Arc::new(Alone),
            services: false,
            followed: false,
        }
    }
}

/// One launch of the runtime, as far as its sessions go.
pub struct Launched {
    pub sessions: Sessions,
    pub agents: Arc<FakeAgents>,
    /// The agents' services, where the sessions have them for their agents (`Here`).
    pub services: Option<AgentServices>,
    pub live: Live,
    pub said: Listening<LiveEvent>,
    pub launch: Launch,
    #[allow(dead_code, reason = "the coordinator's tests use it")]
    pub follow_ups: FollowUps,
    pub permissions: Permissions,
    scope: Arc<Scope>,
}

pub struct Runtime {
    pub home: Home,
    pub script: Script,
    pub now: Launched,
    given: Given,
    /// The stores of the launches that crashed, whose folder it still works in.
    before: Vec<Home>,
}

/// The fake agent's own program, for Bun to run.
pub fn fake_agent() -> String {
    let main = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../packages/provider-adapters/src/testing/fakeAgentMain.ts");
    main.canonicalize().unwrap().to_string_lossy().into_owned()
}

/// How the fake agent is started: from its sources, by Bun. Its temporary folder is the test's own, as it names what a
/// command prints by its session, and each test's first is of the same name.
fn program(script: &Script) -> Program {
    let folder = script.path.parent().unwrap();
    Program {
        command: "bun".to_owned(),
        args: vec![fake_agent()],
        env: [
            ("ALTHAR_FAKE_SCRIPT", script.path.to_string_lossy().as_ref()),
            ("ALTHAR_FAKE_STEERS", "1"),
            ("TMPDIR", folder.to_string_lossy().as_ref()),
        ]
        .into_iter()
        .collect(),
        inherit: Vec::new(),
    }
}

async fn launched(home: &Home, script: &Script, given: &Given) -> Launched {
    let (background, ledger) = (&home.background, &home.ledger);
    let scope = Arc::new(home.scope.child());
    let scope = &scope;
    let launch = Launch::begin(ledger, "0.0.0-test", "Host").await.unwrap();
    let instance = launch.instance.clone();
    let device_id = instance.device_id.clone();
    let reads = Reads::new(ledger.store().clone());
    let live = Live::new();
    let guards: Arc<Guards> = Arc::default();
    let (permissions, questions) =
        asking(home, live.clone(), Arc::new(NobodyJudges), guards.clone());
    let asks = permissions.clone();
    let follow_ups = FollowUps::followed(
        ledger.clone(),
        background.clone(),
        scope.child(),
        launch.id.clone(),
        match given.followed {
            true => End::followed_by,
            false => |_, _| &[],
        },
    );
    let ends = follow_ups.clone();
    let agents = FakeAgents::new(
        &program(script),
        home.root().join("homes"),
        ledger.clone(),
        device_id.clone(),
    );
    let agents = Arc::new(agents.unwrap());
    let services = if given.services {
        Some(services::over(home, &launch, scope, agents.agents()).await)
    } else {
        None
    };
    let here: Arc<dyn AgentsHere> = match &services {
        Some(services) => Arc::new(Here::new(services.clone())),
        None => agents.clone(),
    };
    let policies = Policies::new(ledger.clone(), reads.clone(), instance.clone());
    let worktree_root = home.root().join("worktrees");
    let catalog = Catalog::althar().unwrap();
    let owed: BTreeSet<String> = (catalog.tools.iter().map(|tool| tool.key.clone())).collect();
    let registry = Registry::new(catalog, Handlers::default(), &owed).unwrap();
    let tools = ToolServer::start(background, scope, registry, Nothing).await;
    let checkpoints = Checkpoints {
        reads: reads.clone(),
        ledger: ledger.clone(),
        git: git(),
        device_id: device_id.clone(),
    };
    let environment = Variables::of_this_process();
    let parts = Parts {
        ledger: ledger.clone(),
        reads: reads.clone(),
        launch: launch.clone(),
        artifacts: home.artifacts.clone(),
        worktree_root: worktree_root.clone().into(),
        environment: environment.clone(),
        programs: None,
        live: live.clone(),
        failures: Failures::default(),
        follow_ups,
        permissions,
        questions,
        guards,
        git: git(),
        copies: FreshCopies::new(fresh_copies::Parts {
            copies: Copies::new(git(), home.clock.shared()),
            reads: reads.clone(),
            device_id: device_id.clone(),
            worktree_root: worktree_root.into(),
            signed_in: None,
            background: background.clone(),
            scope: scope.child(),
        }),
        policies: policies.clone(),
        briefs: SessionBriefs::new(instance, reads.clone(), policies, git(), Arc::new(Nothing)),
        reserve: Reserve::new(
            background.clone(),
            scope,
            None,
            |_| None,
            Duration::from_secs(1),
        ),
        machine: Machine::local(),
        spawner: Arc::new(Lanes::new()),
        connector: Connector::new(&Processes::new(background, environment)),
        tools: Arc::new(tools.unwrap()),
        agents: here,
        outfit: given.outfit.clone(),
        workers: None,
        folders: Arc::new(Nothing),
        may_run: given.may_run.clone(),
        around: given.around.clone(),
        undo: TurnUndo::over(checkpoints, background.clone(), scope.clone()),
        files: SentFiles {
            reads: reads.clone(),
            device_id: device_id.clone(),
            coordinator_folder: Arc::new(|_| PathBuf::new()),
            granted: Arc::new(|_| None),
        },
        zone: Arc::new(|| Zone::named("UTC")),
        tracker: Arc::new(str::to_owned),
        // A model gone from its agent's list is asked for once more, at once.
        times: Times {
            model_wait: Waits {
                every: Duration::from_millis(1),
                within: Duration::from_millis(1),
            },
            ..Times::default()
        },
        background: background.clone(),
        scope: scope.child(),
    };
    let said = live.listen();
    Launched {
        permissions: asks,
        scope: scope.clone(),
        sessions: Sessions::open(parts).await.unwrap(),
        agents,
        services,
        live,
        said,
        launch,
        follow_ups: ends,
    }
}

impl Runtime {
    /// A runtime just started over a project with one task, its worktree made.
    pub async fn start() -> Self {
        Self::with(Arc::new(Bare)).await
    }

    /// One whose sessions are given what `outfit` says.
    pub async fn with(outfit: Arc<dyn Outfit>) -> Self {
        Self::given(Given {
            outfit,
            ..Given::default()
        })
        .await
    }

    /// One whose agents run where `may_run` says.
    pub async fn where_it_may(may_run: Arc<dyn MayRun>) -> Self {
        Self::given(Given {
            may_run,
            ..Given::default()
        })
        .await
    }

    /// One whose tasks' turns have `around` around them.
    pub async fn around(around: Arc<dyn AroundTurns>) -> Self {
        Self::given(Given {
            around,
            ..Given::default()
        })
        .await
    }

    /// One whose sessions have the agents by their own services.
    pub async fn with_services() -> Self {
        Self::given(Given {
            services: true,
            ..Given::default()
        })
        .await
    }

    /// One whose sessions have them so, and what follows from their ends is owed.
    #[allow(dead_code, reason = "the coordinator's tests use it")]
    pub async fn followed() -> Self {
        Self::given(Given {
            services: true,
            followed: true,
            ..Given::default()
        })
        .await
    }

    async fn given(given: Given) -> Self {
        let home = Home::of(&Json::Fields(Vec::new()));
        let checkout = home.folder.join("checkout");
        std::fs::create_dir(&checkout).unwrap();
        std::fs::write(checkout.join("total.ts"), "export const total = 1\n").unwrap();
        run_git(&checkout, &["init", "-q", "-b", "main"]);
        run_git(&checkout, &["add", "."]);
        run_git(&checkout, &["commit", "-qm", "The total"]);
        let app = home.folder.join("app").to_string_lossy().into_owned();
        let tree = ["worktree", "add", "-q", "-b", "althar/fix-the-total", &app];
        run_git(&checkout, &tree);
        let rows = ROWS.replace("$FOLDER", &home.folder.to_string_lossy());
        home.beside.execute_batch(&rows).unwrap();
        let script = Script::serve(home.root());
        let now = launched(&home, &script, &given).await;
        Self {
            home,
            script,
            now,
            given,
            before: Vec::new(),
        }
    }

    /// The runtime started again over the same store, once this launch has quit.
    pub async fn restart(mut self) -> Self {
        self.now.sessions.stop_all(Scope::new().over().await).await;
        self.now.launch.ended(&self.home.ledger).await.unwrap();
        self.now = launched(&self.home, &self.script, &self.given).await;
        self
    }

    /// The runtime started again over the same store, after this launch went with nothing said of its end.
    pub async fn crash(mut self) -> Self {
        let home = self.home.as_it_stands();
        let before = std::mem::replace(&mut self.home, home);
        self.now.scope.close().await;
        self.now = launched(&self.home, &self.script, &self.given).await;
        self.before.push(before);
        self
    }

    /// Over once nothing of the runtime's is under way.
    pub async fn settled(&self) {
        let background = &self.home.background;
        let within = tokio::time::timeout(Duration::from_secs(20), background.settled());
        assert!(within.await.is_ok(), "{:?}", background.running());
    }

    /// So long goes by. What wakes reads the record between its sleeps, so time goes on until all is settled: it may not
    /// sleep again until after the clock has moved.
    pub async fn goes_by(&self, by: Duration) {
        self.home.clock.advance(by).await;
        self.as_time_goes(self.settled()).await;
    }

    pub fn sessions(&self) -> &Sessions {
        &self.now.sessions
    }

    /// The rows a query gives, as JSON.
    pub fn rows(&self, query: &str) -> String {
        self.home.said(&self.home.read(query)).text()
    }

    /// Starts the task's lead, as the person does.
    pub async fn lead(&self) -> String {
        self.sessions().start(asked("codex")).await.unwrap()
    }
}

impl Runtime {
    /// What `doing` gives, the store's clock moving on with the computer's while it waits.
    pub async fn as_time_goes<T>(&self, doing: impl Future<Output = T>) -> T {
        let moving = async {
            let mut last = Instant::now();
            loop {
                tokio::time::sleep(Duration::from_millis(1)).await;
                // As much as went by: a busy computer's turns take longer than what is slept.
                let by = Duration::from_millis(last.elapsed().as_millis() as u64);
                self.home.clock.advance(by).await;
                last += by;
            }
        };
        tokio::select! {
            done = doing => done,
            () = moving => unreachable!("time never ends"),
        }
    }
}

/// A message of the person's to a thread, from their window, in a command of its own.
pub fn message(thread_id: &str, body: &str) -> Message {
    static SENT: AtomicU64 = AtomicU64::new(1);
    let n = SENT.fetch_add(1, Ordering::Relaxed);
    let envelope = Envelope {
        command_id: format!("cmd_{n:032x}"),
        command_type: "thread.send",
        actor_id: PERSON.to_owned(),
        on_behalf_of: None,
        device_id: "dev_00000000000000000000000000000001".to_owned(),
        aggregate_id: Some(thread_id.to_owned()),
        payload: Json::Fields(Vec::new()),
    };
    Message {
        sender: Sender::Window,
        ..Message::of(envelope, thread_id, body)
    }
}

impl Runtime {
    /// Sends the task's lead a message of the person's, and lets the burst it is in end.
    pub async fn say(&self, body: &str) -> Accepted {
        self.sends(message(THREAD, body)).await
    }

    pub async fn sends(&self, message: Message) -> Accepted {
        let accepted = self.sessions().send(message).await.unwrap();
        self.home.clock.advance(INPUT_QUIET).await;
        accepted
    }

    /// The thread's turns, once `count` of them have ended.
    pub async fn turns(&self, count: usize) -> Vec<String> {
        let ended = || {
            let ended = "SELECT state || coalesce(':' || error_class, '') FROM turn_deliveries WHERE ended_at IS NOT NULL ORDER BY rowid";
            let rows: Vec<Vec<String>> = serde_json::from_str(&self.rows(ended)).unwrap();
            rows.into_iter().flatten().collect::<Vec<_>>()
        };
        // A failed prompt waits a moment for its agent's own end, which would be why.
        let said = format!("{count} turns ended");
        let over = until(&said, || ended().len() >= count);
        self.as_time_goes(over).await;
        self.settled().await;
        ended()
    }
}

impl Runtime {
    /// The request that waits on the person, once one does.
    pub async fn waiting(&self) -> String {
        let open = || {
            let open = "SELECT id FROM attention_requests WHERE state = 'open'";
            let id = self.home.beside.query_row(open, [], |row| row.get(0));
            id.ok()
        };
        // The clock moves on meanwhile: what was said may count its quiet from after it was moved past.
        let waits = until("a request waits", || open().is_some());
        self.as_time_goes(waits).await;
        self.settled().await;
        open().unwrap()
    }

    /// Answers a request, as the person does from their window.
    pub async fn answers(&self, attention_id: &str, decision: Decided) {
        let answer = Answer {
            envelope: Envelope {
                command_type: "attention.answer",
                aggregate_id: Some(attention_id.to_owned()),
                ..message(THREAD, "").envelope
            },
            sender: None,
            attention_id: attention_id.to_owned(),
            decision,
            reason: None,
            always: None,
        };
        self.now.permissions.answer(answer).await.unwrap();
    }
}

/// The lead of the task's asked for on an agent.
pub fn asked(agent_id: &str) -> Asked {
    Asked {
        thread_id: THREAD.to_owned(),
        agent_id: agent_id.to_owned(),
        ..Asked::default()
    }
}

/// Waits until `done` says so, for up to 20 seconds of the computer's: what an agent's process does takes its time.
pub async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < end, "never: {what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Has a process stand still, or go on.
pub fn signal(pid: u32, signal: &str) {
    let said = std::process::Command::new("kill")
        .args([signal, &pid.to_string()])
        .status();
    assert!(said.unwrap().success());
}

/// Whether a process runs.
pub fn runs(pid: u32) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"));
    stat.is_ok_and(|stat| {
        !stat
            .rsplit(')')
            .next()
            .unwrap_or_default()
            .trim()
            .starts_with('Z')
    })
}

/// Whether a process was started with this argument, and still runs.
pub fn is_there(argument: &str) -> bool {
    let processes = std::fs::read_dir("/proc").unwrap().filter_map(Result::ok);
    let mut pids = processes.filter_map(|one| one.file_name().to_string_lossy().parse().ok());
    pids.any(|pid: u32| {
        let line = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        line.split(|byte| *byte == 0)
            .any(|word| word == argument.as_bytes())
            && runs(pid)
    })
}
