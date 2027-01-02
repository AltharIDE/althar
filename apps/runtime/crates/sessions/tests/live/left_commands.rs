//! What a lead leaves running (packages/runtime/tests/sessions/sessions.test.ts, "what a lead leaves running"): kept with
//! where it answers, as its output or its port says, until the person stops or clears it, with nothing of it left behind.

use std::sync::Arc;

use althar_rt_store::live::LeftShown;
use althar_rt_store::live::TurnStopper;
use serde_json::json;

use crate::common::support::home::THREAD;
use crate::going_wrong::led;
use crate::support::{Runtime, runs, signal, until};

impl Runtime {
    /// What the lead has left running, as a client is shown it.
    fn left(&self) -> Vec<LeftShown> {
        let lead = self.sessions().summary(THREAD);
        lead.map(|lead| lead.background).unwrap_or_default()
    }

    /// What it has left running, once `done` says so of it.
    async fn left_once(&self, what: &str, done: impl Fn(&[LeftShown]) -> bool) -> Vec<LeftShown> {
        self.as_time_goes(until(what, || done(&self.left()))).await;
        self.left()
    }

    /// The lead serves as `how` says, in a turn of its own: the one command it left running, once it says where it answers.
    async fn serves(&self, how: serde_json::Value) -> LeftShown {
        self.script
            .then("lead", json!([{ "serve": how }, { "say": "It serves." }]));
        self.say("Serve it").await;
        self.turns(2).await;
        let answers = |all: &[LeftShown]| all.iter().any(|one| one.url.is_some());
        let left = self.left_once("it answers somewhere", answers).await;
        assert_eq!(left.len(), 1);
        left.into_iter().next().unwrap()
    }

    async fn stops_command(&self, left: &LeftShown) {
        let stopped = self.sessions().stop_background(THREAD, &left.id);
        stopped.await.unwrap();
    }
}

/// Which process listens on the port of an address.
fn server_at(url: &str) -> u32 {
    let port = url.trim_end_matches('/').rsplit_once(':').unwrap().1;
    let said = std::process::Command::new("lsof")
        .args(["-t", "-sTCP:LISTEN", &format!("-iTCP:{port}")])
        .output();
    let said = String::from_utf8(said.unwrap().stdout).unwrap();
    said.trim().parse().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_left_running_is_kept_with_where_it_answers_until_it_is_stopped() {
    let runtime = led(&Arc::default()).await;
    let left = runtime.serves(json!(true)).await;
    // By its tool call's command, not by what the call says it does; where it answers, from what it printed, colours and all.
    let shown = (left.command.as_str(), left.name.as_deref());
    assert_eq!(shown, ("bun dev", Some("Start the dev server")));
    assert_eq!(left.url.as_deref(), Some("http://localhost:5173/"));
    let output = |id: &str| {
        let id = id.to_owned();
        let sessions = runtime.sessions();
        async move { sessions.background_output(THREAD, &id).await }
    };
    let printed = output(&left.id).await.unwrap();
    assert!(printed.contains("Local:   http://localhost:5173/"));
    assert!(!printed.contains('\u{1b}'));
    let missing = output("nothing").await.unwrap_err().to_string();
    assert_eq!(missing, "no background command nothing");
    // Only one that ended is cleared.
    runtime.sessions().clear_background(THREAD, &left.id);
    assert_eq!(runtime.left().len(), 1);
    runtime.stops_command(&left).await;
    assert_eq!(runtime.left(), []);
    // Gone already, there is nothing more to stop, nor on a thread nobody leads.
    runtime.stops_command(&left).await;
    runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap();
    runtime.stops_command(&left).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_that_ends_by_itself_stays_to_say_how_until_it_is_cleared() {
    let runtime = led(&Arc::default()).await;
    let exits = json!([{ "serve": "exits" }, { "say": "It serves." }]);
    runtime.script.then("lead", exits);
    runtime.say("Serve it").await;
    runtime.turns(2).await;
    let ended = |all: &[LeftShown]| all.iter().any(|one| one.ended.is_some());
    let left = runtime.left_once("it ended", ended).await;
    let code = left[0].ended.as_ref().unwrap().1;
    assert_eq!((left.len(), code), (1, Some(1)));
    runtime.sessions().clear_background(THREAD, &left[0].id);
    assert_eq!(runtime.left(), []);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn commands_an_agent_starts_of_its_own_are_kept_by_their_names() {
    let runtime = led(&Arc::default()).await;
    runtime.say("background-own").await;
    runtime.turns(2).await;
    let left = runtime
        .left_once("three are left", |all| all.len() == 3)
        .await;
    let said = |all: &[LeftShown]| -> Vec<(String, Option<Option<i64>>)> {
        let ended = |one: &LeftShown| one.ended.as_ref().map(|(_, code)| *code);
        all.iter()
            .map(|one| (one.command.clone(), ended(one)))
            .collect()
    };
    let watch = ("npm run watch".to_owned(), None);
    let test = ("npm test".to_owned(), Some(Some(0)));
    let lint = ("npm run lint".to_owned(), Some(None));
    assert_eq!(said(&left), [watch.clone(), test, lint.clone()]);
    // Stop on one that ended asks the agent nothing, and it goes.
    runtime.stops_command(&left[1]).await;
    assert_eq!(said(&runtime.left()), [watch, lint]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_server_whose_output_says_nothing_is_found_by_its_port() {
    let runtime = led(&Arc::default()).await;
    let left = runtime.serves(json!("quietly")).await;
    let server = server_at(left.url.as_deref().unwrap());
    assert_eq!(left.name.as_deref(), Some("Start the dev server"));
    runtime.stops_command(&left).await;
    assert!(!runs(server));
    assert_eq!(runtime.left(), []);
}

/// As Codex reports one: with no file its output goes to, and after the turn, when its server listens already.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_silent_server_that_listened_already_when_it_was_reported_is_found_in_the_agents_tree() {
    let runtime = led(&Arc::default()).await;
    runtime.say("background-codex-quiet").await;
    runtime.turns(2).await;
    let answers = |all: &[LeftShown]| all.iter().any(|one| one.url.is_some());
    let left = runtime.left_once("it answers somewhere", answers).await;
    let server = server_at(left[0].url.as_deref().unwrap());
    assert!(runs(server));
    // Its agent's to stop, and whatever it left goes with its session.
    runtime
        .sessions()
        .stop(THREAD, TurnStopper::Person)
        .await
        .unwrap();
    assert!(!runs(server));
}

/// As Claude Code runs one: its agent ends its shell alone, and what the shell started is in a group of its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopping_one_stops_the_server_its_shell_started() {
    let runtime = led(&Arc::default()).await;
    let (left, server) = apart(&runtime).await;
    runtime.stops_command(&left).await;
    assert!(!runs(server));
    assert_eq!(runtime.left(), []);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_its_agent_did_not_stop_stays_and_the_person_is_told() {
    let runtime = led(&Arc::default()).await;
    // With no file its output goes to, nothing but its agent can say that it has gone.
    (runtime.script).then(
        "lead",
        json!([{ "serve": "kept" }, { "say": "It serves." }]),
    );
    runtime.say("Serve it").await;
    runtime.turns(2).await;
    let there = |all: &[LeftShown]| all.len() == 1;
    let left = runtime.left_once("it is left running", there).await;
    let stopping = runtime.sessions().stop_background(THREAD, &left[0].id);
    let refused = stopping.await.unwrap_err().to_string();
    assert_eq!(
        refused,
        "The agent didn’t stop it. It may still be running."
    );
    assert_eq!(runtime.left().len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_its_agent_did_not_stop_goes_once_its_processes_are_stopped() {
    let runtime = led(&Arc::default()).await;
    let (left, server) = served_apart(&runtime, "apart-kept").await;
    runtime.stops_command(&left).await;
    assert!(!runs(server));
    assert_eq!(runtime.left(), []);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_whose_agent_does_not_answer_is_stopped_all_the_same_and_the_person_told() {
    let runtime = led(&Arc::default()).await;
    let (left, server) = apart(&runtime).await;
    let agent = runtime.sessions().on(THREAD).unwrap();
    let agent = agent.process.as_ref().unwrap().pid;
    signal(agent, "-STOP");
    let stopping = runtime.sessions().stop_background(THREAD, &left.id);
    let refused = async { stopping.await.unwrap_err().to_string() };
    let (refused, ()) = tokio::join!(refused, async {
        // It has been asked, and its time is waited out.
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        runtime
            .home
            .clock
            .advance(std::time::Duration::from_secs(10))
            .await;
    });
    assert_eq!(refused, "The agent didn’t answer.");
    assert!(!runs(server));
    // It is still shown, as its agent still has it, and goes once that hears what it was asked.
    assert_eq!(runtime.left().len(), 1);
    signal(agent, "-CONT");
    until("its agent stops it", || runtime.left().is_empty()).await;
}

/// One left running apart from its agent, and its server.
async fn apart(runtime: &Runtime) -> (LeftShown, u32) {
    served_apart(runtime, "apart").await
}

async fn served_apart(runtime: &Runtime, how: &str) -> (LeftShown, u32) {
    // Its output says where such a server answers, though it listens on a port of its own: that is found by its process.
    let left = runtime.serves(json!(how)).await;
    let agent = runtime.sessions().on(THREAD).unwrap();
    let agent = agent.process.as_ref().unwrap().pid;
    let server = || {
        let listing = std::process::Command::new("ps")
            .args(["-eo", "pid=,ppid=,args="])
            .output();
        let listing = String::from_utf8(listing.unwrap().stdout).unwrap();
        let of = |parent: u32| -> Vec<u32> {
            let under = listing.lines().filter_map(|line| {
                let mut words = line.split_whitespace();
                let pid = words.next()?.parse().ok()?;
                (words.next()?.parse::<u32>().ok()? == parent).then_some(pid)
            });
            under.collect()
        };
        // Its shell's own child.
        let mut below = of(agent).into_iter().flat_map(of);
        below.next()
    };
    until("its server runs", || server().is_some()).await;
    (left, server().unwrap())
}
