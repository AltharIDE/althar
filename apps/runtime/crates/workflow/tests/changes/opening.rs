//! A task's pull request opened, and the next one after it merged or closed: one for each branch whatever stopped Althar on
//! the way, with the commits the lead made and the person wants in it, and nothing left on a branch nobody knows of.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use althar_connectors::errors::Reason;
use althar_connectors::model::{ChangeRequest, Product};
use althar_connectors::testing::{FakeFailure, FakeService, FakeServiceOptions};
use althar_kit::errors::{ErrorCode, OpenRefusal, PushRefusal, ShipRefusal};
use althar_rt_store::ActError;
use althar_rt_workflow::failed::Failed;

use crate::merged::id;
use crate::pushing::head;
use crate::settling::in_repository;
use crate::stage::{DEVICE, Stage, TASK, person};
use crate::support::home::PROJECT;
use crate::waiting::{commit, git};

const AT: &str = "2026-11-02T08:00:00.000Z";
pub const BRANCH: &str = "althar/ship-it";
pub const NEXT: &str = "althar/ship-it-2";
const RECORDED: &str = "SELECT branch FROM repository_changes ORDER BY created_at, rowid";
pub const ON: &str = "SELECT branch FROM folders ORDER BY id LIMIT 1";

/// A task whose branch has a commit and no pull request yet, whose last run is over. The host has one pull request, #1, of
/// someone else's.
pub struct Ready {
    pub stage: Stage,
    pub root: tempfile::TempDir,
    pub work: PathBuf,
    pub remote: PathBuf,
    /// What happens as the host is next asked for the repository, once: as someone at work in the folder does meanwhile.
    pub meanwhile: Arc<Mutex<Option<Meanwhile>>>,
    /// Its host, once it no longer shows Althar any checks.
    pub hides_checks: Arc<OnceLock<Arc<FakeService>>>,
}

type Meanwhile = Box<dyn FnOnce() + Send>;

impl Ready {
    pub async fn new() -> Self {
        Self::hosted(|_| {}).await
    }

    /// One whose host is said more of.
    pub async fn hosted(says: impl FnOnce(&mut FakeServiceOptions)) -> Self {
        // By its real path, as git says where a checkout is: a computer's own folder for these may be a link, or shortened.
        let real = althar_kit::files::real_path(&std::env::temp_dir()).unwrap();
        let root = tempfile::tempdir_in(real).unwrap();
        let (remote, work) = (root.path().join("remote.git"), root.path().join("work"));
        std::fs::create_dir(&work).unwrap();
        git(
            root.path(),
            &["init", "-q", "--bare", "-b", "main", "remote.git"],
        );
        git(&work, &["init", "-q", "-b", "main"]);
        commit(&work, "a.txt", "one");
        git(&work, &["push", "-q", remote.to_str().unwrap(), "main"]);
        // Its address on its host; what goes there goes where the host says to push.
        let page = "https://github.com/meridian/api.git";
        git(&work, &["remote", "add", "origin", page]);
        git(&work, &["switch", "-q", "-c", BRANCH]);
        commit(&work, "b.txt", "two");
        let at = remote.clone();
        let hosted = root.path().to_owned();
        let meanwhile: Arc<Mutex<Option<Meanwhile>>> = Arc::default();
        let next = meanwhile.clone();
        let hides_checks: Arc<OnceLock<Arc<FakeService>>> = Arc::default();
        let hides = hides_checks.clone();
        let mut options = FakeServiceOptions {
            push_url: Some(Arc::new(move |path| {
                let kept = match (path[0].as_str(), path[1].as_str()) {
                    ("meridian", "api") => "remote.git",
                    ("you", _) => "fork.git",
                    _ => "web.git",
                };
                hosted.join(kept).to_str().unwrap().to_owned()
            })),
            head_of: Some(Arc::new(move |number| match number {
                1 => Some("a".repeat(40)),
                2 => Some(head(&at, BRANCH)),
                n => Some(head(&at, &format!("{BRANCH}-{}", n - 1))),
            })),
            waits_for: Some(Arc::new(move |method| {
                let does = (method == "repository").then(|| next.lock().unwrap().take());
                if let Some(does) = does.flatten() {
                    does();
                }
                if let Some(host) = hides.get().filter(|_| method == "checks") {
                    host.fail_next(method, Reason::Forbidden, FakeFailure::default());
                }
                Box::pin(std::future::ready(()))
            })),
            ..FakeServiceOptions::of(Product::GitHub)
        };
        says(&mut options);
        let stage = Stage::on(options).await;
        let path = work.to_str().unwrap();
        in_repository(&stage, path);
        stage.run(&format!(
            "DELETE FROM external_links;
             UPDATE connections SET state = 'ready';
             INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, branch, state, created_at, branched_at)
               VALUES ('{folder}', '{PROJECT}', '{TASK}', '{binding}', '{DEVICE}', 'write', '{path}', 'main', '{base}', '{BRANCH}', 'ready', '{AT}', '{AT}');
             INSERT INTO runs (id, project_id, task_id, workflow_version_id, policy_id, state, created_at)
               VALUES ('{run}', '{PROJECT}', '{TASK}', 'wfv_1', 'pol_1', 'succeeded', '{AT}');",
            folder = id("ws", 1),
            binding = id("repo", 1),
            base = head(&work, "main"),
            run = id("run", 1),
        ));
        Self {
            stage,
            root,
            work,
            remote,
            meanwhile,
            hides_checks,
        }
    }

    /// Its pull request merged, with commits after it: `files`, each with its words.
    pub async fn merged_with(files: &[(&str, &str)]) -> Self {
        let on = Self::new().await;
        on.open().await.unwrap();
        on.merges(2).await;
        for (file, words) in files {
            on.commits(file, words);
        }
        on
    }

    /// The host has another repository, with what the first has on main.
    pub fn hosts(&self, path: &[&str], kept: &str) {
        self.stage.host.add_repository(path);
        let clone = ["clone", "-q", "--bare", "remote.git", kept];
        git(self.root.path(), &clone);
    }

    pub async fn open(&self) -> Result<(), Failed> {
        let changes = &self.stage.changes;
        changes.open_change(person(), TASK.to_owned()).await
    }

    pub async fn refused(&self) -> ErrorCode {
        match self.open().await.unwrap_err() {
            Failed::Act(ActError::Refused(code)) => *code,
            other => panic!("another refusal: {other:?}"),
        }
    }

    pub async fn why(&self) -> OpenRefusal {
        match self.refused().await {
            ErrorCode::NoChangeToOpen { why, .. } => why,
            other => panic!("another refusal: {other:?}"),
        }
    }

    /// Those Althar opened.
    pub fn opened(&self) -> Vec<ChangeRequest> {
        let all = self.stage.host.changes().into_iter();
        all.filter(|change| change.number.0 > 1.0).collect()
    }

    /// The task's work in a second repository, on a branch with a commit.
    pub fn changes_web(&self) {
        self.hosts(&["meridian", "web"], "web.git");
        git(self.root.path(), &["clone", "-q", "web.git", "web"]);
        let web = self.root.path().join("web");
        let page = "https://github.com/meridian/web.git";
        git(&web, &["remote", "set-url", "origin", page]);
        git(&web, &["switch", "-q", "-c", BRANCH]);
        commit(&web, "w.txt", "web");
        let later = "2026-11-02T08:00:01.000Z";
        self.stage.run(&format!(
            "INSERT INTO repository_bindings (id, project_id, slug, role, display_name, default_base_ref, created_at)
               VALUES ('{binding}', '{PROJECT}', 'web', 'secondary', 'Web', 'main', '{later}');
             INSERT INTO repository_locations (id, project_id, binding_id, device_id, kind, path, state, created_at)
               VALUES ('{location}', '{PROJECT}', '{binding}', '{DEVICE}', 'checkout', '{path}', 'ready', '{AT}');
             INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, branch, state, created_at, branched_at)
               VALUES ('{folder}', '{PROJECT}', '{TASK}', '{binding}', '{DEVICE}', 'write', '{path}', 'main', '{base}', '{BRANCH}', 'ready', '{AT}', '{AT}');",
            binding = id("repo", 2),
            location = id("loc", 2),
            folder = id("ws", 2),
            path = web.to_str().unwrap(),
            base = head(&web, "main"),
        ));
    }

    pub fn there(&self, branch: &str) -> String {
        head(&self.remote, &format!("refs/heads/{branch}"))
    }

    pub fn commits(&self, file: &str, words: &str) -> String {
        commit(&self.work, file, words);
        head(&self.work, "HEAD")
    }

    /// The files a branch of the remote has over its main.
    pub fn files_past_main(&self, branch: &str) -> Vec<String> {
        let range = format!("main...{branch}");
        let named = git(&self.remote, &["diff", "--name-only", &range]);
        named.lines().map(str::to_owned).collect()
    }

    /// The host squashes the task's branch into main, and Althar sees it.
    pub async fn merges(&self, number: u64) {
        let tree = git(
            &self.remote,
            &["merge-tree", "--write-tree", "main", BRANCH],
        );
        let squash = ["commit-tree", &tree, "-p", "main", "-m", "squashed"];
        let squash = git(&self.remote, &squash);
        git(&self.remote, &["update-ref", "refs/heads/main", &squash]);
        self.stage.host.merge_by_hand(number);
        self.stage.look().await;
    }

    pub async fn closes(&self, number: u64) {
        self.stage.host.close(number);
        self.stage.look().await;
    }

    pub fn left_marked(&self) -> String {
        git(&self.work, &["for-each-ref", "refs/althar/switching/"])
    }

    /// Writes to a table fail, as a stop there leaves it.
    pub fn stops_at(&self, what: &str) {
        self.stage.run(&format!(
            "CREATE TRIGGER stop BEFORE {what} BEGIN SELECT RAISE(ABORT, 'stopped here'); END;"
        ));
    }

    pub fn goes_on(&self) {
        self.stage.run("DROP TRIGGER stop");
    }
}

#[tokio::test]
async fn it_opens_a_draft_of_what_was_committed_once_and_the_second_press_hears_it_has_one() {
    let on = Ready::new().await;
    std::fs::write(on.work.join("notes.txt"), "not committed").unwrap();
    on.open().await.unwrap();
    let [opened] = &on.opened()[..] else {
        panic!("one pull request");
    };
    assert!(opened.draft);
    assert_eq!(opened.title, "Round up");
    assert_eq!(
        (opened.source.as_str(), opened.target.as_str()),
        (BRANCH, "main")
    );
    assert_eq!(on.files_past_main(BRANCH), ["b.txt"]);
    let kept: String = on.stage.one(
        "SELECT c.head_commit || ' ' || c.pull_request_state || ' ' || l.listening || ' ' || l.key FROM repository_changes c
           JOIN external_links l ON l.url = c.pull_request_url",
    );
    assert_eq!(kept, format!("{} draft 1 #2", on.there(BRANCH)));
    let said = "SELECT content ->> '$.summary' FROM thread_items WHERE kind = 'step_result'";
    assert_eq!(
        on.stage.column::<String>(said),
        ["Opened draft pull request #2. Left out what the lead didn't commit: `notes.txt`."]
    );
    assert_eq!(on.why().await, OpenRefusal::Opened);
    assert_eq!(on.opened().len(), 1);
}

#[tokio::test]
async fn stopped_after_its_push_after_its_opening_or_before_its_record_it_is_one_pull_request() {
    let on = Ready::new().await;
    let failure = FakeFailure::default();
    (on.stage.host).fail_next("openChange", Reason::Unreachable, failure);
    on.open().await.unwrap_err();
    assert_eq!(on.there(BRANCH), head(&on.work, "HEAD"));
    assert_eq!(on.opened(), []);
    // Opened, its answer lost on the way.
    on.stage.host.lose_opened();
    on.open().await.unwrap_err();
    assert_eq!(on.opened().len(), 1);
    // Opened, and Althar stopped before it kept it.
    on.stops_at("INSERT ON repository_changes");
    on.open().await.unwrap_err();
    assert_eq!(
        on.stage.one::<i64>("SELECT count(*) FROM external_links"),
        0
    );
    assert_eq!(on.stage.one::<i64>("SELECT count(*) FROM change_sets"), 0);
    on.goes_on();
    on.open().await.unwrap();
    assert_eq!(on.opened().len(), 1);
    assert_eq!(on.stage.column::<String>(RECORDED), [BRANCH]);
    assert_eq!(
        on.stage.one::<String>("SELECT key FROM external_links"),
        "#2"
    );
}

#[tokio::test]
async fn after_a_merge_the_next_has_only_what_came_after_on_a_branch_from_main_as_it_is_there() {
    let on = Ready::new().await;
    on.open().await.unwrap();
    on.merges(2).await;
    let old = on.there(BRANCH);
    on.commits("c.txt", "three");
    on.open().await.unwrap();
    let opened = on.opened();
    assert_eq!(opened.len(), 2);
    assert_eq!(opened[1].source, NEXT);
    assert_eq!(opened[1].title, "After #2: Round up");
    assert_eq!(on.files_past_main(NEXT), ["c.txt"]);
    // The merged branch stays as it was, there and here.
    assert_eq!(on.there(BRANCH), old);
    assert_eq!(on.stage.one::<String>(ON), NEXT);
    assert_eq!(git(&on.work, &["branch", "--show-current"]), NEXT);
    assert_eq!(on.left_marked(), "");
    assert_eq!(on.stage.column::<String>(RECORDED), [BRANCH, NEXT]);
    assert_eq!(on.stage.one::<String>("SELECT state FROM tasks"), "open");
    assert_eq!(on.why().await, OpenRefusal::Opened);
}

#[tokio::test]
async fn a_round_opens_the_next_by_itself_only_as_it_ended_and_the_person_from_work_they_stopped_too()
 {
    let on = Ready::merged_with(&[("c.txt", "three")]).await;
    let changes = &on.stage.changes;
    // Stopped as it ended, its work waits to be carried on.
    for state in ["suspended", "failed", "cancelled"] {
        on.stage.run(&format!("UPDATE runs SET state = '{state}'"));
        match changes.open_next(TASK.to_owned()).await.unwrap_err() {
            Failed::Act(ActError::Refused(code)) => assert!(
                matches!(*code, ErrorCode::NoChangeToOpen { why, .. } if why == OpenRefusal::Working),
                "{state}"
            ),
            other => panic!("another refusal: {other:?}"),
        }
        assert_eq!(on.opened().len(), 1);
    }
    on.stage.run("UPDATE runs SET state = 'suspended'");
    on.open().await.unwrap();
    assert_eq!(on.opened()[1].source, NEXT);
    on.closes(3).await;
    on.commits("d.txt", "four");
    on.stage.run("UPDATE runs SET state = 'succeeded'");
    changes.open_next(TASK.to_owned()).await.unwrap();
    assert_eq!(on.opened().len(), 3);
}

#[tokio::test]
async fn no_part_of_what_a_pull_request_says_goes_out_with_a_credential() {
    let on = Ready::new().await;
    let made_up = "made-up-4-a-test-".repeat(2);
    let set = format!("UPDATE tasks SET title = 'Round up, not sk-{made_up}'");
    on.stage.run(&set);
    on.open().await.unwrap();
    on.merges(2).await;
    on.commits("c.txt", &format!("Send `Bearer {made_up}` on"));
    on.open().await.unwrap();
    let opened = on.opened();
    assert_eq!(opened[0].title, "Round up, not [REDACTED]");
    assert_eq!(opened[1].title, "After #2: Round up, not [REDACTED]");
    // What it says of itself is made of its commits.
    let said = &opened[1].body;
    assert!(said.contains("Send `Bearer [REDACTED]` on"), "{said}");
}

#[tokio::test]
async fn after_a_close_the_next_is_the_branch_as_it_is() {
    let on = Ready::new().await;
    on.open().await.unwrap();
    on.closes(2).await;
    assert_eq!(on.why().await, OpenRefusal::Nothing);
    let head = on.commits("c.txt", "three");
    on.open().await.unwrap();
    assert_eq!(on.there(NEXT), head);
    assert_eq!(on.files_past_main(NEXT), ["b.txt", "c.txt"]);
}

#[tokio::test]
async fn what_isn_t_committed_or_conflicts_leaves_the_worktree_as_it_was() {
    let on = Ready::new().await;
    on.open().await.unwrap();
    on.merges(2).await;
    let head_was = on.commits("b.txt", "three");
    std::fs::write(on.work.join("b.txt"), "not committed").unwrap();
    let ErrorCode::NoChangeToOpen { why, paths, .. } = on.refused().await else {
        panic!("another refusal");
    };
    assert_eq!(why, OpenRefusal::Uncommitted);
    assert_eq!(paths.unwrap(), ["b.txt"]);
    git(&on.work, &["checkout", "-q", "--", "b.txt"]);
    // Someone's commit on main touches the same line.
    let theirs = on.root.path().join("theirs");
    git(on.root.path(), &["clone", "-q", "remote.git", "theirs"]);
    commit(&theirs, "b.txt", "theirs");
    git(&theirs, &["push", "-q", "origin", "main"]);
    let ErrorCode::NoChangeToOpen { why, paths, .. } = on.refused().await else {
        panic!("another refusal");
    };
    assert_eq!(why, OpenRefusal::Conflicts);
    assert_eq!(paths.unwrap(), ["b.txt"]);
    assert_eq!(git(&on.work, &["branch", "--show-current"]), BRANCH);
    assert_eq!(head(&on.work, "HEAD"), head_was);
    assert_eq!(git(&on.work, &["branch", "--list", NEXT]), "");
    assert_eq!(git(&on.work, &["status", "--porcelain"]), "");
    assert_eq!(on.left_marked(), "");
    assert_eq!(on.opened().len(), 1);
}

#[tokio::test]
async fn stopped_as_the_next_is_pushed_it_goes_on_with_the_branch_it_made() {
    let on = Ready::new().await;
    on.open().await.unwrap();
    on.merges(2).await;
    on.commits("c.txt", "three");
    let failure = FakeFailure::default();
    (on.stage.host).fail_next("openChange", Reason::Unreachable, failure);
    on.open().await.unwrap_err();
    on.commits("d.txt", "four");
    on.open().await.unwrap();
    assert_eq!(on.opened().len(), 2);
    assert_eq!(on.opened()[1].source, NEXT);
    assert_eq!(on.files_past_main(NEXT), ["c.txt", "d.txt"]);
}

#[tokio::test]
async fn what_the_person_left_out_is_in_no_pull_request() {
    // Left out after a merge: the next has what came after it alone.
    let on = Ready::new().await;
    on.open().await.unwrap();
    on.merges(2).await;
    let left = on.commits("left.txt", "left out");
    let name = format!("refs/althar/left-out/{}", id("ws", 1));
    git(&on.work, &["update-ref", &name, &left]);
    assert_eq!(on.why().await, OpenRefusal::Settled);
    on.commits("c.txt", "three");
    on.open().await.unwrap();
    assert_eq!(on.files_past_main(NEXT), ["c.txt"]);

    // Left out before it had any: nothing goes, then what came after alone.
    let on = Ready::new().await;
    git(&on.work, &["update-ref", &name, "HEAD"]);
    on.open().await.unwrap();
    assert_eq!(on.opened(), []);
    assert_eq!(git(&on.remote, &["branch", "--list", "althar/*"]), "");
    on.commits("c.txt", "three");
    on.open().await.unwrap();
    assert_eq!(on.files_past_main(NEXT), ["c.txt"]);
    assert_eq!(on.opened()[0].title, "Round up");
}

#[tokio::test]
async fn nothing_goes_while_an_agent_is_at_work_or_its_work_waits_for_ship_or_git_is_halfway() {
    let on = Ready::new().await;
    on.stage
        .run(&format!("UPDATE threads SET waits_for_place = '{AT}'"));
    on.stage.run("UPDATE runs SET state = 'running'");
    assert_eq!(on.why().await, OpenRefusal::Working);
    on.stage.run("UPDATE threads SET waits_for_place = NULL");
    on.stage
        .run(&format!("UPDATE folders SET held_at = '{AT}'"));
    let ErrorCode::ShipRefused { why } = on.refused().await else {
        panic!("another refusal");
    };
    assert_eq!(why, ShipRefusal::Held);
    on.stage.run("UPDATE folders SET held_at = NULL");
    // A rebase stopped halfway: its head is neither what was nor what will be.
    on.commits("c.txt", "three");
    let edits = [
        "-c",
        "sequence.editor=sed -i.bak s/^pick/edit/",
        "rebase",
        "-q",
        "-i",
        "main",
    ];
    git(&on.work, &edits);
    assert_eq!(on.why().await, OpenRefusal::Working);
    git(&on.work, &["rebase", "--abort"]);
    assert_eq!(git(&on.remote, &["branch", "--list", "althar/*"]), "");
    on.open().await.unwrap();
    on.stage.run("UPDATE tasks SET state = 'abandoned'");
    assert_eq!(on.why().await, OpenRefusal::Settled);
}

#[tokio::test]
async fn a_branch_with_nothing_of_its_own_opens_none_and_a_default_branch_is_never_pushed() {
    let on = Ready::new().await;
    // Merged on the host by hand already, which this computer hasn't fetched.
    git(
        &on.work,
        &["push", "-q", on.remote.to_str().unwrap(), "HEAD:main"],
    );
    on.open().await.unwrap();
    assert_eq!(on.opened(), []);
    assert_eq!(git(&on.remote, &["branch", "--list", "althar/*"]), "");

    let on = Ready::new().await;
    git(&on.work, &["switch", "-q", "main"]);
    git(&on.work, &["merge", "-q", BRANCH]);
    on.stage.run("UPDATE folders SET branch = 'main'");
    let Failed::Push(refused) = on.open().await.unwrap_err() else {
        panic!("another refusal");
    };
    assert_eq!(refused.why, PushRefusal::Protected);
    assert_eq!(refused.remote, "meridian/api/main");
}

#[tokio::test]
async fn on_a_host_that_isn_t_connected_nothing_goes_and_it_says_which() {
    let on = Ready::new().await;
    on.stage.run("UPDATE connections SET state = 'removed'");
    let ErrorCode::NotConnected { service } = on.refused().await else {
        panic!("another refusal");
    };
    assert_eq!(service.unwrap(), "GitHub");
    on.stage
        .run("UPDATE connections SET state = 'reauth_required'");
    let Failed::Host(failed) = on.open().await.unwrap_err() else {
        panic!("another refusal");
    };
    assert_eq!(failed.reason, Reason::Unauthorized);
    assert_eq!(git(&on.remote, &["branch", "--list", "althar/*"]), "");
}

#[tokio::test]
async fn of_several_repositories_each_opens_its_own_and_one_the_host_refused_opens_at_the_next_press()
 {
    let on = Ready::new().await;
    on.changes_web();
    let failure = FakeFailure {
        after: 1,
        ..FakeFailure::default()
    };
    (on.stage.host).fail_next("openChange", Reason::Rejected, failure);
    let Failed::Host(failed) = on.open().await.unwrap_err() else {
        panic!("another refusal");
    };
    let said = "in Web: The fake openChange failed (rejected); meridian/api #2 is open";
    assert_eq!(failed.message, said);
    on.open().await.unwrap();
    assert_eq!(on.opened().len(), 2);
    let kept = "SELECT ref FROM external_links ORDER BY created_at, rowid";
    let kept = on.stage.column::<String>(kept);
    assert_eq!(kept, ["meridian/api#2", "meridian/web#3"]);
    // Both of the one run's work.
    assert_eq!(on.stage.one::<i64>("SELECT count(*) FROM change_sets"), 1);
    assert_eq!(on.why().await, OpenRefusal::Opened);
}

#[tokio::test]
async fn a_fork_s_branch_goes_to_the_fork_and_its_pull_request_where_the_project_says() {
    let on = Ready::new().await;
    on.hosts(&["you", "api"], "fork.git");
    let fork = "https://github.com/you/api.git";
    git(&on.work, &["remote", "rename", "origin", "upstream"]);
    git(&on.work, &["remote", "add", "origin", fork]);
    on.stage
        .run("UPDATE repository_bindings SET change_target = 'upstream'");
    on.open().await.unwrap();
    assert_eq!(
        on.stage.one::<String>("SELECT ref FROM external_links"),
        "meridian/api#2"
    );
    let from = on.stage.host.fork_of(2).unwrap();
    assert_eq!(from, ["you", "api"]);
    assert_eq!(git(&on.remote, &["branch", "--list", "althar/*"]), "");
    let fork = on.root.path().join("fork.git");
    assert_eq!(head(&fork, BRANCH), head(&on.work, "HEAD"));
}

#[tokio::test]
async fn a_reviewed_one_says_who_read_it_at_which_commit_and_what_changed_after() {
    let on = Ready::new().await;
    // A pass reads a copy of the worktree, made as a commit on its head.
    let copy = || {
        let tree = [
            "commit-tree",
            "HEAD^{tree}",
            "-p",
            "HEAD",
            "-m",
            "What a round reads",
        ];
        git(&on.work, &tree)
    };
    let first = copy();
    let fix = on.commits("b.txt", "rounded up");
    let second = copy();
    on.stage.run(&format!(
        "INSERT INTO workflow_executions (id, project_id, run_id, workflow_version_id, state, created_at)
           VALUES ('{execution}', '{PROJECT}', '{run}', 'wver_1', 'succeeded', '{AT}');",
        execution = id("wexe", 1),
        run = id("run", 1),
    ));
    let step = |n: u32, (key, round): (&str, u32), model: &str, output: &str| {
        let (node, attempt, session) = (id("node", n), id("natt", n), id("sess", n));
        on.stage.run(&format!(
            "INSERT INTO nodes (id, project_id, execution_id, node_key, iteration, type, added_in_revision, state, created_at)
               VALUES ('{node}', '{PROJECT}', '{execution}', '{key}', {round}, 'agent', 1, 'succeeded', '{AT}');
             INSERT INTO provider_sessions (id, project_id, thread_id, agent_id, model, state, started_at)
               VALUES ('{session}', '{PROJECT}', 'thr_1', 'codex', '{model}', 'ended', '{AT}');
             INSERT INTO node_attempts (id, project_id, node_id, attempt_number, run_attempt_id, controller_generation, provider_session_id, state, output, admitted_at, ended_at)
               VALUES ('{attempt}', '{PROJECT}', '{node}', 1, 'ratt_1', 1, '{session}', 'succeeded', '{output}', '2026-11-02T08:0{n}:00.000Z', '2026-11-03T08:0{n}:00.000Z');",
            execution = id("wexe", 1),
        ));
    };
    step(1, ("implement", 0), "built-it", "{}");
    step(2, ("review", 0), "read-it", r#"{"verdict":"findings"}"#);
    step(3, ("settle", 0), "built-it", "{}");
    step(4, ("review", 1), "read-it", r#"{"verdict":"passed"}"#);
    for (n, attempt, commit) in [(1, 2, &first), (2, 4, &second)] {
        on.stage.run(&format!(
            "INSERT INTO folder_snapshots (id, project_id, folder_id, node_attempt_id, commit_sha, reason, taken_at)
               VALUES ('{}', '{PROJECT}', '{}', '{}', '{commit}', 'review', '{AT}');",
            id("snap", n),
            id("ws", 1),
            id("natt", attempt),
        ));
    }
    let finding = |n: u32, state: &str, response: &str| {
        on.stage.run(&format!(
            "INSERT INTO findings (id, project_id, review_attempt_id, severity, claim, state, response, created_at, settled_at)
               VALUES ('{}', '{PROJECT}', '{}', 'major', 'It cuts half a cent', '{state}', '{response}', '2026-11-02T08:0{n}:00.000Z', '{AT}');",
            id("find", n),
            id("natt", 2),
        ));
    };
    finding(1, "fixed", "Totals round up");
    finding(2, "set_aside", "It is what the till does");
    let fixed = |n: u32, commit: &str| {
        on.stage.run(&format!(
            "INSERT INTO record_events (sequence, id, project_id, aggregate_type, aggregate_id, aggregate_revision, type, payload, actor_id, occurred_at)
               VALUES (90000{n}, '{}', '{PROJECT}', 'finding', '{}', 1, 'finding.fixed', json_object('commit', '{commit}'), 'act_1', '{AT}');",
            id("evt", n),
            id("find", n),
        ));
    };
    fixed(1, &fix[..8]);
    on.open().await.unwrap();
    let body = on.opened()[0].body.clone();
    let short = &fix[..7];
    assert!(body.starts_with("<picture>"), "{body}");
    let seal = format!("ring.svg?model=read-it&sha={short}&passes=2&date=2026-11-03");
    assert!(body.contains(&seal), "{body}");
    let folded = format!(
        "<summary>Reviewed by read-it in 2 passes, at <code>{short}</code></summary>\n\n\
         **What changed after review**\n\n- Totals round up {short}\n\n\
         **Looked at and kept**\n\n- It cuts half a cent — It is what the till does\n\n\
         <sub>Built by built-it · Reviewed by read-it</sub>\n</details>"
    );
    assert!(body.contains(&folded), "{body}");
}
