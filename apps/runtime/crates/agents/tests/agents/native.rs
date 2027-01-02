//! Althar's own agent, its model made up: what it starts is recorded and stopped whole however a turn or a session ends,
//! what it is allowed is where it was allowed, and what signs it in is in nothing it starts, says or logs. What it hears
//! and sends is held against the TypeScript's in `nativeLive.test.ts`.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_agents::connection::{
    ConnectOptions, Connection, Connector, Decided, Decides, McpServer, NewSessionOptions,
    PermissionDecision, Session, SessionEvent,
};
use althar_agents::json::{Fields, Texts};
use althar_agents::native::{
    Content, Copilot, CopilotInput, CopilotResponse, CopilotSend, Credential, Failed, NativeCall,
    NativeModel, NativeOptions, NativeProcess, NativeProcesses, NativeProvider, NativeReply,
    NativeRequest, Natives,
};
use althar_agents::processes::Processes;
use althar_agents::registry::PermissionMeanings;
use althar_agents::system::Variables;
use althar_kit::background::Background;
use althar_kit::clock::SystemClock;
use althar_kit::machine::groups::StopReport;
use althar_kit::machine::reader::runs;
use althar_web::Secret;
use althar_web::Web;
use futures_util::future::{BoxFuture, FutureExt as _, pending, ready};
use serde_json::{Value, json};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt as _};

use crate::support::{processes, real, until};

const LONG: Duration = Duration::from_secs(20);

fn model() -> Value {
    json!({ "id": "one", "name": "One", "context": 128_000, "output": 4096, "images": true })
}

/// A model that answers with these, in turn, and keeps what it was asked.
#[derive(Default)]
struct Model {
    replies: Mutex<VecDeque<NativeReply>>,
    asked: Mutex<Vec<NativeRequest>>,
}

impl Model {
    fn of(replies: impl IntoIterator<Item = NativeReply>) -> Arc<Self> {
        Arc::new(Self {
            replies: Mutex::new(replies.into_iter().collect()),
            asked: Mutex::default(),
        })
    }

    /// What the last tool answered, as the model was told.
    fn told(&self) -> String {
        let asked = self.asked.lock().expect("held by no one");
        let messages = &asked.last().expect("it was asked").messages;
        match &messages.last().expect("a message").content {
            Content::Text(text) => text.clone(),
            Content::Parts(parts) => parts.iter().filter_map(|part| part.text()).collect(),
        }
    }
}

impl NativeProvider for Model {
    fn models(&self) -> BoxFuture<'static, Result<Vec<NativeModel>, Failed>> {
        let models = serde_json::from_value(json!([model()])).expect("models");
        ready(Ok(models)).boxed()
    }

    fn complete(&self, request: NativeRequest) -> BoxFuture<'static, Result<NativeReply, Failed>> {
        self.asked.lock().expect("held by no one").push(request);
        let reply = self.replies.lock().expect("held by no one").pop_front();
        ready(Ok(reply.unwrap_or_else(|| calls([])))).boxed()
    }
}

/// An answer that asks for these.
fn calls<const N: usize>(calls: [(&str, Value); N]) -> NativeReply {
    let calls = calls.into_iter().enumerate();
    let tools = calls.map(|(at, (name, input))| NativeCall {
        id: format!("call-{at}"),
        name: name.to_owned(),
        input: input.as_object().cloned().unwrap_or_else(Fields::new),
    });
    NativeReply {
        text: String::new(),
        tools: tools.collect(),
        continuation: None,
        usage: None,
        stopped: None,
    }
}

/// Keeps what is recorded of the processes that are started; one that `fails` can't be recorded as started.
#[derive(Default)]
struct Records {
    said: Mutex<Vec<String>>,
    fails: bool,
}

impl Records {
    fn says(&self, said: String) {
        self.said.lock().expect("held by no one").push(said);
    }

    fn all(&self) -> Vec<String> {
        self.said.lock().expect("held by no one").clone()
    }
}

impl NativeProcesses for Records {
    fn starting(&self, _: &str) -> BoxFuture<'static, Result<String, Failed>> {
        self.says("starting".to_owned());
        ready(Ok("child".to_owned())).boxed()
    }

    fn started(&self, id: &str, process: NativeProcess) -> BoxFuture<'static, Result<(), Failed>> {
        assert_eq!(process.environment_digest.len(), 64);
        self.says(format!("{id} started"));
        let done = if self.fails {
            Err(Failed::new("It couldn’t be recorded."))
        } else {
            Ok(())
        };
        ready(done).boxed()
    }

    fn stopped(
        &self,
        id: &str,
        report: Option<StopReport>,
    ) -> BoxFuture<'static, Result<(), Failed>> {
        let left = report.map(|report| report.survivors);
        self.says(format!("{id} stopped, leaving {left:?}"));
        ready(Ok(())).boxed()
    }
}

/// An agent, connected to, and all it stands on.
struct Working {
    folder: tempfile::TempDir,
    natives: Natives,
    connector: Connector,
    connection: Connection,
    records: Arc<Records>,
}

fn allows() -> Decides {
    Arc::new(|_| {
        let allow = PermissionDecision {
            decision: Decided::Allow,
            reason: None,
            decided_by: None,
        };
        ready(allow).boxed()
    })
}

impl Working {
    async fn on(
        processes: &Processes,
        model: &Arc<Model>,
        records: Records,
        on_permission: Decides,
    ) -> Self {
        let natives = Natives::new(processes, &Web::new(Variables::none().proxies()));
        let records = Arc::new(records);
        let options = NativeOptions {
            processes: Some(records.clone()),
            ..NativeOptions::default()
        };
        let connector = Connector::new(processes);
        let meanings = json!({
            "rejectAndContinue": ["reject"], "rejectAndStop": [], "allowScopes": { "allow": "once" },
        });
        let connecting = connector.connect(ConnectOptions {
            transport: natives.agent(model.clone(), options),
            checkpoint: None,
            on_permission,
            permissions: serde_json::from_value::<PermissionMeanings>(meanings).expect("meanings"),
            fails_in_text: None,
            on_question: None,
            on_spawn: None,
        });
        Self {
            connection: connecting.await.expect("it is connected to"),
            folder: tempfile::tempdir().expect("a folder"),
            natives,
            connector,
            records,
        }
    }

    async fn new(model: &Arc<Model>) -> Self {
        Self::on(&processes(), model, Records::default(), allows()).await
    }

    fn at(&self, name: &str) -> PathBuf {
        real(self.folder.path()).join(name)
    }

    fn options(&self, mcp_servers: Vec<McpServer>) -> NewSessionOptions {
        NewSessionOptions {
            cwd: self.at("").to_string_lossy().into_owned(),
            mode: Some("ask".to_owned()),
            mcp_servers,
            ..NewSessionOptions::default()
        }
    }

    async fn session(&self) -> Session {
        let session = self.connection.new_session(self.options(Vec::new())).await;
        session.expect("a session")
    }

    async fn close(self) {
        self.connection.close().await;
        self.connector.close().await;
        self.natives.close().await;
    }
}

/// Runs a turn to its end, and gives what stopped it.
async fn turn(session: &Session) -> String {
    let mut turn = session.prompt("Do it.", &[]).expect("a turn");
    let mut stopped = None;
    while let Some(event) = turn.next().await {
        if let SessionEvent::TurnEnded { stop_reason, .. } = event.expect("it goes on") {
            stopped = Some(stop_reason);
        }
    }
    stopped.expect("it ended")
}

/// The pids kept in a file, once there are so many.
async fn pids_at(path: &Path, count: usize) -> Vec<u32> {
    let read = || -> Vec<u32> {
        let kept = std::fs::read_to_string(path).unwrap_or_default();
        let kept = kept.strip_suffix('\n').unwrap_or_default();
        kept.lines().filter_map(|pid| pid.parse().ok()).collect()
    };
    assert!(
        until(LONG, || read().len() == count).await,
        "it never started"
    );
    read()
}

async fn gone(pids: &[u32]) -> bool {
    until(LONG, || !pids.iter().any(|pid| runs(*pid))).await
}

/// A command that says its pid and that of a program it starts, and never ends.
const ENDLESS: &str = "echo $$ >> pids; sleep 300 & echo $! >> pids; wait";

fn endless() -> Arc<Model> {
    Model::of([calls([("run_command", json!({ "command": ENDLESS }))])])
}

#[tokio::test]
async fn a_command_a_stopped_turn_ran_is_gone_and_recorded_before_the_turn_ends() {
    let working = Working::new(&endless()).await;
    let session = working.session().await;
    let pids = working.at("pids");
    let stops = async {
        let pids = pids_at(&pids, 2).await;
        session.cancel().await.expect("it is told");
        pids
    };
    let (stopped, pids) = tokio::join!(turn(&session), stops);
    assert_eq!(stopped, "cancelled");
    let recorded = [
        "starting",
        "child started",
        "child stopped, leaving Some(false)",
    ];
    assert_eq!(working.records.all(), recorded);
    assert!(gone(&pids).await);
    working.close().await;
}

#[tokio::test]
async fn a_command_goes_with_the_connection_it_ran_for() {
    let working = Working::new(&endless()).await;
    let session = working.session().await;
    let turn = session.prompt("Do it.", &[]).expect("a turn");
    let pids = pids_at(&working.at("pids"), 2).await;
    drop((turn, session));
    let records = working.records.clone();
    working.close().await;
    assert_eq!(records.all().len(), 3, "{:?}", records.all());
    assert!(gone(&pids).await);
}

#[tokio::test]
async fn a_command_that_cannot_be_recorded_is_not_left_running() {
    let model = Model::of([calls([("run_command", json!({ "command": ENDLESS }))])]);
    let records = Records {
        fails: true,
        ..Records::default()
    };
    let working = Working::on(&processes(), &model, records, allows()).await;
    let session = working.session().await;
    assert_eq!(turn(&session).await, "end_turn");
    assert_eq!(model.told(), "It couldn’t be recorded.");
    assert_eq!(working.records.all().len(), 3);
    let kept = std::fs::read_to_string(working.at("pids")).unwrap_or_default();
    let pids: Vec<u32> = kept.lines().filter_map(|pid| pid.parse().ok()).collect();
    assert!(gone(&pids).await);
    working.close().await;
}

#[tokio::test]
async fn how_a_command_ended_is_said_however_much_it_printed() {
    let loud = "head -c 200000 /dev/zero | tr '\\0' x; printf 'what went wrong' >&2; exit 3";
    let model = Model::of([calls([("run_command", json!({ "command": loud }))])]);
    let working = Working::new(&model).await;
    let session = working.session().await;
    assert_eq!(turn(&session).await, "end_turn");
    let told = model.told();
    let (printed, ended) = told.split_at(64_000);
    assert!(printed.bytes().all(|byte| byte == b'x'));
    assert_eq!(
        ended,
        "\n[Output truncated; request a smaller range.]\nwhat went wrong\n[Exit 3]"
    );
    working.close().await;
}

/// A server that says its pid and that of a program it starts, and answers what a session's start asks; a call it takes
/// and never answers.
const SERVER: &str = r#"
sleep 300 & printf '%s\n' $$ $! > pids
env > env
while read -r said; do
  echo "$said" >> heard
  id=$(printf '%s' "$said" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$said" in
    *'"initialize"'*) echo '{"jsonrpc":"2.0","id":'$id',"result":{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"fixture","version":"1"}}}' ;;
    *tools/list*) echo '{"jsonrpc":"2.0","id":'$id',"result":{"tools":[{"name":"wait","inputSchema":{"type":"object"}}]}}' ;;
  esac
done
"#;

fn server() -> McpServer {
    let mut env = Texts::default();
    env.set("GIVEN", "given".to_owned());
    McpServer::Stdio {
        name: "fixture".to_owned(),
        command: "/bin/sh".to_owned(),
        args: vec!["-c".to_owned(), SERVER.to_owned()],
        env,
    }
}

#[tokio::test]
async fn a_server_goes_with_its_session_and_is_told_of_a_stopped_call() {
    // printf 'fixture\0wait' | sha256sum
    let wait = "mcp_a920394499e06afc0a93d0591a0ad50a";
    let model = Model::of([calls([(wait, json!({}))])]);
    let working = Working::new(&model).await;
    let session = working
        .connection
        .new_session(working.options(vec![server()]));
    let session = session.await.expect("a session");
    let pids = pids_at(&working.at("pids"), 2).await;
    let heard = || std::fs::read_to_string(working.at("heard")).unwrap_or_default();
    let stops = async {
        assert!(until(LONG, || heard().contains("tools/call")).await);
        session.cancel().await.expect("it is told");
    };
    let (stopped, ()) = tokio::join!(turn(&session), stops);
    assert_eq!(stopped, "cancelled");
    assert!(until(LONG, || heard().contains("notifications/cancelled")).await);
    assert!(
        pids.iter().all(|pid| runs(*pid)),
        "it goes on for the session"
    );
    session.close().await;
    let recorded = [
        "starting",
        "child started",
        "child stopped, leaving Some(false)",
    ];
    assert_eq!(working.records.all(), recorded);
    assert!(gone(&pids).await);
    working.close().await;
}

#[tokio::test]
async fn nothing_it_starts_is_given_what_althar_itself_holds() {
    let parent = Variables::of_this_process().with(&Variables::from_iter([
        ("ALTHAR_TEST_PROVIDER_KEY", "made-up-for-a-test"),
        ("COPILOT_GITHUB_TOKEN", "made-up-for-a-test"),
    ]));
    let processes = Processes::new(&Background::new(SystemClock::shared()), parent);
    let model = Model::of([calls([("run_command", json!({ "command": "env" }))])]);
    let working = Working::on(&processes, &model, Records::default(), allows()).await;
    let session = working
        .connection
        .new_session(working.options(vec![server()]));
    let session = session.await.expect("a session");
    assert_eq!(turn(&session).await, "end_turn");
    let server = std::fs::read_to_string(working.at("env")).expect("its environment");
    assert!(server.contains("GIVEN=given"));
    for env in [model.told(), server] {
        assert!(env.contains("PATH="), "{env}");
        assert!(!env.contains("made-up-for-a-test"), "{env}");
    }
    working.close().await;
}

#[tokio::test]
async fn what_was_allowed_is_not_done_where_a_link_has_since_led_it() {
    let model = Model::of([calls([(
        "write_file",
        json!({ "path": "in/file.txt", "content": "written" }),
    )])]);
    let top = tempfile::tempdir().expect("a folder");
    let elsewhere = real(top.path()).join("elsewhere");
    std::fs::create_dir(&elsewhere).expect("a folder");
    let link: Arc<Mutex<Option<PathBuf>>> = Arc::default();
    let (made, to) = (link.clone(), elsewhere.clone());
    let allows = allows();
    // The link is made while the person decides.
    let on_permission: Decides = Arc::new(move |request| {
        let link = made.lock().expect("held by no one").clone();
        std::os::unix::fs::symlink(&to, link.expect("where it is")).expect("a link");
        allows(request)
    });
    let working = Working::on(&processes(), &model, Records::default(), on_permission).await;
    *link.lock().expect("held by no one") = Some(working.at("in"));
    let session = working.session().await;
    assert_eq!(turn(&session).await, "end_turn");
    let why = "The file’s location changed while permission was pending. Ask again.";
    assert_eq!(model.told(), why);
    assert!(
        std::fs::read_dir(&elsewhere)
            .expect("a folder")
            .next()
            .is_none()
    );
    working.close().await;
}

#[tokio::test]
async fn a_pipe_no_one_writes_to_holds_nothing_up() {
    let read = json!({ "path": "pipe" });
    let edit = json!({ "path": "pipe", "old_text": "a", "new_text": "b" });
    let model = Model::of([calls([("read_file", read)]), calls([("edit_file", edit)])]);
    let working = Working::new(&model).await;
    let mut makes = std::process::Command::new("mkfifo");
    let made = makes.arg(working.at("pipe")).status();
    assert!(made.expect("it runs").success());
    let session = working.session().await;
    let turn = tokio::time::timeout(LONG, turn(&session)).await;
    assert_eq!(turn.expect("it ends"), "end_turn");
    let why = "The text must match exactly one place. Read the file again.";
    assert_eq!(model.told(), why);
    working.close().await;
}

/// Keeps what is logged, as the runtime's log does.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<String>>);

impl<S: tracing::Subscriber> Layer<S> for Log {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        struct Says<'a>(&'a mut String);
        impl tracing::field::Visit for Says<'_> {
            fn record_debug(&mut self, _: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                self.0.push_str(&format!("{value:?}\n"));
            }
        }
        if *event.metadata().level() <= tracing::Level::INFO {
            event.record(&mut Says(&mut self.0.lock().expect("held by no one")));
        }
    }
}

#[tokio::test]
async fn what_signs_in_to_a_server_is_in_no_error_and_no_log() {
    let log = Log::default();
    let subscriber = tracing_subscriber::registry().with(log.clone());
    let _logs = tracing::subscriber::set_default(subscriber);
    tracing::info!("It logs.");
    // A port no one listens on, and one that turns everyone away with a page that says the key back.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("a port");
    let port = listener.local_addr().expect("an address").port();
    #[expect(clippy::disallowed_methods, reason = "the test's own server")]
    let serving = tokio::spawn(async move {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        while let Ok((mut socket, _)) = listener.accept().await {
            let _ = socket.read(&mut [0; 4096]).await;
            let refuses = "HTTP/1.1 400 No\r\ncontent-length: 18\r\nconnection: close\r\n\r\nmade-up-for-a-test";
            let _ = socket.write_all(refuses.as_bytes()).await;
        }
    });
    let key = "made-up-for-a-test";
    let cases = [
        (
            format!("http://127.0.0.1:1/mcp?key={key}"),
            "x-key",
            key.to_owned(),
        ),
        (
            format!("http://127.0.0.1:{port}/mcp?key={key}"),
            "x-key",
            key.to_owned(),
        ),
        (
            format!("http://127.0.0.1:{port}/mcp"),
            "x-key",
            format!("{key}\n{key}"),
        ),
        (
            format!("http://127.0.0.1:{port}/mcp"),
            "x key",
            key.to_owned(),
        ),
    ];
    let working = Working::new(&Model::of([])).await;
    for (url, name, value) in cases {
        let mut headers = Texts::default();
        headers.set(name, value);
        let server = McpServer::Http {
            name: "fixture".to_owned(),
            url,
            headers,
        };
        let starting = working
            .connection
            .new_session(working.options(vec![server]));
        let error = starting.await.err().expect("it can't start");
        let said = format!("{error} {error:?}");
        assert!(said.contains("Internal error: "), "{said}");
        assert!(!said.contains(key), "{said}");
    }
    working.close().await;
    serving.abort();
    let logged = log.0.lock().expect("held by no one").clone();
    assert!(logged.contains("It logs."));
    assert!(!logged.contains(key), "{logged}");
    let credential = Credential {
        host: "github.com".to_owned(),
        api: "https://api.githubcopilot.com".to_owned(),
        token: Secret::new(key),
    };
    assert!(!format!("{credential:?}").contains(key));
}

/// A Copilot that never answers.
struct Silent;

impl CopilotSend for Silent {
    fn send(
        &self,
        _: &'static str,
        _: CopilotInput,
    ) -> BoxFuture<'static, Result<CopilotResponse, Failed>> {
        pending().boxed()
    }
}

#[tokio::test(start_paused = true)]
async fn a_model_that_never_answers_is_given_up_on() {
    let copilot = Copilot::new(Arc::new(Silent));
    let began = tokio::time::Instant::now();
    let late = Failed::new("GitHub Copilot did not answer in time. Try again.");
    assert_eq!(copilot.models().await.err(), Some(late.clone()));
    assert_eq!(began.elapsed().as_secs(), 45);
    let request = NativeRequest {
        model: serde_json::from_value(model()).expect("a model"),
        messages: Vec::new(),
        tools: Vec::new(),
        initiator: althar_agents::native::Initiator::User,
        session_id: "session".to_owned(),
        effort: None,
        purpose: None,
        on_text: Arc::new(|_| {}),
    };
    assert_eq!(copilot.complete(request).await.err(), Some(late));
    assert_eq!(began.elapsed().as_secs(), 45 + 180);
}
