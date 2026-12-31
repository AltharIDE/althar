//! What leaves the computer carries the person as author and Althar as co-author, never an agent's own credit; and nothing
//! already shared is rewritten (packages/runtime/tests/connections/codeHosts/credit.test.ts and creditVectors.test.ts).

use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use althar_git::environment::Environment;
use althar_git::{Git, GitFailure, Parts};
use althar_kit::background::AfterOpen;
use althar_kit::clock::SystemClock;
use althar_kit::errors::PushRefusal;
use althar_kit::machine::spawner::Lanes;
use althar_record::json::Json;
use althar_rt_place::code_hosts::credit::{
    credited_message, for_host_anew, set_anew, without_agent_credit,
};
use althar_rt_place::code_hosts::credit_branch::{Crediting, Memory};
use althar_rt_place::code_hosts::push_failure::{push_detail_of, push_failure_of};
use althar_rt_place::settings::CO_AUTHOR_LINE;
use serde::Deserialize;
use serde_json::json;
use tempfile::TempDir;

use crate::common::json as as_json;
use crate::common::support::home::{Home, list};
use crate::common::support::vectors;
use crate::common::{read_as, same};

const CLAUDE: &str = "\n\nCo-Authored-By: Claude <noreply@anthropic.com>";

fn agents() -> Vec<String> {
    ["Claude Code", "Codex", "OpenCode", "Pilot"]
        .map(str::to_owned)
        .into()
}

/// What each input of a case answers.
#[track_caller]
fn holds<A: serde::de::DeserializeOwned>(name: &str, answer: impl Fn(A) -> Json) {
    let all = vectors("credit.json");
    let case = all.into_iter().find(|case| case.name == name).expect(name);
    let asked = list(Some(&case.input));
    assert!(asked.len() > 6, "{name}");
    for (asked, theirs) in asked.iter().zip(list(Some(&case.output))) {
        let mine = answer(read_as(asked));
        same(&format!("{name}: {}", asked.text()), &mine, theirs);
    }
}

#[test]
fn a_message_goes_without_the_agents_credit_as_the_typescript_sends_it() {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Asked {
        message: String,
        co_author: bool,
        agents: Vec<String>,
    }
    holds("creditedMessage", |asked: Asked| {
        let message = credited_message(&asked.message, asked.co_author, &asked.agents);
        as_json(&message)
    });
    holds("noAgents", |message: String| {
        as_json(&credited_message(&message, false, &[]))
    });
    holds("withoutAgentCredit", |text: String| {
        as_json(&without_agent_credit(&text, &agents()))
    });
}

#[test]
fn a_description_is_set_without_a_credential_and_what_stood_around_it_goes_back() {
    #[derive(Deserialize)]
    struct Asked {
        read: String,
        body: String,
    }
    holds("setAnew", |asked: Asked| {
        as_json(&set_anew(&asked.read, &asked.body))
    });
    let agents = agents();
    holds("forHostAnew", |asked: Asked| {
        as_json(&for_host_anew(&asked.read, &asked.body, &agents))
    });
}

#[test]
fn a_push_that_failed_says_why_as_the_typescript_says_it() {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    #[derive(Default)]
    struct Asked {
        stderr: String,
        code: Option<i64>,
        reason: Option<String>,
        signal: Option<String>,
        timeout: Option<u64>,
    }
    holds("pushFailed", |asked: Asked| {
        let failure = GitFailure {
            args: vec!["push".to_owned()],
            cwd: "/repo".into(),
            stderr: asked.stderr,
            reason: asked.reason,
            code: asked.code,
            signal: asked.signal,
            timed_out: asked.timeout.map(Duration::from_millis),
            missing: None,
            gone: false,
        };
        let why = push_failure_of(&failure).map(|(why, said)| match said {
            Some(said) => json!({ "why": PushRefusal::as_str(why), "said": said }),
            None => json!({ "why": PushRefusal::as_str(why) }),
        });
        as_json(&json!({ "why": why, "detail": push_detail_of(&failure) }))
    });
}

/// Git's own settings for each run: no one's config.
fn environment() -> Environment {
    let own = std::env::vars().filter(|(name, _)| !name.starts_with("GIT_"));
    let nobody = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let ours = [("GIT_CONFIG_NOSYSTEM", "1"), ("GIT_CONFIG_GLOBAL", nobody)];
    Environment::of(own.chain(ours.map(|(name, value)| (name.to_owned(), value.to_owned()))))
}

/// When the person commits by hand in these tests, in seconds.
const HAND: i64 = 1_772_420_400;

/// A repository the person works in as Ada, as agents commit for them, on a task's branch off main.
struct Work {
    folder: TempDir,
    home: Home,
    git: Git,
}

impl Work {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let git = Git::new(Parts {
            spawner: Arc::new(Lanes::default()),
            clock: Arc::new(SystemClock),
            opened: AfterOpen::immediate(),
            environment: environment(),
        });
        let home = Home::of(&Json::Null);
        let work = Self { folder, home, git };
        work.run(&["init", "-q", "-b", "main"]);
        work.run(&["config", "user.name", "Ada"]);
        work.run(&["config", "user.email", "ada@example.com"]);
        work.run(&["config", "core.autocrlf", "false"]);
        work.commit("README.md", "Start");
        work.run(&["switch", "-q", "-c", "task"]);
        work
    }

    fn path(&self) -> &Path {
        self.folder.path()
    }

    fn attempt(&self, args: &[&str]) -> Option<String> {
        self.attempt_with(args, &[])
    }

    fn attempt_with(&self, args: &[&str], with: &[(&str, &str)]) -> Option<String> {
        let ended = Command::new("git")
            .args(args)
            .current_dir(self.path())
            .env_clear()
            .envs(environment().variables())
            .envs(with.iter().copied())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&ended.stdout).trim().to_owned();
        ended.status.success().then_some(said)
    }

    #[track_caller]
    fn run(&self, args: &[&str]) -> String {
        self.attempt(args)
            .unwrap_or_else(|| panic!("git {args:?} failed"))
    }

    fn head(&self, name: &str) -> String {
        self.run(&["rev-parse", name])
    }

    fn commit(&self, file: &str, message: &str) -> String {
        std::fs::write(self.path().join(file), message).unwrap();
        self.run(&["add", "."]);
        self.run(&["commit", "-q", "-m", message]);
        self.head("HEAD")
    }

    /// A commit of the person's own on the branch, made outside every turn of the task's agents.
    fn by_hand(&self, file: &str, message: &str) -> String {
        std::fs::write(self.path().join(file), message).unwrap();
        self.run(&["add", "."]);
        let at = format!("{HAND} +0000");
        let dates = ["GIT_AUTHOR_DATE", "GIT_COMMITTER_DATE"].map(|name| (name, at.as_str()));
        let made = self.attempt_with(&["commit", "-q", "-m", message], &dates);
        assert!(made.is_some());
        self.head("HEAD")
    }

    /// Althar's own merge into the branch of one that went into main meanwhile, `theirs`.
    fn merges_theirs(&self) {
        self.run(&["switch", "-q", "-c", "theirs", "main"]);
        self.commit("theirs.txt", "Theirs");
        self.run(&["switch", "-q", "task"]);
        let althar = ["-c", "user.name=Althar", "-c"];
        let merge = ["user.email=althar@localhost", "merge", "-q", "--no-edit"];
        self.run(&[&althar[..], &merge, &["theirs"]].concat());
    }

    /// A commit of Bob's on the branch.
    fn bobs(&self, message: &str) -> String {
        let bob = ["-c", "user.name=Bob", "-c", "user.email=bob@example.com"];
        let commit = ["commit", "-q", "--allow-empty", "-m", message];
        self.run(&[&bob[..], &commit[..]].concat());
        self.head("HEAD")
    }

    fn message(&self, name: &str) -> String {
        self.run(&["log", "-1", "--format=%B", name])
    }

    /// The task's branch, credited as Althar would before a send.
    fn credit(&self, co_author: bool, known: &[&str]) -> Crediting {
        Crediting {
            git: self.git.clone(),
            path: self.path().to_owned(),
            branch: "task".to_owned(),
            known: known.iter().map(|&commit| commit.to_owned()).collect(),
            co_author,
            agents: agents().into(),
            in_a_turn: Arc::new(|at| at != HAND * 1000),
            memory: Memory::new(self.home.ledger.clone()),
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_branch_is_made_again_where_it_is_only_here_and_moves_to_it_once_it_was_sent() {
    let work = Work::new();
    work.commit("a.txt", &format!("Add a{CLAUDE}"));
    let second = work.commit("b.txt", "Add b");
    let before = work.run(&["log", "-1", "--format=%an %ae %ad %cd", &second]);
    let made = work.credit(true, &[]).up_to(&second).await.unwrap();
    // Nothing moves until what it made is sent.
    assert_eq!(work.head("task"), second);
    assert_eq!(made.made.len(), 2);
    made.settle().await;
    assert_eq!(work.head("task"), made.head);
    assert_eq!(work.message("task"), format!("Add b\n\n{CO_AUTHOR_LINE}"));
    assert_eq!(work.message("task~1"), format!("Add a\n\n{CO_AUTHOR_LINE}"));
    let after = work.run(&["log", "-1", "--format=%an %ae %ad %cd", &made.head]);
    assert_eq!(after, before);
    // The worktree holds what it held: nothing to commit.
    assert_eq!(work.run(&["status", "--porcelain"]), "");
    assert_eq!(work.head("main"), work.head("task~2"));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_was_sent_stays_and_goes_the_way_it_went_before_whatever_the_setting_says_now() {
    let work = Work::new();
    let sent = work.commit("a.txt", &format!("Sent already{CLAUDE}"));
    let later = work.commit("b.txt", &format!("Later{CLAUDE}"));
    let nowhere = "f".repeat(40);
    // A head that went before goes as it is, though the branch has more after it, made again all the same.
    let made = work.credit(true, &[&sent, &nowhere]).up_to(&sent).await;
    let made = made.unwrap();
    assert_eq!(made.head, sent);
    let originals: Vec<&str> = made
        .made
        .iter()
        .map(|made| made.original.as_str())
        .collect();
    assert_eq!(originals, [&later]);
    // Made with Althar's line; the person turns it off; the branch never moved, as an agent was committing.
    let first = work.credit(true, &[&sent]).up_to(&later).await.unwrap();
    let again = work.credit(false, &[&sent]).up_to(&later).await.unwrap();
    assert_eq!(again.head, first.head);
    assert_ne!(again.head, later);
    let memory = Memory::new(work.home.ledger.clone());
    assert_eq!(
        memory.as_credited(&later).await,
        [later.as_str(), &again.head]
    );
    assert_eq!(
        memory.made_from(&again.head).await,
        [again.head.as_str(), &later]
    );
    again.settle().await;
    assert_eq!(work.head("task~1"), sent);
    // What went once is done: nothing more is made of it.
    let done = work.credit(true, &[&sent]).up_to("task").await.unwrap();
    assert_eq!(
        (done.head.as_str(), done.made.len()),
        (again.head.as_str(), 0)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_colleagues_commits_are_left_as_they_were() {
    let work = Work::new();
    // Bob's pull request, fetched from where no ref here names it, built on.
    let bobs = work.bobs(&format!("Bob's work{CLAUDE}"));
    work.commit("a.txt", &format!("Ada's agent{CLAUDE}"));
    let made = work.credit(true, &[]).up_to("task").await.unwrap();
    made.settle().await;
    assert_eq!(work.head("task~1"), bobs);
    assert!(work.message("task").contains(CO_AUTHOR_LINE));

    // One of theirs that would have to move: the branch goes as it is.
    work.commit("b.txt", &format!("Not yet{CLAUDE}"));
    let tip = work.bobs("Bob on top");
    let made = work.credit(true, &[]).up_to("task").await.unwrap();
    assert_eq!((made.head, made.made.len()), (tip, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_commit_in_another_encoding_is_never_spoilt() {
    let work = Work::new();
    let latin = ["-c", "i18n.commitEncoding=ISO-8859-1", "commit", "-q"];
    let message = format!("Caf\u{e9}{CLAUDE}");
    work.run(&[&latin[..], &["--allow-empty", "-m", &message]].concat());
    let head = work.head("task");
    let made = work.credit(true, &[]).up_to(&head).await.unwrap();
    assert_eq!(made.head, head);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_branch_isnt_moved_from_under_a_merge_or_a_rebase_its_lead_has_under_way() {
    for step in ["merge", "rebase", "cherry-pick"] {
        let work = Work::new();
        work.commit("README.md", &format!("Ours{CLAUDE}"));
        work.run(&["switch", "-q", "main"]);
        work.commit("README.md", "Theirs");
        work.run(&["switch", "-q", "task"]);
        let tip = work.head("task");
        assert_eq!(work.attempt(&[step, "main"]), None);
        let made = work.credit(true, &[]).up_to(&tip).await.unwrap();
        assert_ne!(made.head, tip);
        made.settle().await;
        assert_eq!(work.head("task"), tip, "{step}");
        work.run(&[step, "--abort"]);
        assert_eq!(work.head("HEAD"), tip, "{step}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_an_agent_committed_meanwhile_goes_onto_what_was_sent() {
    let work = Work::new();
    let first = work.commit("a.txt", &format!("Add a{CLAUDE}"));
    let once = work.credit(true, &[]).up_to(&first).await.unwrap();
    let later = work.commit("b.txt", "Add b");
    once.settle().await;
    assert_eq!(work.head("task~1"), once.head);
    assert_ne!(work.head("task"), later);
    assert_eq!(work.message("task"), format!("Add b\n\n{CO_AUTHOR_LINE}"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_branch_that_isnt_there_or_needs_nothing_stays_as_it_is() {
    let work = Work::new();
    let head = work.commit("a.txt", "Plain");
    let plain = work.credit(false, &[]).up_to(&head).await.unwrap();
    plain.settle().await;
    assert_eq!((&plain.head, &work.head("task")), (&head, &head));
    let mut gone = work.credit(true, &[]);
    gone.branch = "renamed".to_owned();
    assert_eq!(gone.up_to(&head).await.unwrap().head, head);
}

/// Signed again where git signs commits here, though the one it was made from may not have been.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn what_is_made_again_is_signed_where_the_person_has_git_sign() {
    let work = Work::new();
    let key = work.path().join(".git/signing-key");
    let key = key.to_str().unwrap();
    let made = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f", key])
        .status()
        .unwrap();
    assert!(made.success());
    work.run(&["config", "gpg.format", "ssh"]);
    work.run(&["config", "user.signingkey", key]);
    let first = work.commit("a.txt", &format!("Add a{CLAUDE}"));
    let plain = work.credit(true, &[]).up_to(&first).await.unwrap();
    let commit = |name: &str| work.run(&["cat-file", "commit", name]);
    assert!(!commit(&plain.head).contains("gpgsig"));
    work.run(&["config", "commit.gpgsign", "true"]);
    let second = work.commit("b.txt", &format!("Add b{CLAUDE}"));
    let signed = work.credit(true, &[]).up_to(&second).await.unwrap();
    assert!(commit(&signed.head).contains("gpgsig"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_commit_by_hand_stays_as_it_is_and_an_agents_on_top_of_it_is_credited() {
    let work = Work::new();
    let hand = work.by_hand("a.txt", "By hand");
    let agents = work.commit("b.txt", &format!("An agent's{CLAUDE}"));
    let made = work.credit(true, &[]).up_to(&agents).await.unwrap();
    made.settle().await;
    assert_eq!(work.head("task"), made.head);
    assert_eq!(work.head("task~1"), hand);
    let said = format!("An agent's\n\n{CO_AUTHOR_LINE}");
    assert_eq!(work.message("task"), said);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agents_commit_under_one_by_hand_stays_too_rather_than_the_persons_made_again() {
    let work = Work::new();
    let agents = work.commit("a.txt", &format!("An agent's{CLAUDE}"));
    // A send made it again before, and never went.
    work.credit(true, &[]).up_to(&agents).await.unwrap();
    let hand = work.by_hand("b.txt", "By hand");
    let seen = work.credit(true, &[]).up_to(&agents).await.unwrap();
    assert_eq!(seen.head, agents);
    let later = work.commit("c.txt", "On top");
    let made = work.credit(true, &[]).up_to(&later).await.unwrap();
    made.settle().await;
    assert_eq!(work.head("task"), made.head);
    assert_eq!(work.head("task~1"), hand);
    assert_eq!(work.head("task~2"), agents);
    assert_eq!(work.message("task"), format!("On top\n\n{CO_AUTHOR_LINE}"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_commit_by_hand_made_while_the_one_under_it_went_goes_on_that_and_the_branch_moves_onto_its_copy()
 {
    let work = Work::new();
    let remote = tempfile::tempdir().unwrap();
    let remote = remote.path().to_string_lossy();
    work.run(&["init", "-q", "--bare", &remote]);
    let to_task = |commit: &str| format!("{commit}:refs/heads/task");
    let agents = work.commit("a.txt", &format!("An agent's{CLAUDE}"));
    let sent = work.credit(true, &[]).up_to(&agents).await.unwrap();
    work.run(&["push", "-q", &remote, &to_task(&sent.head)]);
    let hand = work.by_hand("b.txt", "By hand");
    // Another address of the person's, and Althar's own merge of what was merged meanwhile.
    let home = ["-c", "user.email=ada@home.example"];
    let empty = ["commit", "-q", "--allow-empty", "-m", "From home"];
    work.run(&[&home[..], &empty].concat());
    work.merges_theirs();
    let said = ["log", "--format=%an %ae %ad %cn %cd %s", "main..task"];
    let before = work.run(&said);

    let head = work.head("task");
    let next = work.credit(true, &[&sent.head]).up_to(&head).await.unwrap();
    work.run(&["push", "-q", &remote, &to_task(&next.head)]);
    // Nothing moves until it went; then the same files, people, dates and words, on what was sent before.
    assert_eq!(work.head("task~2"), hand);
    next.settle().await;
    assert_eq!(work.head("task"), next.head);
    assert_eq!(work.head("task~3"), sent.head);
    assert_eq!(work.head("task^2"), work.head("theirs"));
    assert_eq!(work.run(&said), before);
    assert_eq!(work.message("task~2"), "By hand");
    assert_eq!(work.run(&["status", "--porcelain"]), "");

    // The person's own push of what they commit next goes through.
    let again = work.by_hand("c.txt", "By hand again");
    work.run(&["push", "-q", &remote, "task"]);
    let there = work.run(&["ls-remote", &remote, "refs/heads/task"]);
    assert_eq!(there, format!("{again}\trefs/heads/task"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agents_commit_under_a_merge_of_althars_is_made_again_and_the_merge_as_it_was() {
    let work = Work::new();
    work.commit("a.txt", &format!("An agent's{CLAUDE}"));
    work.merges_theirs();
    let (head, said) = (work.head("task"), work.message("task"));
    let made = work.credit(true, &[]).up_to(&head).await.unwrap();
    made.settle().await;
    assert_eq!(work.message("task"), said);
    let agents = format!("An agent's\n\n{CO_AUTHOR_LINE}");
    assert_eq!(work.message("task~1"), agents);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_isnt_the_persons_by_hand_is_credited_though_it_was_written_outside_every_turn() {
    let work = Work::new();
    work.commit("a.txt", &format!("An agent's{CLAUDE}"));
    // Another tool's agent's, one Althar made of what was left, and one an agent picked or amended in its turn.
    work.by_hand("b.txt", &format!("Brought in{CLAUDE}"));
    work.by_hand("c.txt", "Left in the folder");
    work.git.made_by_althar(work.path()).await;
    let picked = format!("--date={HAND} +0000");
    work.run(&["commit", "-q", "--allow-empty", &picked, "-m", "Picked"]);
    let head = work.head("task");
    let made = work.credit(true, &[]).up_to(&head).await.unwrap();
    made.settle().await;
    let names = ["task~3", "task~2", "task~1", "task"];
    let said = ["An agent's", "Brought in", "Left in the folder", "Picked"];
    for (name, said) in names.into_iter().zip(said) {
        assert_eq!(work.message(name), format!("{said}\n\n{CO_AUTHOR_LINE}"));
    }
}
