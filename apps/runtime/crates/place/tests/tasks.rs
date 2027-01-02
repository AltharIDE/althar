//! Tasks made on real repositories, in the ways only Althar itself asks for one yet: a quick task's, an aside's, one that
//! works Local or toward another branch; and what is there where making one stops halfway. What `CreateTask` answers and
//! writes is held to the TypeScript's by the harness's scenario (packages/runtime-conformance/scenarios/made.ts).
#![cfg(unix)]

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use althar_agents::processes::Processes;
use althar_agents::system::Variables;
use althar_kit::errors::{ChangeRefusedWhy, ErrorCode};
use althar_record::json::Json;
use althar_record::{Cause, Envelope, fields};
use althar_rt_place::projects::new_change::{NewChange, StartedChange};
use althar_rt_place::projects::tasks::{CreatedTask, NewTask, Parts, Shelf, Tasks};
use althar_rt_place::setups::{self, Setups};
use althar_rt_place::worktrees::cut_short::settle_cut_short;
use althar_rt_place::worktrees::room::Room;
use althar_rt_store::ActError;

use common::support::home::{Home, PERSON, PROJECT};
use common::{git as althar, instance};

const AT: &str = "2026-11-02T08:00:00.000Z";

fn asked(cwd: &Path, args: &[&str]) -> String {
    let said = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .envs([
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_AUTHOR_NAME", "Test"),
            ("GIT_AUTHOR_EMAIL", "test@althar.test"),
            ("GIT_COMMITTER_NAME", "Test"),
            ("GIT_COMMITTER_EMAIL", "test@althar.test"),
        ])
        .output()
        .unwrap();
    assert!(said.status.success(), "git {args:?}");
    String::from_utf8_lossy(&said.stdout).trim().to_owned()
}

/// A project whose one repository is `repo`, on `main`, with a branch `next`.
struct Yard {
    home: Home,
    repo: PathBuf,
    trees: PathBuf,
    tasks: Tasks,
}

impl Yard {
    fn new() -> Self {
        let home = Home::of(&Json::Null);
        let root = fs::canonicalize(home.root()).unwrap();
        let (repo, trees) = (root.join("repo"), root.join("trees"));
        fs::create_dir(&repo).unwrap();
        asked(&repo, &["init", "-q", "-b", "main"]);
        fs::write(repo.join("README.md"), "# Ledger\n").unwrap();
        asked(&repo, &["add", "-A"]);
        asked(&repo, &["commit", "-q", "-m", "Start"]);
        asked(&repo, &["branch", "next"]);
        let instance = instance();
        let (device, person) = (&instance.device_id, &instance.person_id);
        let system = &instance.system_id;
        let (binding, location) = (
            "repo_00000000000000000000000000000001",
            "loc_00000000000000000000000000000001",
        );
        let path = repo.to_str().unwrap();
        let seed = format!(
            "INSERT INTO devices (id, name, created_at) VALUES ('{device}', 'Mac', '{AT}');
             INSERT INTO actors (id, kind, display_name, created_at) VALUES ('{person}', 'person', 'You', '{AT}'),
               ('{system}', 'system', 'Althar', '{AT}');
             INSERT INTO projects (id, slug, name, created_by_actor_id, created_at)
               VALUES ('{PROJECT}', 'meridian', 'Meridian', '{person}', '{AT}');
             INSERT INTO repository_bindings (id, project_id, slug, role, display_name, default_base_ref, created_at)
               VALUES ('{binding}', '{PROJECT}', 'repo', 'primary', 'Repo', 'main', '{AT}');
             INSERT INTO repository_locations (id, project_id, binding_id, device_id, kind, path, state, created_at)
               VALUES ('{location}', '{PROJECT}', '{binding}', '{device}', 'existing', '{path}', 'ready', '{AT}');"
        );
        home.beside.execute_batch(&seed).unwrap();
        let setups = Setups::new(setups::Parts {
            ledger: home.ledger.clone(),
            instance: instance.clone(),
            workers: std::sync::Arc::new(althar_rt_workers::enrolled::NoWorkers),
            launch: "rt_1".into(),
            processes: Processes::new(&home.background, Variables::of_this_process()),
            shell: None,
            within: None,
            teardown_within: None,
            background: home.background.clone(),
            scope: home.scope.child(),
        });
        let tasks = Tasks::new(Parts {
            git: althar(),
            ledger: home.ledger.clone(),
            instance,
            worktree_root: trees.clone().into(),
            room: Room::default(),
            setups,
        });
        Self {
            home,
            repo,
            trees,
            tasks,
        }
    }

    async fn make(
        &self,
        command: u8,
        with: impl FnOnce(&mut NewTask),
    ) -> Result<CreatedTask, ActError> {
        let command = format!("cmd_{command:032}");
        let envelope = Envelope {
            command_id: command.clone(),
            command_type: "task.create",
            actor_id: PERSON.to_owned(),
            on_behalf_of: None,
            device_id: instance().device_id,
            aggregate_id: None,
            payload: fields! { "title" => "Pay" },
        };
        let cause = Cause {
            actor_id: PERSON.to_owned(),
            command_id: Some(command),
        };
        let mut task = NewTask::called(envelope, PROJECT, "Pay");
        with(&mut task);
        let made = self.tasks.create(Some(&cause), task).await;
        self.home.background.settled().await;
        made
    }

    /// Another change of a task's, or why there is none.
    async fn starts(
        &self,
        task: &CreatedTask,
        name: &str,
        with: impl FnOnce(&mut NewChange),
    ) -> Result<StartedChange, Box<ErrorCode>> {
        let mut change = NewChange {
            task_id: task.task_id.clone(),
            name: name.to_owned(),
            actor_id: PERSON.to_owned(),
            ..NewChange::default()
        };
        with(&mut change);
        let started = self.tasks.start_change(change).await;
        self.home.background.settled().await;
        started.map_err(|error| match error {
            ActError::Refused(code) => code,
            other => panic!("{other:?}"),
        })
    }

    /// Its folder as the record has it: its state, its kind, its base, its branch, and whether that is made.
    fn folder(&self, task: &str) -> String {
        let read = format!(
            "SELECT state, kind, base_ref, branch, branched_at IS NOT NULL FROM folders WHERE task_id = '{task}'"
        );
        self.home.read(&read).text()
    }

    fn branches(&self) -> String {
        asked(&self.repo, &["branch", "--format", "%(refname:short)"]).replace('\n', " ")
    }
}

#[tokio::test]
async fn a_quick_tasks_folder_is_on_no_branch_until_it_changes_something() {
    let yard = Yard::new();
    let made = yard.make(1, |task| task.plain = true).await.unwrap();
    let at = Path::new(&made.worktree);
    assert_eq!(asked(at, &["branch", "--show-current"]), "");
    assert_eq!(yard.branches(), "main next");
    let kept = yard.folder(&made.task_id);
    assert_eq!(kept, r#"[["ready",null,"main","althar/pay",0]]"#);
}

#[tokio::test]
async fn one_that_works_local_touches_nothing_until_it_starts() {
    let yard = Yard::new();
    let made = yard.make(1, |task| task.local = true).await.unwrap();
    assert_eq!(Path::new(&made.worktree), yard.repo);
    assert_eq!(asked(&yard.repo, &["branch", "--show-current"]), "main");
    assert_eq!(yard.branches(), "main next");
    assert!(!yard.trees.exists());
    let kept = yard.folder(&made.task_id);
    assert_eq!(kept, r#"[["preparing","checkout","main","althar/pay",1]]"#);
}

#[tokio::test]
async fn one_toward_another_branch_starts_there_and_is_not_made_where_there_is_none() {
    let yard = Yard::new();
    asked(&yard.repo, &["switch", "-q", "next"]);
    asked(&yard.repo, &["commit", "-q", "--allow-empty", "-m", "Next"]);
    let next = asked(&yard.repo, &["rev-parse", "next"]);
    asked(&yard.repo, &["switch", "-q", "main"]);
    let toward = |branch: &str| {
        let branch = branch.to_owned();
        move |task: &mut NewTask| task.toward = Some(Some(branch))
    };
    let refused = yard.make(1, toward("nowhere")).await.unwrap_err();
    assert!(
        matches!(&refused, ActError::Refused(code) if matches!(**code, ErrorCode::BranchNotFound { .. })),
        "{refused:?}"
    );
    assert_eq!(yard.home.read("SELECT count(*) FROM tasks").text(), "[[0]]");
    let made = yard.make(2, toward("next")).await.unwrap();
    assert_eq!(
        asked(Path::new(&made.worktree), &["rev-parse", "HEAD"]),
        next
    );
    let kept = yard.folder(&made.task_id);
    assert_eq!(kept, r#"[["ready",null,"next","althar/pay",1]]"#);
}

#[tokio::test]
async fn another_change_stacks_on_one_waits_for_one_or_goes_toward_a_branch_of_its_own() {
    let yard = Yard::new();
    let task = yard.make(1, |_| {}).await.unwrap();
    let first = Path::new(&task.worktree);
    asked(first, &["commit", "-q", "--allow-empty", "-m", "Pay"]);
    let some = |words: &str| Some(words.to_owned());
    let on = yard.starts(&task, " Docs ", |change| change.on = some("ALTHAR/pay"));
    // Only its name is found however it is written.
    let below = on.await.unwrap_err();
    let ErrorCode::ChangeRefused { why, name, .. } = *below else {
        panic!("{below:?}");
    };
    assert_eq!(why, ChangeRefusedWhy::NothingBelow);
    assert_eq!(name, some("ALTHAR/pay"));

    let on = yard.starts(&task, " Docs ", |change| change.on = some("althar/pay"));
    let docs = on.await.unwrap();
    assert_eq!(docs.name, "Docs");
    assert_eq!(docs.toward, "althar/pay");
    assert_eq!(docs.on, some("althar/pay"));
    assert!(docs.elsewhere);
    let at = Path::new(&docs.path);
    assert_eq!(at.parent(), first.parent());
    assert_eq!(at.file_name().unwrap(), "repo-docs");
    let head = |at: &Path| asked(at, &["rev-parse", "HEAD"]);
    assert_eq!(head(at), head(first));

    let waits = yard.starts(&task, "Sizes", |change| change.waits_for = some("docs"));
    let sizes = waits.await.unwrap();
    // Toward what the one it waits for goes into, without its code.
    assert_eq!((sizes.toward.as_str(), &sizes.on), ("althar/pay", &None));
    let next = yard.starts(&task, "Next", |change| change.toward = some("next"));
    let next = next.await.unwrap();
    assert_eq!((next.toward.as_str(), next.elsewhere), ("next", true));
    let plain = yard.starts(&task, "Plain", |_| {}).await.unwrap();
    assert_eq!((plain.toward.as_str(), plain.elsewhere), ("main", false));
    let kept = "SELECT name, toward, base_ref, branch, waits_for IS NOT NULL FROM folders WHERE name IS NOT NULL ORDER BY rowid";
    assert_eq!(
        yard.home.read(kept).text(),
        r#"[["Docs","althar/pay","althar/pay","althar/docs",0],["Sizes","althar/pay","althar/pay","althar/sizes",1],["Next","next","next","althar/next",0],["Plain",null,"main","althar/plain",0]]"#
    );
}

#[tokio::test]
async fn another_change_is_refused_before_anything_is_made() {
    let yard = Yard::new();
    let task = yard.make(1, |_| {}).await.unwrap();
    yard.starts(&task, "Docs", |_| {}).await.unwrap();
    let before = yard.branches();
    let why = async |name: &str, with: fn(&mut NewChange)| match *yard
        .starts(&task, name, with)
        .await
        .unwrap_err()
    {
        ErrorCode::ChangeRefused { why, .. } => why,
        other => panic!("{other:?}"),
    };
    assert_eq!(why(" ", |_| {}).await, ChangeRefusedWhy::Unnamed);
    assert_eq!(why("DOCS", |_| {}).await, ChangeRefusedWhy::NameTaken);
    let elsewhere = |change: &mut NewChange| change.repository = Some("Web".into());
    assert_eq!(
        why("Sizes", elsewhere).await,
        ChangeRefusedWhy::NoRepository
    );
    let waits = |change: &mut NewChange| change.waits_for = Some("Web".into());
    assert_eq!(why("Sizes", waits).await, ChangeRefusedWhy::NothingWaited);
    let both = |change: &mut NewChange| {
        change.on = Some("Docs".into());
        change.waits_for = Some("Docs".into());
    };
    assert_eq!(why("Sizes", both).await, ChangeRefusedWhy::StacksAndWaits);
    let taken = |change: &mut NewChange| change.branch = Some("althar/docs".into());
    assert_eq!(why("Sizes", taken).await, ChangeRefusedWhy::BranchTaken);
    let nowhere = |change: &mut NewChange| change.toward = Some("nowhere".into());
    let refused = yard.starts(&task, "Sizes", nowhere).await.unwrap_err();
    assert!(
        matches!(*refused, ErrorCode::BranchNotFound { .. }),
        "{refused:?}"
    );
    assert_eq!(yard.branches(), before);
}

/// The project's own Work toward is where a task that says nothing starts, and one said to work toward the default isn't.
#[tokio::test]
async fn one_that_says_nothing_works_toward_what_its_project_does() {
    let yard = Yard::new();
    asked(&yard.repo, &["switch", "-q", "next"]);
    asked(&yard.repo, &["commit", "-q", "--allow-empty", "-m", "Next"]);
    asked(&yard.repo, &["switch", "-q", "main"]);
    let tip = |branch: &str| asked(&yard.repo, &["rev-parse", branch]);
    let set = "UPDATE repository_bindings SET work_toward = 'next'";
    yard.home.beside.execute_batch(set).unwrap();
    let toward = |task: &CreatedTask| {
        let read = "SELECT base_ref, toward, base_commit FROM folders WHERE task_id";
        let kept = yard.home.read(&format!("{read} = '{}'", task.task_id));
        (
            kept.text(),
            asked(Path::new(&task.worktree), &["rev-parse", "HEAD"]),
        )
    };
    let next = tip("next");
    let made = yard.make(1, |_| {}).await.unwrap();
    assert_eq!(
        toward(&made),
        (format!(r#"[["next","next","{next}"]]"#), next)
    );
    let main = tip("main");
    let made = yard.make(2, |task| task.toward = Some(None)).await.unwrap();
    assert_eq!(
        toward(&made),
        (format!(r#"[["main",null,"{main}"]]"#), main)
    );
}

/// What must hold of one as it is made is asked in the transaction that makes it: of several made side by side, no more than
/// may be, and of the others nothing, not even that they were asked for.
#[tokio::test]
async fn no_more_are_made_side_by_side_than_may_be() {
    let yard = Yard::new();
    let make = |command: u8| {
        let envelope = Envelope {
            command_id: format!("cmd_{command:032}"),
            command_type: "task.create",
            actor_id: PERSON.to_owned(),
            on_behalf_of: None,
            device_id: instance().device_id,
            aggregate_id: None,
            payload: fields! { "title" => "Pay" },
        };
        let task = NewTask::called(envelope, PROJECT, "Pay");
        yard.tasks.create_also(None, task, |writing, made| {
            let count = "SELECT count(*) FROM tasks WHERE id <> ?1";
            let before: i64 = writing.read(|connection| {
                connection
                    .query_row(count, [&made.task_id], |row| row.get(0))
                    .map_err(ActError::from)
            })?;
            match before < 2 {
                true => Ok(()),
                false => Err(ActError::not_found("place", "for it")),
            }
        })
    };
    let made = futures_util::future::join_all([1, 2, 3, 4, 5].map(make)).await;
    yard.home.background.settled().await;
    assert_eq!(made.iter().filter(|made| made.is_ok()).count(), 2);
    let kept = "SELECT (SELECT count(*) FROM tasks), (SELECT count(*) FROM threads), (SELECT count(*) FROM command_receipts)";
    assert_eq!(yard.home.read(kept).text(), "[[2,2,2]]");
}

#[tokio::test]
async fn an_aside_is_on_no_board_from_the_start() {
    let yard = Yard::new();
    let made = yard.make(1, |task| {
        task.shelf = Shelf::Scratch;
        task.draft = true;
        task.plain = true;
    });
    let made = made.await.unwrap();
    let kept = "SELECT shelf, state, artifact_chat, (SELECT count(*) FROM thread_items) FROM tasks";
    assert_eq!(yard.home.read(kept).text(), r#"[["scratch","draft",0,0]]"#);
    assert!(Path::new(&made.worktree).join("README.md").exists());
    // Never set up: it is a copy to read.
    let setup = yard.home.read("SELECT setup IS NULL FROM folders").text();
    assert_eq!(setup, "[[1]]");
}

/// What a launch that ended left being made is settled as the next starts: ready where git had finished with it, failed
/// where it hadn't, and a Local task's checkout waiting to be taken left to wait.
#[tokio::test]
async fn a_folder_left_being_made_is_ready_only_where_git_had_finished_it() {
    let yard = Yard::new();
    let (whole, plain) = (
        yard.make(1, |_| {}).await.unwrap(),
        yard.make(2, |task| task.plain = true).await.unwrap(),
    );
    let (gone, elsewhere) = (
        yard.make(3, |_| {}).await.unwrap(),
        yard.make(4, |_| {}).await.unwrap(),
    );
    let local = yard.make(5, |task| task.local = true).await.unwrap();
    let back = "UPDATE folders SET state = 'preparing', base_commit = NULL";
    yard.home.beside.execute_batch(back).unwrap();
    fs::remove_dir_all(&gone.worktree).unwrap();
    let at = Path::new(&elsewhere.worktree);
    asked(at, &["switch", "-q", "-c", "mine"]);
    write_new(&Path::new(&whole.worktree).join("work.md"));
    settle_cut_short(&althar(), &yard.home.ledger, &instance())
        .await
        .unwrap();
    let head = asked(&yard.repo, &["rev-parse", "main"]);
    let of = |task: &CreatedTask| {
        let read = "SELECT state, base_commit FROM folders WHERE task_id";
        yard.home
            .read(&format!("{read} = '{}'", task.task_id))
            .text()
    };
    assert_eq!(of(&whole), format!(r#"[["ready","{head}"]]"#));
    assert_eq!(of(&plain), format!(r#"[["ready","{head}"]]"#));
    assert_eq!(of(&gone), r#"[["failed",null]]"#);
    assert_eq!(of(&elsewhere), r#"[["failed",null]]"#);
    assert_eq!(of(&local), r#"[["preparing",null]]"#);
    // Nothing on the disk is touched.
    assert!(Path::new(&whole.worktree).join("work.md").exists());
    assert_eq!(asked(at, &["branch", "--show-current"]), "mine");
    let said = "SELECT type, payload, count(*) FROM record_events WHERE payload LIKE '%restarted%' GROUP BY type";
    assert_eq!(
        yard.home.read(said).text(),
        r#"[["folder.failed","{\"reason\":\"runtime_restarted\"}",2],["folder.ready","{\"reason\":\"runtime_restarted\"}",2]]"#
    );
}

fn write_new(at: &Path) {
    fs::write(at, "work\n").unwrap();
}

/// The task is there all the same, its folder said failed, and the same command asked again makes it.
#[tokio::test]
async fn a_folder_that_could_not_be_made_is_said_failed_and_made_when_asked_again() {
    let yard = Yard::new();
    let away = yard.repo.with_file_name("away");
    fs::rename(&yard.repo, &away).unwrap();
    yard.make(1, |_| {}).await.unwrap_err();
    let task = yard.home.read("SELECT id FROM tasks").text();
    let task = task.trim_matches(['[', ']', '"']).to_owned();
    assert!(yard.folder(&task).starts_with(r#"[["failed""#));
    fs::rename(&away, &yard.repo).unwrap();
    let made = yard.make(1, |_| {}).await.unwrap();
    assert_eq!(made.task_id, task);
    assert!(yard.folder(&task).starts_with(r#"[["ready""#));
    assert!(Path::new(&made.worktree).join("README.md").exists());
}

/// A task discarded, its folder cleaned up since: the command that made it, asked again, makes it no other.
#[tokio::test]
async fn one_that_is_over_gets_no_folder_when_asked_for_again() {
    let yard = Yard::new();
    let made = yard.make(1, |_| {}).await.unwrap();
    fs::remove_dir_all(&made.worktree).unwrap();
    let over = "UPDATE folders SET state = 'cleaned'; UPDATE tasks SET state = 'abandoned'";
    yard.home.beside.execute_batch(over).unwrap();
    let again = yard.make(1, |_| {}).await.unwrap();
    assert_eq!(again.task_id, made.task_id);
    assert!(yard.folder(&made.task_id).starts_with(r#"[["cleaned""#));
    assert!(!Path::new(&made.worktree).exists());
}

/// Althar stopped once git had made the worktree, before the record said so: what was made stays where it is, and the task
/// has a folder with nothing of another's in it.
#[tokio::test]
async fn a_task_cut_short_between_the_disk_and_the_record_goes_on_and_loses_nothing() {
    let yard = Yard::new();
    let made = yard.make(1, |_| {}).await.unwrap();
    let first = PathBuf::from(&made.worktree);
    fs::write(first.join("work.md"), "work\n").unwrap();
    let back = "UPDATE folders SET state = 'preparing', base_commit = NULL";
    yard.home.beside.execute_batch(back).unwrap();
    let again = yard.make(1, |_| {}).await.unwrap();
    assert_eq!(again.task_id, made.task_id);
    assert_eq!(fs::read_to_string(first.join("work.md")).unwrap(), "work\n");
    let at = Path::new(&again.worktree);
    assert_eq!(asked(at, &["branch", "--show-current"]), again.branch);
    assert!(yard.folder(&made.task_id).starts_with(r#"[["ready""#));
    // Asked a third time, it is as it stands.
    let third = yard.make(1, |_| {}).await.unwrap();
    assert_eq!(
        (third.worktree, third.branch),
        (again.worktree, again.branch)
    );
}
