//! A task with one pull request on a code host in memory, listened to in a home of its own, and a lead that keeps what it is
//! told.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::processes::Processes;
use althar_agents::system::Variables;
use althar_connectors::code_hosts::branch_copy::{CopyMerge, CopyMerged, MergeInCopy};
use althar_connectors::http::{Fetch, NoReply, Request, Response};
use althar_connectors::model::{ChangeRequest, CheckState, Product};
use althar_connectors::products::info_of;
use althar_connectors::testing::{FakeCheck, FakePullRequest, FakeService, FakeServiceOptions};
use althar_domain::kinds;
use althar_git::environment::Environment;
use althar_git::{Git, Parts as GitParts};
use althar_kit::background::{AfterOpen, Scope};
use althar_kit::clock::SharedClock;
use althar_kit::machine::size::Size;
use althar_kit::machine::spawner::Lanes;
use althar_record::json::Json;
use althar_record::rusqlite::types::FromSql;
use althar_record::{Cause, Ledger, Writing, set};
use althar_rt_place::agents::Agents;
use althar_rt_place::connections::connectivity::Connectivity;
use althar_rt_place::connections::{
    self, Apps, CliTokens, CliTool, CliUnanswered, Connections, Connectors, Offered,
};
use althar_rt_place::going::NothingGoes;
use althar_rt_place::policy::revisions::Policies;
use althar_rt_place::secrets::{InMemory, Secrets as _};
use althar_rt_place::setups::{self, Setups};
use althar_rt_place::workers::back::{self, WorkBack};
use althar_rt_place::worktrees::bring_back::{self, Folders};
use althar_rt_place::worktrees::local::{self, Local};
use althar_rt_place::worktrees::room::Room;
use althar_rt_read::standing::line::Agent;
use althar_rt_read::standing::line::minding::{Minding, Session};
use althar_rt_read::{Queries, Reading};
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_store::follow_ups::{End, FollowUps};
use althar_rt_store::live::Live;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Artifacts, Config, Instance, Reads};
use althar_rt_workflow::busy::agents::OnTask;
use althar_rt_workflow::busy::{self, Busy};
use althar_rt_workflow::changes::lead::{Idle, Lead, Leave, Told};
use althar_rt_workflow::changes::merging::LANDING_EVERY;
use althar_rt_workflow::changes::ship::kept::KeptShips;
use althar_rt_workflow::changes::{self, Changes};
use althar_rt_workflow::drafts::{self, Drafts};
use althar_rt_workflow::errands::Errands;
use althar_rt_workflow::failed::Failed;
use althar_rt_workflow::line::{self, MergeLine, NobodyHears};
use althar_rt_workflow::pull_requests::tools::{self, PullRequestTools};
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use althar_tools::failure::{Failure, Fault};
use althar_tools::registry::{Answer, Call};
use althar_web::Secret;
use futures_util::future::BoxFuture;
use tokio::sync::mpsc;

use crate::support::home::{Home, PERSON, PROJECT};
use crate::workers::FakeWorkers;

const AT: &str = "2026-11-02T08:00:00.000Z";
pub const DEVICE: &str = "dev_00000000000000000000000000000001";
const SYSTEM: &str = "act_00000000000000000000000000000002";
pub const TASK: &str = "task_00000000000000000000000000000001";
pub const LINK: &str = "xlink_00000000000000000000000000000001";
/// Where the code host's API is.
const API: &str = "https://api.github.com";

fn id(kind: &str, number: u32) -> String {
    format!("{kind}_{number:032}")
}

/// The person, asking for something themselves.
pub fn person() -> Cause {
    Cause {
        actor_id: PERSON.to_owned(),
        command_id: None,
    }
}

/// A lead that keeps what it is told, in a runtime that runs agents or none: each waits on its thread, as one no turn has
/// taken yet.
pub struct Recorder {
    ledger: Ledger,
    pub told: Mutex<Vec<Told>>,
    pub hears: Mutex<bool>,
    pub running: Mutex<bool>,
    /// Whether one not running has a session to start again from.
    pub starts: Mutex<bool>,
    /// Its agent can't start.
    pub unstartable: Mutex<bool>,
    /// Telling it fails, once.
    pub fails: Mutex<bool>,
    /// Althar stops once it was told, before it hears so.
    pub stops: Mutex<bool>,
    /// How waiting for it to be done ends.
    pub idle: Mutex<Idle>,
    /// Asking whether it can be told panics, once.
    pub panics: Mutex<bool>,
    /// The commands leave was asked for, and what the person answers each, once they do.
    pub leave_asked: Mutex<Vec<String>>,
    pub answers: mpsc::UnboundedSender<Leave>,
    answered: tokio::sync::Mutex<mpsc::UnboundedReceiver<Leave>>,
}

impl Recorder {
    fn new(ledger: Ledger) -> Self {
        let (answers, answered) = mpsc::unbounded_channel();
        Self {
            leave_asked: Mutex::default(),
            answers,
            answered: tokio::sync::Mutex::new(answered),
            ledger,
            told: Mutex::default(),
            hears: Mutex::new(true),
            running: Mutex::new(true),
            starts: Mutex::new(true),
            unstartable: Mutex::new(false),
            fails: Mutex::new(false),
            stops: Mutex::new(false),
            idle: Mutex::new(Idle::Idle),
            panics: Mutex::new(false),
        }
    }
}

impl Lead for Recorder {
    fn hears(&self) -> bool {
        let panics = std::mem::take(&mut *self.panics.lock().unwrap());
        assert!(!panics, "a look that can’t be made");
        *self.hears.lock().unwrap()
    }

    fn running(&self, _: &str) -> bool {
        *self.running.lock().unwrap()
    }

    fn tell(&self, told: Told) -> BoxFuture<'_, Result<String, Failed>> {
        Box::pin(async move {
            if std::mem::take(&mut *self.fails.lock().unwrap()) {
                return Err(ActError::owed("a lead that can’t be told").into());
            }
            let waiting = keep(told.clone());
            let (input, anew) = self.ledger.write(None, waiting).await?;
            if anew {
                self.told.lock().unwrap().push(told);
            }
            if std::mem::take(&mut *self.stops.lock().unwrap()) {
                return Err(ActError::owed("what comes after a stop").into());
            }
            Ok(input)
        })
    }

    fn start_last(&self, _: String) -> BoxFuture<'_, Result<bool, Failed>> {
        Box::pin(async {
            if *self.unstartable.lock().unwrap() {
                return Err(ActError::owed("an agent that can’t start").into());
            }
            Ok(*self.starts.lock().unwrap())
        })
    }

    fn until_idle(&self, _: String, _: Duration) -> BoxFuture<'_, Idle> {
        Box::pin(async { *self.idle.lock().unwrap() })
    }

    fn asks_leave(&self, _: String, _: String, command: String) -> BoxFuture<'_, Leave> {
        Box::pin(async {
            self.leave_asked.lock().unwrap().push(command);
            let answer = self.answered.lock().await.recv().await;
            answer.unwrap_or(Leave::Gone)
        })
    }
}

/// What a lead is told, as a message waiting on its thread; and whether it wasn't told by that command already.
fn keep(
    told: Told,
) -> impl FnOnce(&Writing<'_>) -> Result<(String, bool), ActError> + Send + 'static {
    move |writing: &Writing<'_>| {
        let by = "SELECT id FROM user_inputs WHERE command_id = ?1";
        let before = writing.read(|connection| {
            let before = first(connection, by, [&told.command_id], |row| row.get(0));
            before.map_err(ActError::from)
        })?;
        if let Some(before) = before {
            return Ok((before, false));
        }
        let (input, at) = (writing.id::<kinds::UserInput>()?, writing.timestamp()?);
        let next = "SELECT count(*) + 1 FROM user_inputs WHERE thread_id = ?1";
        let sequence = writing.read(|connection| {
            let next = first(connection, next, [&told.thread_id], |row| row.get(0));
            next.map_err(ActError::from)
        })?;
        writing.insert(&set!("user_inputs";
            "id" => input.clone(),
            "project_id" => PROJECT.to_owned(),
            "thread_id" => told.thread_id,
            "sequence" => sequence.unwrap_or(1_i64),
            "command_id" => told.command_id,
            "disposition" => "after_current".to_owned(),
            "body" => told.body,
            "author_actor_id" => SYSTEM.to_owned(),
            "state" => if told.note { "noted" } else { "queued" }.to_owned(),
            "accepted_at" => at,
        ))?;
        Ok((input, true))
    }
}

/// The agents of other tasks, at work or not.
#[derive(Default)]
pub struct Others(Mutex<Vec<OnTask>>);

impl Others {
    /// So many are, each in a turn on a task of its own.
    pub fn work(&self, many: u32) {
        let one = |n: u32| OnTask {
            session: Session {
                agent: Agent {
                    task_id: id("task", 100 + n),
                    review: false,
                    helper: None,
                },
                in_turn: true,
                takes_turns: true,
                left: Vec::new(),
                left_works: true,
                next_lead: None,
                out: None,
                session_id: id("sess", 100 + n),
                of: "claude".to_owned(),
                thread_id: id("thr", 100 + n),
            },
            pid: None,
        };
        *self.0.lock().unwrap() = (0..many).map(one).collect();
    }
}

impl busy::agents::Agents for Others {
    fn on_tasks(&self) -> Vec<OnTask> {
        self.0.lock().unwrap().clone()
    }

    fn wake(&self, _: &str) {}

    fn retire_idle<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, bool> {
        Box::pin(async { false })
    }

    fn start_last<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<bool, SessionError>> {
        Box::pin(async { Ok(false) })
    }
}

struct NoNetwork;

impl Fetch for NoNetwork {
    fn fetch(&self, _: Request) -> BoxFuture<'_, Result<Response, NoReply>> {
        Box::pin(async { Err(NoReply("Error: no network here")) })
    }
}

struct NoTools;

impl CliTokens for NoTools {
    fn token<'a>(
        &'a self,
        _: CliTool,
        _: &'a str,
    ) -> BoxFuture<'a, Result<Option<Secret>, CliUnanswered>> {
        Box::pin(async { Ok(None) })
    }
}

struct NoCopies;

impl MergeInCopy for NoCopies {
    fn merge(&self, _: CopyMerge) -> BoxFuture<'_, CopyMerged> {
        Box::pin(async { CopyMerged::Refused("no copies here".to_owned()) })
    }
}

pub struct Stage {
    pub home: Home,
    /// What closes as Althar stops.
    open: Arc<Scope>,
    /// How often it has started.
    launches: u32,
    pub host: Arc<FakeService>,
    /// A tracker of its own, for a test that connects it.
    pub tracker: Arc<FakeService>,
    pub lead: Arc<Recorder>,
    pub others: Arc<Others>,
    /// The workers tasks may be placed on.
    pub workers: Arc<FakeWorkers>,
    /// The places among the agents at work.
    pub busy: Busy,
    pub changes: Changes,
    /// The Ships kept for after its lead's turn, which its stop lets go of.
    pub kept: KeptShips,
    /// The merge line, which a test of it begins.
    pub line: MergeLine,
    pub queries: Queries,
    pub follow_ups: FollowUps,
    /// What its agents call of pull requests.
    tools: PullRequestTools,
    /// What does what the person asks for, once.
    errands: Arc<Errands>,
}

/// The person's message in the turn at hand, once they said something (`Stage::word`).
pub const WORD: &str = "input_00000000000000000000000000000009";

/// Who calls a tool.
fn access(role: Role) -> Access {
    Access {
        role,
        project_id: PROJECT.to_owned(),
        thread_id: id("thr", 1),
        session_id: id("ses", 1),
        task_id: (role == Role::Lead).then(|| TASK.to_owned()),
        turn: None,
    }
}

/// A check called `test`, ended as `state` says.
pub fn check(state: CheckState) -> FakeCheck {
    FakeCheck::new("test", state)
}

impl Stage {
    pub async fn new() -> Self {
        Self::on(FakeServiceOptions::of(Product::GitHub)).await
    }

    /// One on a host as `options` say it, with the task's pull request, #1, open.
    pub async fn on(options: FakeServiceOptions) -> Self {
        let home = Home::of(&Json::Null);
        let host = Arc::new(FakeService::new(options));
        host.add_repository(&["meridian", "api"]);
        let change = host.add_pull_request(FakePullRequest {
            path: vec!["meridian".to_owned(), "api".to_owned()],
            title: "Round up".to_owned(),
            author: "you".to_owned(),
            source: Some("althar/round-up".to_owned()),
            head_sha: Some("a".repeat(40)),
            ..FakePullRequest::default()
        });
        seed(&home, &change);
        let tracker = Arc::new(FakeService::new(FakeServiceOptions::of(Product::Linear)));
        let lead = Arc::new(Recorder::new(home.ledger.clone()));
        let open = Arc::new(home.scope.child());
        let others = Arc::new(Others::default());
        let kept = KeptShips::default();
        let workers = Arc::new(FakeWorkers::default());
        let begun = begin(
            (&home, 1),
            &open,
            (&host, &tracker),
            (&lead, &others, &kept, &workers),
        )
        .await;
        let (busy, (changes, line, queries, follow_ups, tools, errands)) = begun;
        follow_ups.resume().await;
        Self {
            home,
            open,
            launches: 1,
            host,
            tracker,
            lead,
            others,
            workers,
            busy,
            changes,
            kept,
            line,
            queries,
            follow_ups,
            tools,
            errands,
        }
    }

    /// Keeps a file in the store, as what an agent hands back is.
    pub async fn artifact(&self, bytes: Vec<u8>) -> althar_rt_store::artifacts::Put {
        let artifacts = &self.queries.reading.config.artifacts;
        artifacts.put(bytes).await.expect("it is kept")
    }

    /// Althar stops, and starts again, giving what an earlier launch owed.
    pub async fn starts_again(&mut self) {
        self.starts_listening().await;
        self.follow_ups.resume().await;
        self.home.background.settled().await;
    }

    /// Althar stops, and starts again up to where what follows from an end is given: until it is, nothing follows.
    pub async fn starts_listening(&mut self) {
        self.open.close().await;
        self.open = Arc::new(self.home.scope.child());
        self.launches += 1;
        let begun = begin(
            (&self.home, self.launches),
            &self.open,
            (&self.host, &self.tracker),
            (&self.lead, &self.others, &self.kept, &self.workers),
        );
        (
            self.busy,
            (
                self.changes,
                self.line,
                self.queries,
                self.follow_ups,
                self.tools,
                self.errands,
            ),
        ) = begun.await;
        self.home.background.settled().await;
    }

    /// The person says something in the agents' thread, which begins the turn at hand: their word, `WORD`.
    pub fn word(&self) {
        let (turn, thread, session) = (id("turn", 9), id("thr", 1), id("ses", 1));
        self.run(&format!(
            "INSERT INTO user_inputs (id, project_id, thread_id, sequence, command_id, body, author_actor_id, disposition, state,
                 sender_kind, accepted_at)
               VALUES ('{WORD}', '{PROJECT}', '{thread}', 900, '{command}', 'Release it.', '{PERSON}', 'after_current', 'delivered',
                 'window', '{AT}');
             INSERT INTO turn_deliveries (id, project_id, thread_id, provider_session_id, origin, state, controller_generation, requested_at)
               VALUES ('{turn}', '{PROJECT}', '{thread}', '{session}', 'person', 'delivered', 1, '{AT}');
             INSERT INTO turn_delivery_inputs (delivery_id, user_input_id, project_id, position) VALUES ('{turn}', '{WORD}', '{PROJECT}', 1);",
            command = id("cmd", 900),
        ));
    }

    /// Keeps an errand of `steps` on the person's word, giving its id.
    pub async fn keeps(&self, steps: serde_json::Value) -> String {
        let Ok(Json::List(steps)) = Json::parse(&steps.to_string()) else {
            panic!("steps are a list");
        };
        let access = access(Role::Coordinator);
        self.errands.keep(&access, WORD, steps).await.unwrap()
    }

    /// What the coordinator hears of a tool the person asks for, on their word.
    pub async fn asks(&self, key: &str, mut input: serde_json::Value) -> Result<String, String> {
        input["message"] = WORD.into();
        let call = Call {
            input: serde_json::from_value(input).ok(),
            access: access(Role::Coordinator),
        };
        let handlers = tools::handlers(&self.tools);
        let todo = match handlers.asked(key, call).await.unwrap() {
            Ok(todo) => todo,
            Err(Failure::Refused(said)) => return Err(said),
            Err(Failure::Failed(fault)) => return Err(fault.message.unwrap()),
            Err(Failure::Died(why)) => panic!("{key} died: {why}"),
        };
        let done = self.errands.execute(&access(Role::Coordinator), todo).await;
        done.map_err(|failed| failed.says())
    }

    /// What an agent hears of a call: what the tool of `key` answers, or why not.
    pub async fn calls(&self, key: &str, input: serde_json::Value) -> Result<String, String> {
        let leads = ["hand_checks_to_person", "push_to_pull_request"];
        let role = match key.ends_with("(lead)") || leads.contains(&key) {
            true => Role::Lead,
            false => Role::Coordinator,
        };
        let input = serde_json::from_value(input).ok();
        let access = access(role);
        let call = Call { input, access };
        let handlers = tools::handlers(&self.tools);
        match handlers.done(key, call).await.unwrap() {
            Ok(Answer::Text(said)) => Ok(said),
            Ok(_) => panic!("{key} says no words"),
            Err(Failure::Refused(said)) => Err(said),
            Err(Failure::Failed(fault)) => Err(fault.message.unwrap()),
            Err(Failure::Died(why)) => panic!("{key} died: {why}"),
        }
    }

    /// Asks about the pull request now, and waits until Althar has.
    pub async fn look(&self) {
        self.changes.refresh(TASK);
        self.home.background.settled().await;
    }

    /// One agent works at once, and another task's does.
    pub fn one_place_taken(&self) {
        self.run(&format!(
            "INSERT INTO settings (key, value, updated_at) VALUES ('agents_at_once', '1', '{AT}')"
        ));
        self.others.work(1);
    }

    /// So many looks.
    pub async fn looks(&self, times: usize) {
        for _ in 0..times {
            self.look().await;
        }
    }

    /// A turn of all that is due.
    pub async fn turn(&self) {
        self.home.background.tick("Changes.listen").await.unwrap();
        self.home.background.settled().await;
    }

    /// So many seconds go by.
    pub async fn later(&self, seconds: u64) {
        self.home.clock.advance(Duration::from_secs(seconds)).await;
        self.home.background.settled().await;
    }

    /// Time goes by a look at a time until nothing is under way: what waits for a merge to land reads the record between its
    /// looks, so it may not sleep again until after the clock has moved.
    pub async fn lands(&self) {
        let settled = self.home.background.settled();
        tokio::pin!(settled);
        loop {
            self.home.clock.advance(LANDING_EVERY).await;
            let a_moment = tokio::time::sleep(Duration::from_millis(5));
            tokio::select! {
                () = &mut settled => return,
                () = a_moment => {}
            }
        }
    }

    /// What its lead was told since this was last asked: each in its words, and whether as a note.
    pub fn told(&self) -> Vec<(String, bool)> {
        let told = std::mem::take(&mut *self.lead.told.lock().unwrap());
        told.into_iter().map(|one| (one.body, one.note)).collect()
    }

    /// The words of the lines on the task's thread, in order.
    pub fn lines(&self) -> Vec<String> {
        let all = "SELECT coalesce(content ->> '$.title', '') || coalesce(': ' || (content ->> '$.text'), '')
            FROM thread_items ORDER BY sequence";
        self.column(all)
    }

    pub fn column<T: FromSql>(&self, query: &str) -> Vec<T> {
        let mut statement = self.home.beside.prepare(query).unwrap();
        let rows = statement.query_map([], |row| row.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    }

    pub fn one<T: FromSql>(&self, query: &str) -> T {
        self.column(query).pop().expect("a row")
    }

    pub fn run(&self, sql: &str) {
        self.home.beside.execute_batch(sql).unwrap();
    }
}

/// Git, with none of this computer's own settings.
pub fn quiet_git(clock: SharedClock) -> Git {
    let quiet = [
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ];
    let own = std::env::vars().filter(|(name, _)| !name.starts_with("GIT_"));
    let own = own.chain(quiet.map(|(name, value)| (name.to_owned(), value.to_owned())));
    Git::new(GitParts {
        spawner: Arc::new(Lanes::new()),
        clock,
        opened: AfterOpen::immediate(),
        environment: Environment::of(own),
    })
}

/// What a launch begins, but its places.
type Begun = (
    Changes,
    MergeLine,
    Queries,
    FollowUps,
    PullRequestTools,
    Arc<Errands>,
);

async fn begin(
    (home, launch): (&Home, u32),
    open: &Arc<Scope>,
    (host, tracker): (&Arc<FakeService>, &Arc<FakeService>),
    (lead, others, kept, workers): (&Arc<Recorder>, &Arc<Others>, &KeptShips, &Arc<FakeWorkers>),
) -> (Busy, Begun) {
    let reads = Reads::new(home.ledger.store().clone());
    let instance = Instance {
        workspace_id: id("ws", 1),
        device_id: DEVICE.to_owned(),
        person_id: PERSON.to_owned(),
        system_id: SYSTEM.to_owned(),
        coordinator_id: PERSON.to_owned(),
    };
    let git = quiet_git(home.clock.shared());
    let folders = Arc::new(Folders::new(bring_back::Parts {
        git: git.clone(),
        ledger: home.ledger.clone(),
        instance: instance.clone(),
        worktree_root: home.root().join("trees").into(),
        room: Room::default(),
    }));
    let setups = Setups::new(setups::Parts {
        ledger: home.ledger.clone(),
        instance: instance.clone(),
        workers: std::sync::Arc::new(althar_rt_workers::enrolled::NoWorkers),
        launch: id("rt", 1).as_str().into(),
        processes: Processes::new(&home.background, Variables::of_this_process()),
        shell: None,
        within: None,
        teardown_within: None,
        background: home.background.clone(),
        scope: home.scope.child(),
    });
    let local = Local::new(local::Parts {
        git: git.clone(),
        ledger: home.ledger.clone(),
        instance: instance.clone(),
        worktree_root: home.root().join("trees").into(),
        room: Room::default(),
        folders,
        setups,
    });
    let config = Config {
        worktree_root: home.root().join("trees").into(),
        artifacts: Artifacts::new(home.root().join("artifacts")),
        app_version: String::new(),
        machine: Size::here(),
    };
    let reading = Reading::new(instance.clone(), config, home.clock.shared());
    let work_back = WorkBack::new(back::Parts {
        sends: workers.clone(),
        ledger: home.ledger.clone(),
        reads: reads.clone(),
        instance: instance.clone(),
        git: git.clone(),
        clock: home.clock.shared(),
        not_back: reading.not_back.clone(),
        says: |code| serde_json::to_string(code).unwrap(),
    });
    let secrets = InMemory::default();
    let token = Secret::new("made-up-for-a-test");
    secrets.set("its-token", token).await.unwrap();
    let made = host.clone();
    let github = Offered {
        info: *info_of(Product::GitHub),
        make: Some(Arc::new(move |_| made.adapter())),
        access: None,
    };
    let tracks = tracker.clone();
    let linear = Offered {
        info: *info_of(Product::Linear),
        make: Some(Arc::new(move |_| tracks.adapter())),
        access: None,
    };
    let live = Connectors::live(
        Apps {
            client_ids: HashMap::new(),
            github: None,
        },
        Arc::new(NoNetwork),
        Arc::new(NoTools),
        Arc::new(NoCopies),
    );
    let connections = Connections::begin(connections::Parts {
        ledger: home.ledger.clone(),
        reads: reads.clone(),
        instance: Arc::new(instance.clone()),
        secrets: Arc::new(secrets),
        connectors: Arc::new(Connectors {
            products: vec![github, linear],
            callback_port: 0,
            ..live
        }),
        git: git.clone(),
        background: home.background.clone(),
        scope: open.clone(),
        after_open: AfterOpen::immediate(),
    })
    .await;
    let launch_id = id("rt", launch);
    let queries = Queries::new(reading, reads.clone(), git.clone());
    // Nothing else of the runtime's follows here.
    let follow_ups = FollowUps::followed(
        home.ledger.clone(),
        home.background.clone(),
        open.child(),
        launch_id.clone(),
        |end, _| match end {
            End::ChangeClosed(_) => &["Changes.followUpstream"],
            _ => &["Changes.afterEnd"],
        },
    );
    let busy = Busy::new(busy::Parts {
        ledger: home.ledger.clone(),
        machine: Size {
            cores: 8,
            memory: 32 * 1024 * 1024 * 1024,
        },
        connectivity: Connectivity::default(),
        minding: Minding::default(),
        agents: others.clone(),
        gives: true,
        pressure: None,
    });
    busy.begin(&home.background, open, &Live::new(), &follow_ups);
    let changes = Changes::new(changes::Parts {
        ledger: home.ledger.clone(),
        connections: connections.clone(),
        git: git.clone(),
        clock: home.clock.shared(),
        queries: queries.clone(),
        policies: Policies::new(home.ledger.clone(), reads, instance.clone()),
        follow_ups: follow_ups.clone(),
        instance: instance.clone(),
        going: Arc::new(NothingGoes),
        lead: lead.clone(),
        launch_id: launch_id.clone(),
        agents: Agents::new([]),
        models: Arc::new(|| Box::pin(async { Vec::new() })),
        local: Arc::new(local),
        background: home.background.clone(),
        scope: open.child(),
        after_open: AfterOpen::immediate(),
        says: Arc::new(|failed| failed.says()),
        busy: busy.clone(),
        kept_ships: kept.clone(),
        work_back,
    });
    changes.reconcile().await;
    changes.begin();
    changes.follow_ends();
    changes.follow_closes();
    changes.sweep();
    let errands = Arc::new(Errands::new(
        home.ledger.clone(),
        instance.clone(),
        launch_id.clone(),
        home.clock.shared(),
    ));
    let line = MergeLine::new(line::Parts {
        ledger: home.ledger.clone(),
        instance: instance.clone(),
        errands: errands.clone(),
        connections: connections.clone(),
        git: git.clone(),
        clock: home.clock.shared(),
        changes: changes.clone(),
        hears: Arc::new(NobodyHears),
        background: home.background.clone(),
        scope: open.child(),
        after_open: AfterOpen::immediate(),
    });
    busy.launched();
    let drafts = Drafts::new(drafts::Parts {
        ledger: home.ledger.clone(),
        instance: instance.clone(),
        connections: connections.clone(),
        git: git.clone(),
        clock: home.clock.shared(),
        agents: Agents::new([]),
        going: Arc::new(NothingGoes),
        lead: lead.clone(),
        follow_ups: follow_ups.clone(),
        launch_id,
    });
    changes.moves_issues_with(drafts.clone());
    let tools = PullRequestTools::default();
    tools.stand_on(tools::Parts {
        changes: changes.clone(),
        drafts,
        ledger: home.ledger.clone(),
        reads: Reads::new(home.ledger.store().clone()),
        instance,
        connections,
        git,
        clock: home.clock.shared(),
        line: line.clone(),
        errands: errands.clone(),
        worktree_root: home.root().join("trees").into(),
        says: |failed| Fault::of("Failed", &failed.says()),
    });
    home.background.settled().await;
    (busy, (changes, line, queries, follow_ups, tools, errands))
}

/// A task at work with a pull request opened for it, listened to.
fn seed(home: &Home, change: &ChangeRequest) {
    let snapshot = format!(
        r##"{{"number":1,"title":"Round up","url":"{}","state":"open","draft":false,"headSha":"{}","additions":null,
            "deletions":null,"changedFiles":null,"repository":["meridian","api"],
            "words":{{"noun":"pull request","short":"PR","prefix":"#"}},"checks":null}}"##,
        change.url,
        change.head_sha.as_deref().unwrap(),
    );
    let sql = format!(
        "INSERT INTO devices (id, name, created_at) VALUES ('{DEVICE}', 'Mac', '{AT}');
         INSERT INTO actors (id, kind, display_name, created_at) VALUES ('{PERSON}', 'person', 'You', '{AT}'),
           ('{SYSTEM}', 'system', 'Althar', '{AT}');
         INSERT INTO projects (id, slug, name, created_by_actor_id, created_at)
           VALUES ('{PROJECT}', 'meridian', 'Meridian', '{PERSON}', '{AT}');
         INSERT INTO runtime_instances (id, device_id, pid, app_version, started_at)
           VALUES ('{launch}', '{DEVICE}', 1, '1', '{AT}'), ('{next}', '{DEVICE}', 2, '1', '{AT}'),
             ('{last}', '{DEVICE}', 3, '1', '{AT}');
         INSERT INTO connections (id, device_id, product, web_url, api_url, account_id, account_login, auth, credential_ref,
             state, created_at, updated_at)
           VALUES ('{connection}', '{DEVICE}', 'github', 'https://github.com', '{API}', '1', 'you', 'token', 'its-token',
             'connected', '{AT}', '{AT}');
         INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at)
           VALUES ('{TASK}', '{PROJECT}', 'Round up', 'round-up', 'open', '{PERSON}', '{AT}');
         INSERT INTO threads (id, project_id, kind, task_id, created_at) VALUES ('{thread}', '{PROJECT}', 'task', '{TASK}', '{AT}');
         INSERT INTO external_links (id, project_id, task_id, connection_id, product, kind, external_id, ref, key, url, snapshot,
             listening, cursor, created_at, updated_at, state)
           VALUES ('{LINK}', '{PROJECT}', '{TASK}', '{connection}', 'github', 'change', '{external}', 'meridian/api#1', '#1',
             '{url}', '{snapshot}', 1, '2026-01-01T00:00:00.000Z', '{AT}', '{AT}', 'open');",
        launch = id("rt", 1),
        next = id("rt", 2),
        last = id("rt", 3),
        connection = id("conn", 1),
        thread = id("thr", 1),
        external = change.id,
        url = change.url,
    );
    home.beside.execute_batch(&sql).unwrap();
}
