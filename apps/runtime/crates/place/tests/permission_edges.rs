//! Requests where the flow's vectors don't go: a push the person allows past the guard, one let go of at every moment of
//! its deciding, one stopped while the coordinator judges it, and what a lead's sandbox lets through from the start.
#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    reason = "an ask waits in a task of its own, as an agent's connection holds it"
)]

mod common;

use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::task::Poll;

use althar_agents::connection::{Decided, PermissionRequest};
use althar_git::push_guard::Guards;
use althar_record::json::Json;
use althar_record::{Envelope, fields};
use althar_rt_place::policy::permissions::judge::{JudgeInput, Judges, Judgment, NobodyJudges};
use althar_rt_place::policy::permissions::{Answer, Permissions, Reach, Role};
use althar_rt_store::Live;
use althar_rt_store::live::LiveEvent;
use althar_rules::context::RuleContext;
use futures_util::future::{BoxFuture, FutureExt as _};

use common::support::home::{Home, PERSON, PROJECT, SESSION, list};
use common::support::vectors;
use common::{asking, change_of, lead, permission_request, read_as, revise};

/// A store with a project whose rules are these, and its lead at work.
async fn home(rules: Json) -> Home {
    let kept = vectors("permissions.json");
    let seed = kept[0].input.get("seed").unwrap().clone();
    let home = Home::of(&fields! { "seed" => seed });
    revise(&home.ledger, change_of(&rules)).await.unwrap();
    home
}

fn asks_first() -> Json {
    fields! { "permissions" => "ask", "allowEverything" => false, "alwaysAsk" => Json::List(Vec::new()) }
}

fn runs(command: &str) -> PermissionRequest {
    let option = |id: &str, kind: &str| fields! { "optionId" => id, "name" => id, "kind" => kind };
    permission_request(&fields! {
        "sessionId" => "provider-session",
        "toolCallId" => "call-1",
        "title" => command,
        "kind" => "execute",
        "rawInput" => fields! { "command" => command },
        "options" => Json::List(vec![option("allow_once", "allow_once"), option("decline", "reject_once")]),
    })
}

fn works_in(worktree: &str) -> Role {
    Role::Task(Box::new(read_as::<RuleContext>(&fields! {
        "worktree" => worktree,
        "defaultBranch" => "main",
        "taskBranch" => "althar/fix",
    })))
}

fn git(folder: &Path, args: &[&str]) {
    let ran = Command::new("git")
        .args(["-c", "user.name=a", "-c", "user.email=a@example.com"])
        .args(args)
        .current_dir(folder)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(ran.status.success(), "{args:?}: {ran:?}");
}

async fn answer(permissions: &Permissions, attention_id: &str, decision: Decided) {
    let envelope = Envelope {
        command_id: "cmd_00000000000000000000000000000001".to_owned(),
        command_type: "attention.answer",
        actor_id: PERSON.to_owned(),
        on_behalf_of: None,
        device_id: common::instance().device_id,
        aggregate_id: None,
        payload: fields! { "attentionId" => attention_id },
    };
    let answered = permissions.answer(Answer {
        envelope,
        sender: None,
        attention_id: attention_id.to_owned(),
        decision,
        reason: None,
        always: None,
    });
    answered.await.unwrap();
}

/// What the guard is told once the person decides a push to the default branch.
async fn pass_once(decision: Decided) -> Option<String> {
    let home = home(asks_first()).await;
    let (folder, remote) = (home.folder.clone(), home.root().join("remote.git"));
    git(home.root(), &["init", "-q", "--bare", "remote.git"]);
    git(&folder, &["init", "-q", "-b", "main"]);
    git(&folder, &["commit", "-q", "--allow-empty", "-m", "Start"]);
    let to = remote.to_string_lossy().into_owned();
    git(&folder, &["remote", "add", "origin", &to]);
    let guards = Arc::new(Guards::default());
    let guard = guards.guard(home.root()).unwrap();
    let live = Live::new();
    let heard = live.listen();
    let (permissions, _) = asking(&home, live, Arc::new(NobodyJudges), guards);
    let decides = permissions.decides(lead(works_in(&folder.to_string_lossy())));
    let asked = tokio::spawn(decides(runs("git push origin main")));
    let Ok(LiveEvent::AttentionNeeded(call)) = heard.take().await else {
        panic!("the person is asked")
    };
    // Nothing goes past the guard before the person says so.
    let pass = guard.passes.join(SESSION);
    assert!(!pass.exists());
    answer(&permissions, &call.attention_id, decision).await;
    assert_eq!(asked.await.unwrap().decision, decision);
    let said = std::fs::read_to_string(pass).ok()?;
    let real = std::fs::canonicalize(&folder).unwrap();
    let said = said.replace(&*real.to_string_lossy(), "$FOLDER");
    Some(said.replace(&to, "$REMOTE"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_push_the_person_allows_is_let_past_the_guard_and_one_they_refuse_is_not() {
    let allowed = pass_once(Decided::Allow).await;
    assert_eq!(
        allowed.as_deref(),
        Some("$FOLDER\t$REMOTE\tgit push origin main\n")
    );
    assert_eq!(pass_once(Decided::Reject).await, None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_push_allowed_while_its_lead_went_on_is_let_past_from_where_its_shell_is() {
    let home = home(asks_first()).await;
    let root = home.root().to_owned();
    for (name, remote) in [("checkout", "own.git"), ("beside", "other.git")] {
        git(&root, &["init", "-q", "--bare", remote]);
        git(&root, &["init", "-q", "-b", "main", name]);
        let (folder, to) = (root.join(name), root.join(remote));
        git(&folder, &["commit", "-q", "--allow-empty", "-m", "Start"]);
        git(&folder, &["remote", "add", "origin", &to.to_string_lossy()]);
    }
    let guards = Arc::new(Guards::default());
    let guard = guards.guard(&root).unwrap();
    let live = Live::new();
    let heard = live.listen();
    let (permissions, _) = asking(&home, live, Arc::new(NobodyJudges), guards);
    let beside = root.join("beside").to_string_lossy().into_owned();
    let asks = || {
        let shell = beside.clone();
        let mut from = lead(works_in(&root.join("checkout").to_string_lossy()));
        from.shell = Some(Arc::new(move || Some(shell.clone())));
        tokio::spawn(permissions.decides(from)(runs("git push origin main")))
    };
    let first = asks();
    let Ok(LiveEvent::AttentionNeeded(call)) = heard.take().await else {
        panic!("the person is asked")
    };
    assert!(permissions.set_aside(&call.attention_id).await.unwrap());
    assert_eq!(first.await.unwrap().decision, Decided::Reject);
    answer(&permissions, &call.attention_id, Decided::Allow).await;
    let pass = guard.passes.join(SESSION);
    let _ = std::fs::remove_file(&pass);
    assert_eq!(asks().await.unwrap().decision, Decided::Allow);
    let said = std::fs::read_to_string(pass).unwrap();
    let real = std::fs::canonicalize(&root).unwrap();
    let said = said.replace(&*real.to_string_lossy(), "$ROOT");
    let said = said.replace(&*root.to_string_lossy(), "$ROOT");
    assert_eq!(
        said,
        "$ROOT/beside\t$ROOT/other.git\tgit push origin main\n"
    );
}

/// Every request and call of the store by how it stands, and its session.
fn stands(home: &Home) -> [Vec<String>; 3] {
    [
        "SELECT state FROM permission_requests ORDER BY rowid",
        "SELECT state FROM attention_requests ORDER BY rowid",
        "SELECT state FROM provider_sessions",
    ]
    .map(|query| {
        let read = home.read(query);
        let state = |row: &Json| read_as(&list(Some(row))[0]);
        list(Some(&read)).iter().map(state).collect()
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_let_go_of_at_any_moment_leaves_nothing_open() {
    let mut finished = false;
    for polls in (0..60).step_by(4) {
        let home = home(asks_first()).await;
        let live = Live::new();
        let (permissions, _) = asking(&home, live, Arc::new(NobodyJudges), Arc::default());
        let decides = permissions.decides(lead(works_in("/althar/none/checkout")));
        let mut asked = decides(runs("npm test"));
        let mut left = polls;
        // Polled so many times, then let go of, wherever it has got to.
        std::future::poll_fn(|cx| {
            if left == 0 {
                return Poll::Ready(());
            }
            left -= 1;
            let polled = asked.poll_unpin(cx);
            assert!(polled.is_pending(), "nobody answered it");
            cx.waker().wake_by_ref();
            std::thread::sleep(std::time::Duration::from_micros(200));
            Poll::Pending
        })
        .await;
        drop(asked);
        home.background.settled().await;
        let [requests, calls, session] = stands(&home);
        assert!(
            requests.iter().all(|state| state == "cancelled"),
            "after {polls}: {requests:?}"
        );
        assert!(
            calls.iter().all(|state| state == "withdrawn"),
            "after {polls}: {calls:?}"
        );
        assert_eq!(session, ["active"], "after {polls}");
        finished |= !calls.is_empty();
    }
    assert!(finished, "no round got as far as asking the person");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_sessions_end_waits_for_the_requests_let_go_of_just_before() {
    for _ in 0..10 {
        let home = home(asks_first()).await;
        let live = Live::new();
        let heard = live.listen();
        let (permissions, _) = asking(&home, live, Arc::new(NobodyJudges), Arc::default());
        let decides = permissions.decides(lead(works_in("/althar/none/checkout")));
        let asked = tokio::spawn(decides(runs("npm test")));
        assert!(matches!(
            heard.take().await,
            Ok(LiveEvent::AttentionNeeded(_))
        ));
        asked.abort();
        let _ = asked.await;
        permissions.withdraw_all(SESSION).await;
        let [requests, calls, _] = stands(&home);
        assert_eq!(
            (requests, calls),
            (vec!["cancelled".to_owned()], vec!["withdrawn".to_owned()])
        );
    }
}

/// A coordinator that never answers.
struct Thinking;

impl Judges for Thinking {
    fn judge(&self, _: JudgeInput) -> BoxFuture<'static, Judgment> {
        Box::pin(std::future::pending())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_whose_session_goes_while_it_is_judged_is_refused() {
    let rules = fields! { "permissions" => "coordinator", "allowEverything" => false, "alwaysAsk" => Json::List(Vec::new()) };
    let home = home(rules).await;
    let live = Live::new();
    let heard = live.listen();
    let (permissions, _) = asking(&home, live, Arc::new(Thinking), Arc::default());
    let decides = permissions.decides(lead(works_in("/althar/none/checkout")));
    let asked = tokio::spawn(decides(runs("npm test")));
    while stands(&home)[0].is_empty() {
        tokio::task::yield_now().await;
    }
    permissions.withdraw_all(SESSION).await;
    // Ended before the session's end is recorded, so nothing of it is decided after.
    assert_eq!(stands(&home)[0], ["cancelled"]);
    let decided = asked.await.unwrap();
    assert_eq!(decided.decision, Decided::Reject);
    assert!(heard.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_leads_sandbox_lets_through_what_the_rules_would() {
    let command =
        |pattern: &str, decision: &str| fields! { "pattern" => pattern, "decision" => decision };
    let words = |all: &[&str]| Json::List(all.iter().map(|one| Json::from(*one)).collect());
    let home = home(fields! {
        "permissions" => "ask",
        "allowEverything" => true,
        "alwaysAsk" => Json::List(Vec::new()),
        "commands" => Json::List(vec![
            command("blocked.example.com", "never"),
            command("*.Tracker.example.com ", "never"),
            command("rm -rf*", "never"),
            command("asked.example.com", "ask"),
        ]),
        "sandbox" => fields! {
            "commands" => fields! { "added" => words(&["docker"]), "removed" => words(&["gh"]) },
            "hosts" => fields! { "added" => words(&["more.example.com", "*.example.org"]), "removed" => words(&["old.example.com"]) },
        },
    })
    .await;
    let (permissions, _) = asking(&home, Live::new(), Arc::new(NobodyJudges), Arc::default());
    let strings = |all: &[&str]| all.iter().map(|one| (*one).to_owned()).collect::<Vec<_>>();
    let Role::Task(rules) = works_in("/althar/none/checkout") else {
        panic!("a lead's rules")
    };
    let worked_out = Reach {
        commands: strings(&["gh", "bun"]),
        hosts: strings(&[
            "registry.example.com",
            "old.example.com",
            "blocked.example.com",
        ]),
        denied_hosts: Vec::new(),
        writes: strings(&["/althar/none/cache"]),
    };
    let up_front = permissions
        .up_front(PROJECT, None, *rules, worked_out)
        .await;
    let up_front = up_front.unwrap();
    assert_eq!(up_front.commands, ["bun", "docker"]);
    assert_eq!(up_front.hosts, ["registry.example.com", "more.example.com"]);
    assert_eq!(
        up_front.denied_hosts,
        ["blocked.example.com", "*.tracker.example.com"]
    );
    assert_eq!(up_front.writes, ["/althar/none/cache"]);
}
