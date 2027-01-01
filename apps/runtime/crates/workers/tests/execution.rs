//! Task folders open on a worker, and what works in them (packages/runtime/tests/api/workerWorkspace/{workerWorkspaceHold,
//! workerWorkspaceSideBySide}.test.ts), over the workspace's own port with a computer that does what a worker does.
#![cfg(unix)]

#[path = "support/computer.rs"]
mod computer;
#[allow(dead_code, reason = "the git crate's own, of which these use some")]
#[path = "../../git/tests/git/support.rs"]
mod support;

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_kit::background::{Background, Scope};
use althar_kit::clock::SystemClock;
use althar_rt_workers::enrolled::{Resume, WaitsFor, WorkersHere};
use althar_rt_workers::execution::{
    Agent, Aside, Assigned, At, Behind, Beside, BranchPush, Execution, FetchesFrom, Helper,
    HowOpens, NotPushed, Opening, OpensFolder, Owned, Started, TaskFolders,
};
use althar_rt_workers::network;
use althar_rt_workers::runs::commands::{Kind, Outcome, Starts};
use althar_rt_workers::runs::files::Ref;
use althar_rt_workers::runs::state::{TaskFolder, Torn};
use computer::{Computer, Hello, git};
use futures_util::future::BoxFuture;
use support::{Folder, althar, repository};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn id(prefix: &str, digit: char) -> String {
    format!("{prefix}{}", digit.to_string().repeat(32))
}

/// What the runtime knows of its tasks, as a test has it.
#[derive(Default)]
struct Tasks {
    owned: Mutex<Owned>,
    opening: Mutex<Option<Opening>>,
    asides: Mutex<Vec<Aside>>,
}

impl TaskFolders for Tasks {
    fn fetches_from(&self, _: &str) -> BoxFuture<'static, Option<FetchesFrom>> {
        Box::pin(std::future::ready(None))
    }

    fn owned_on(&self, _: &str) -> BoxFuture<'static, Result<Owned, String>> {
        let owned = self.owned.lock().unwrap().clone();
        Box::pin(std::future::ready(Ok(owned)))
    }

    fn opening_on(&self, _: &str) -> BoxFuture<'static, Option<Opening>> {
        let opening = self.opening.lock().unwrap().clone();
        Box::pin(std::future::ready(opening))
    }

    fn set_aside(&self, aside: Aside) -> BoxFuture<'static, ()> {
        self.asides.lock().unwrap().push(aside);
        Box::pin(std::future::ready(()))
    }

    fn torn(&self, _: &str, _: Vec<Torn>) -> BoxFuture<'static, ()> {
        Box::pin(std::future::ready(()))
    }
}

/// A workspace that takes workers, with one connected and a task's worktree here.
struct Home {
    profile: tempfile::TempDir,
    tasks: Arc<Tasks>,
    scope: Option<Scope>,
    execution: Execution,
    computer: Computer,
    worker_id: String,
    worktree: Folder,
    path: String,
}

fn execution(profile: &Path, tasks: &Arc<Tasks>, scope: &Scope) -> Execution {
    let opens = network::Opens {
        profile: profile.to_owned(),
        worktrees: profile.join("worktrees").into(),
        workspace_id: id("home_", '1'),
        background: Background::new(SystemClock::shared()),
        release: None,
        connects: None,
    };
    let execution = Execution::new(opens, althar(), scope);
    execution.task_folders(tasks.clone());
    execution
}

impl Home {
    async fn new() -> Self {
        Self::with(Arc::new(|_| {})).await
    }

    async fn with(hello: Hello) -> Self {
        let profile = tempfile::tempdir().unwrap();
        let (tasks, scope) = (Arc::new(Tasks::default()), Scope::new());
        let execution = execution(profile.path(), &tasks, &scope);
        execution.workspace_tools(4100);
        let (key, public) = computer::key();
        let grant = execution.add(public, "box", None).await.unwrap();
        let worker_id = grant.worker_id.clone();
        execution
            .assign(&worker_id, vec![id("proj_", '3')])
            .await
            .unwrap();
        let computer = Computer::new(grant, key, hello);
        computer.connects().await;
        let worktree = repository();
        let path = worktree
            .canonicalize()
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let home = Self {
            profile,
            tasks,
            scope: Some(scope),
            execution,
            computer,
            worker_id,
            worktree,
            path,
        };
        home.until(|home| home.is_connected()).await;
        home
    }

    fn is_connected(&self) -> bool {
        !self.execution.list(&id("proj_", '3')).is_empty()
    }

    #[track_caller]
    fn until(&self, is_so: impl Fn(&Self) -> bool) -> impl Future<Output = ()> {
        let asked = std::panic::Location::caller();
        async move {
            for _ in 0..1000 {
                if is_so(self) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("it never was so, at {asked}");
        }
    }

    /// The workspace stops, and starts again with what it kept.
    async fn restarts(&mut self) {
        self.execution.close().await;
        drop(self.scope.take());
        self.computer.drops();
        let scope = Scope::new();
        self.execution = execution(self.profile.path(), &self.tasks, &scope);
        self.scope = Some(scope);
        self.execution.listen().await.unwrap();
        self.computer
            .finds_it_at(self.execution.port().expect("a port"));
        self.execution.workspace_tools(4100);
    }

    fn at(&self) -> At<'_> {
        At {
            worker_id: &self.worker_id,
            project_id: PROJECT,
            worktree: &self.path,
        }
    }

    fn opening(&self) -> Opening {
        Opening {
            worker_id: self.worker_id.clone(),
            project_id: PROJECT.to_owned(),
            folder_id: id("ws_", '4'),
            worktree: self.path.clone(),
            provider_id: "codex".to_owned(),
            tool_port: 4100,
            setup: None,
            teardown: None,
            repositories: None,
            begins: None,
        }
    }

    fn how(&self) -> Option<HowOpens> {
        let opening = self.opening();
        let how = OpensFolder {
            opening,
            record: None,
            unfinished: None,
        };
        Some(Box::pin(std::future::ready(Ok(how))))
    }

    async fn runs(&self, digit: char, command: &str) -> Started {
        let starts = Starts {
            id: id("proc_", digit),
            directory: String::new(),
            kind: Kind::Command(command.to_owned()),
            hears: Arc::new(|_| {}),
        };
        let started = self
            .execution
            .starts_command(self.at(), self.how(), starts)
            .await;
        started.unwrap_or_else(|error| panic!("{error}"))
    }

    /// Runs one to its end.
    async fn ran(&self, digit: char, command: &str) {
        let started = self.runs(digit, command).await;
        let exit = started.process.exit.known_then().await.unwrap();
        assert_eq!((exit.outcome, exit.code), (Outcome::Exited, Some(0)));
        started.held.close().await;
    }

    async fn lead(&self) -> Agent {
        let lead = self.execution.starts_lead(&self.opening(), None).await;
        lead.unwrap_or_else(|error| panic!("{error}"))
    }

    fn there(&self) -> std::path::PathBuf {
        self.computer.folder(&id("ws_", '4'))
    }

    fn head(&self) -> String {
        git(&self.worktree, &["rev-parse", "HEAD"])
    }
}

const PROJECT: &str = "proj_33333333333333333333333333333333";
const COMMITS: &str = "echo more > more.txt && git add more.txt && git commit -qm More";

#[tokio::test(flavor = "multi_thread")]
async fn a_helper_that_says_more_than_the_workspace_takes_in_is_stopped_saying_why() {
    let home = Home::new().await;
    let lead = home.lead().await;
    let opening = home.opening();
    let beside = Beside {
        worker_id: home.worker_id.clone(),
        project_id: PROJECT.to_owned(),
        worktree: home.path.clone(),
        tool_port: opening.tool_port,
    };
    let helper = Helper {
        provider_id: opening.provider_id.clone(),
        ..Helper::default()
    };
    let helper = home.execution.starts_helper(&beside, helper).await;
    let mut helper = helper.unwrap_or_else(|error| panic!("{error}"));
    // It says back all it is told, and nothing of it is read: told a little at a time, as its computer takes it.
    let tells = async {
        while helper.input.write_all(&[b'a'; 16 * 1024]).await.is_ok() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let ended = tokio::select! {
        ended = helper.ended => ended,
        () = async { tells.await; std::future::pending().await } => unreachable!(),
    };
    assert!(ended.is_stopped);
    let why = ended.reason.unwrap_or_default();
    assert!(why.contains("so Althar stopped it"), "{why}");
    drop(lead);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lead_and_a_command_share_the_folder_and_it_closes_once_all_of_it_was_pushed() {
    let home = Home::new().await;
    let mut lead = home.lead().await;
    assert!(lead.opened.as_ref().unwrap().sent.is_some());
    assert_eq!(lead.path, home.there().to_str().unwrap());
    assert_eq!(lead.tool_port, 4200);
    lead.input.write_all(b"hello\n").await.unwrap();
    let mut said = [0; 6];
    lead.output.read_exact(&mut said).await.unwrap();
    assert_eq!(&said, b"hello\n");

    home.ran('1', COMMITS).await;
    assert_eq!(home.computer.starts(), 1);
    let held = home.execution.held(&home.worker_id).unwrap();
    assert_eq!((held.agents, held.commands), (1, 0));
    assert_eq!(home.execution.behind(&home.path), None);
    assert_eq!(home.execution.away(&home.path).unwrap().why, None);

    // Its lead at work, what is pushed may not be all of it: the folder stays.
    let sent = home
        .execution
        .pushes_from(home.at(), &[home.head()])
        .await
        .unwrap()
        .unwrap();
    assert!(!sent.is_dirty);
    let bundle = sent.bundle.as_ref().unwrap().path.clone();
    git(
        &home.worktree,
        &[
            "fetch",
            "-q",
            bundle.to_str().unwrap(),
            "HEAD:refs/heads/came",
        ],
    );
    assert_eq!(git(&home.worktree, &["rev-parse", "came"]), sent.commit);
    drop(sent);
    assert!(!bundle.exists());
    lead.held.close().await;
    assert!(lead.ended.await.is_stopped);
    assert!(home.execution.holds_open(home.at()));

    // Nothing runs there: what goes now is all of it.
    let came = git(&home.worktree, &["rev-parse", "came"]);
    let sent = home
        .execution
        .pushes_from(home.at(), std::slice::from_ref(&came))
        .await
        .unwrap()
        .unwrap();
    assert_eq!((sent.commit, sent.bundle.is_none()), (came, true));
    home.until(|home| home.computer.runs() == 0).await;
    assert!(!home.execution.holds_open(home.at()));
    // Once the workspace has its end too.
    home.until(|home| home.execution.behind(&home.path).is_none())
        .await;
    let nothing = home.execution.pushes_from(home.at(), &[]).await.unwrap();
    assert!(nothing.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_goes_on_through_a_dropped_connection() {
    let home = Home::new().await;
    let command = home
        .runs('1', "while [ ! -e go ]; do sleep 0.05; done; exit 3")
        .await;
    home.computer.drops();
    home.until(|home| !home.is_connected()).await;
    let away = "box isn’t connected, so the task’s branch can’t go up from there now.";
    assert!(home.execution.holds_open(home.at()));
    fs::write(home.there().join("go"), "").unwrap();
    home.computer.connects().await;
    let exit = command.process.exit.known_then().await.unwrap();
    assert_eq!(
        (exit.outcome, exit.code),
        (Outcome::Exited, Some(3)),
        "{away}"
    );
    command.held.close().await;
    assert_eq!(home.computer.starts(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_kept_through_a_restart_is_taken_up_as_it_was() {
    let mut home = Home::new().await;
    home.ran('1', COMMITS).await;
    home.restarts().await;
    let kept = "box isn’t connected. It keeps the task’s folder there, with what was done since its branch was last pushed, which goes up once it’s back.";
    assert_eq!(home.execution.behind(&home.path).as_deref(), Some(kept));
    assert_eq!(
        home.execution.away(&home.path).unwrap().why,
        Some(Behind::Kept)
    );
    // Carried to it as it is taken up.
    let refs = [Ref {
        name: "refs/remotes/origin/later".to_owned(),
        commit: home.head(),
    }];
    assert!(!home.execution.brings_refs(home.at(), &refs).await.unwrap());

    home.computer.connects().await;
    home.until(|home| home.execution.holds_open(home.at()))
        .await;
    assert_eq!(home.execution.behind(&home.path), None);
    assert_eq!(
        git(&home.there(), &["rev-parse", "refs/remotes/origin/later"]),
        home.head()
    );
    let lead = home.lead().await;
    assert!(lead.opened.is_none());
    assert_eq!(home.computer.starts(), 1);
    // Its worker is asked to update: what waits is its lead.
    home.execution.update(&home.worker_id, false).await.unwrap();
    home.until(|home| {
        let one = home.execution.enrolled().unwrap().remove(0);
        one.update_waits_for == [(home.path.clone(), WaitsFor::Work)]
    })
    .await;
    lead.held.close().await;
    // Its work isn't pushed: its stream is given up for the update, and the folder is the worker's still.
    let is_told = |home: &Home| home.computer.heard().iter().any(computer::is_update);
    home.until(is_told).await;
    let folder = id("ws_", '4');
    assert_eq!(
        home.execution.resume_of(&home.worker_id, &folder),
        Some(Resume::Away)
    );
    assert_eq!(home.computer.runs(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_worker_that_restarted_kept_of_a_folder_comes_back_here() {
    let home = Home::new().await;
    home.ran('1', &format!("{COMMITS} && echo loose > loose.txt"))
        .await;
    home.computer.restarts();
    home.until(|home| !home.is_connected()).await;
    home.computer.connects().await;
    home.until(|home| home.worktree.join("loose.txt").exists())
        .await;
    home.until(|home| home.execution.behind(&home.path).is_none())
        .await;
    assert_eq!(git(&home.worktree, &["log", "-1", "--format=%s"]), "More");
    assert_eq!(home.head(), git(&home.there(), &["rev-parse", "HEAD"]));
    assert!(!home.execution.holds_open(home.at()));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_comes_back_to_a_checkout_that_moved_is_kept_beside_it() {
    let home = Home::new().await;
    home.ran('1', COMMITS).await;
    home.computer.restarts();
    fs::write(home.worktree.join("mine.txt"), "mine").unwrap();
    home.until(|home| !home.is_connected()).await;
    home.computer.connects().await;
    let is_aside = |home: &Home| {
        let behind = home.execution.behind(&home.path).unwrap_or_default();
        behind.contains("kept beside it, at refs/althar/kept/")
    };
    home.until(is_aside).await;
    let kept = git(
        &home.worktree,
        &["for-each-ref", "--format=%(refname)", "refs/althar/kept/"],
    );
    assert_eq!(
        git(&home.worktree, &["show", &format!("{kept}:more.txt")]),
        "more"
    );
    assert!(!home.worktree.join("more.txt").exists());
    // Open again there, that is past; and what the folder had that the workspace's copy hasn't is brought here too.
    let lead = home.lead().await;
    assert_eq!(home.execution.behind(&home.path), None);
    let aside = home.tasks.asides.lock().unwrap().remove(0);
    assert_eq!((aside.came, aside.directory.as_str()), (Ok(()), ""));
    assert_eq!(
        git(&home.worktree, &["show", &format!("{}:more.txt", aside.at)]),
        "more"
    );
    let there = git(&home.there(), &["for-each-ref", "refs/althar/set-aside/"]);
    assert_eq!(there, "");
    lead.held.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_let_go_while_its_worker_is_away_stops_there_once_it_is_back() {
    let home = Home::new().await;
    let lead = home.lead().await;
    home.computer.drops();
    home.until(|home| !home.is_connected()).await;
    home.execution
        .settles_folders(std::slice::from_ref(&home.path));
    drop(lead);
    let stopping = "box isn’t connected, so what runs in the task’s folder there stops once it’s back. What wasn’t pushed from there doesn’t come into the task.";
    home.until(|home| home.execution.behind(&home.path).as_deref() == Some(stopping))
        .await;
    home.computer.connects().await;
    home.until(|home| home.computer.runs() == 0).await;
    let stopped = "box wasn’t connected as the task’s folder there was let go, so what wasn’t pushed from there didn’t come into the task.";
    home.until(|home| home.execution.behind(&home.path).as_deref() == Some(stopped))
        .await;
    // The worker lets the settled task's folder go. It is told as it is connected, which it may not be for a moment here: its run's
    // stream ended, and its next isn't open yet.
    home.tasks.owned.lock().unwrap().project_ids = vec![PROJECT.to_owned()];
    home.until(|home| {
        home.execution.settles_folders(&[]);
        !home.there().exists()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worker_told_on_a_stream_that_ends_is_told_again_which_folders_to_keep() {
    let home = Home::new().await;
    drop(home.lead().await);
    assert!(home.there().exists());
    home.tasks.owned.lock().unwrap().project_ids = vec![PROJECT.to_owned()];
    home.computer.cuts_keeping();
    home.execution
        .settles_folders(std::slice::from_ref(&home.path));
    home.until(|home| !home.there().exists()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_moves_off_a_worker_once_what_ran_there_stopped_and_all_was_pushed() {
    let home = Home::new().await;
    let lead = home.lead().await;
    let command = home.runs('1', &format!("{COMMITS}; sleep 60")).await;
    let committed =
        |home: &Home| home.there().join("more.txt").exists() && is_committed(&home.there());
    home.until(committed).await;
    let closed = home
        .execution
        .closes_folder(&home.worker_id, &home.path, false)
        .await
        .unwrap();
    assert_eq!((closed.stopped, closed.again), (2, true));
    drop((lead, command));
    // It isn't let go before its work is here, and nothing more starts there.
    let refused = home
        .execution
        .closes_folder(&home.worker_id, &home.path, false)
        .await
        .unwrap_err();
    assert!(
        refused
            .message
            .starts_with("box hasn’t pushed everything done"),
        "{refused}"
    );
    let refused = home
        .execution
        .starts_lead(&home.opening(), None)
        .await
        .err()
        .unwrap();
    let moving = "This task is moving off box: it carries on where it goes.";
    assert_eq!(refused.message, moving);
    let sent = home
        .execution
        .pushes_from(home.at(), &[home.head()])
        .await
        .unwrap()
        .unwrap();
    assert!(sent.bundle.is_some());
    let closed = home
        .execution
        .closes_folder(&home.worker_id, &home.path, false)
        .await
        .unwrap();
    assert!(!closed.again);
    home.until(|home| home.computer.runs() == 0).await;
    home.execution
        .places(std::slice::from_ref(&home.path), None);
    home.execution.unbars(&home.worker_id, &home.path);
    let refused = home
        .execution
        .starts_lead(&home.opening(), None)
        .await
        .err()
        .unwrap();
    assert_eq!(
        refused.message,
        "This task moved off box: run it again where it is now."
    );
}

fn is_committed(at: &Path) -> bool {
    git(at, &["status", "--porcelain"]).is_empty()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_branch_goes_up_from_its_folder_there_which_opens_for_it() {
    let home = Home::with(Arc::new(|_| {})).await;
    let host = support::folder();
    git(&host, &["init", "--quiet", "--bare"]);
    let push = |url: &str, commit: String| BranchPush {
        url: url.to_owned(),
        header: None,
        commit,
        branch: "task".to_owned(),
        lease: None,
    };
    let here = home
        .execution
        .pushes_branch(home.at(), push("https://host.invalid/a", home.head()))
        .await;
    assert_eq!(here, Ok(false));
    *home.tasks.opening.lock().unwrap() = Some(home.opening());
    let refused = home
        .execution
        .pushes_branch(home.at(), push(host.to_str().unwrap(), home.head()))
        .await;
    let refused = refused.unwrap_err();
    assert_eq!(refused.why, NotPushed::Refused);
    assert_eq!(refused.said, "That isn’t an address a worker pushes to.");
    // Opened for a push alone, nothing of it is the task's only copy: it closes again.
    home.until(|home| home.computer.starts() == 1 && home.computer.runs() == 0)
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reviewer_works_in_a_copy_of_its_own_whose_changes_come_back() {
    let home = Home::new().await;
    let copy = support::folder();
    git(&copy, &["clone", "-q", &home.path, "."]);
    let helper = Helper {
        provider_id: "codex".to_owned(),
        copy: Some(copy.canonicalize().unwrap().to_str().unwrap().to_owned()),
        ..Helper::default()
    };
    let reviewer = home
        .execution
        .starts_reviewer(&home.opening(), helper)
        .await;
    let reviewer = reviewer.unwrap_or_else(|error| panic!("{error}"));
    let there = Path::new(&reviewer.path);
    assert_ne!(there, home.there());
    fs::write(there.join("found.txt"), "found").unwrap();
    (reviewer.checkpoint)().await.unwrap();
    assert_eq!(fs::read_to_string(copy.join("found.txt")).unwrap(), "found");
    fs::remove_file(there.join("found.txt")).unwrap();
    (reviewer.checkpoint)().await.unwrap();
    assert!(!copy.join("found.txt").exists());
    assert!(!home.worktree.join("found.txt").exists());
    reviewer.held.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_nothing_uses_is_opened_again_and_one_reserved_is_held() {
    let home = Home::new().await;
    let folder = id("ws_", '4');
    assert_eq!(home.execution.resume_of(&home.worker_id, &folder), None);
    let reserved = home.execution.reserve(&home.worker_id, &folder);
    assert!(reserved.is_some());
    assert!(home.execution.reserve(&home.worker_id, &folder).is_none());
    assert_eq!(
        home.execution.enrolled().unwrap()[0].folder_id.as_ref(),
        Some(&folder)
    );
    let refused = home.execution.revoke(&home.worker_id).await.unwrap_err();
    assert_eq!(refused, "It runs a task. Remove it once that finishes.");
    drop(reserved);
    assert_eq!(home.execution.enrolled().unwrap()[0].folder_id, None);
    home.ran('1', "true").await;
    assert_eq!(
        home.execution.resume_of(&home.worker_id, &folder),
        Some(Resume::Ready)
    );
    let refused = home
        .execution
        .puts_files(home.at(), vec![("no.txt".to_owned(), "a".into())], false)
        .await;
    assert!(refused.is_err());
    let put = vec![(".althar/canvases/a/index.html".to_owned(), "drawn".into())];
    home.execution
        .puts_files(home.at(), put, false)
        .await
        .unwrap();
    let read = home
        .execution
        .reads_file(home.at(), ".althar/canvases/a/index.html")
        .await
        .unwrap();
    assert_eq!(read.bytes, b"drawn");
    let part = home
        .execution
        .reads_part(home.at(), ".althar/canvases/a/index.html", 1, 3)
        .await;
    let part = part.unwrap().unwrap();
    assert_eq!((part.bytes.as_slice(), part.total), (&b"raw"[..], 5));
    let kept = TaskFolder {
        project_id: PROJECT.to_owned(),
        folder_id: folder,
    };
    assert!(
        home.tasks
            .owned
            .lock()
            .unwrap()
            .folders
            .iter()
            .all(|one| *one != kept)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_canvas_in_a_tasks_one_checkout_goes_there_and_comes_back_though_git_ignores_it() {
    let home = Home::new().await;
    let canvas = |under: &Path, name: &str| under.join(".althar/canvases").join(name);
    let here = Path::new(&home.path);
    fs::create_dir_all(canvas(here, "flow")).unwrap();
    for name in ["flow/flow.md", "flow/chart.md"] {
        fs::write(canvas(here, name), "drawn here").unwrap();
    }
    let lead = home.execution.starts_lead(&home.opening(), None).await;
    let lead = lead.unwrap_or_else(|error| panic!("{error}"));
    let there = home.there();
    fs::write(canvas(&there, "flow/flow.md"), "drawn there").unwrap();
    fs::remove_file(canvas(&there, "flow/chart.md")).unwrap();
    (lead.checkpoint)().await.unwrap();
    let flow = fs::read_to_string(canvas(here, "flow/flow.md")).unwrap();
    assert_eq!(flow, "drawn there");
    assert!(!canvas(here, "flow/chart.md").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repository_sets_canvases_go_there_and_come_back_with_its_lead_and_a_restart() {
    let home = Home::new().await;
    let set = tempfile::tempdir().unwrap();
    let root = set.path().canonicalize().unwrap();
    let mut repositories = Vec::new();
    for (name, digit) in [("api", '4'), ("app", '5')] {
        git(&root, &["clone", "-q", &home.path, name]);
        repositories.push(Assigned {
            folder_id: id("ws_", digit),
            worktree: root.join(name).to_str().unwrap().to_owned(),
            directory: name.to_owned(),
        });
    }
    let drawn = root.join(".althar/canvases/flow");
    fs::create_dir_all(&drawn).unwrap();
    fs::write(drawn.join("index.html"), "drawn here").unwrap();
    let api = repositories[0].worktree.clone();
    let app = repositories[1].worktree.clone();
    let opening = Opening {
        worktree: api.clone(),
        repositories: Some(repositories),
        ..home.opening()
    };
    let lead = home.execution.starts_lead(&opening, None).await;
    let lead = lead.unwrap_or_else(|error| panic!("{error}"));
    let there = home.there();
    assert_eq!(lead.path, there.to_str().unwrap());
    let canvas = there.join(".althar/canvases/flow/index.html");
    assert_eq!(fs::read_to_string(&canvas).unwrap(), "drawn here");
    fs::write(&canvas, "drawn there").unwrap();
    (lead.checkpoint)().await.unwrap();
    assert_eq!(
        fs::read_to_string(drawn.join("index.html")).unwrap(),
        "drawn there"
    );

    // Its worker starts again: each repository's work comes back, and the canvas it changed since.
    fs::write(&canvas, "drawn again").unwrap();
    fs::write(there.join("app/new.txt"), "new").unwrap();
    home.computer.restarts();
    home.until(|home| !home.is_connected()).await;
    home.computer.connects().await;
    home.until(|_| Path::new(&app).join("new.txt").exists())
        .await;
    home.until(|_| fs::read_to_string(drawn.join("index.html")).unwrap() == "drawn again")
        .await;
    home.until(|home| home.execution.behind(&api).is_none())
        .await;
    // How its lead ended isn't known, the worker having lost it: why it went is said.
    let ended = lead.ended.await;
    assert_eq!((ended.code, ended.is_stopped), (None, false));
    let why = ended.reason.unwrap_or_default();
    assert!(why.contains("came back without it after"), "{why}");
}
