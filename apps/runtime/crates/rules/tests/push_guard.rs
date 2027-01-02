//! A lead's git stops what can't be undone from its task (ADR-071), wherever it comes from: a plain command, a loop, a
//! script. Real git, in a repository with a remote of its own on this computer, as
//! packages/runtime/tests/policy/rules/pushGuard.test.ts has it.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;

use althar_rules::git_runs::{GitRun, Push, git_runs_of};
use althar_rules::push_guard::{Git, Guard, Guarding, guard_env, holds_on, pass_lines};
use althar_rules::repository_guard::{paths_args, paths_in, stop_args};
use althar_rules::system::{Machine, Platform};
use serde_json::json;
use tempfile::TempDir;

const SESSION: &str = "sess_guarded";

/// Real git, as the crate that runs it will ask.
struct RealGit;

impl Git for RealGit {
    fn says(&self, repository: &str, args: &[&str]) -> Option<String> {
        let done = Command::new("git")
            .arg("-C")
            .arg(repository)
            .args(args)
            .output()
            .ok()?;
        let said = String::from_utf8_lossy(&done.stdout).trim().to_owned();
        done.status.success().then_some(said)
    }
}

fn text(path: &Path) -> &str {
    path.to_str().expect("the tests' folders are UTF-8")
}

/// A command as the test sets things up, with no guard.
fn plain(cwd: &Path, args: &[&str]) -> String {
    let done = Command::new("git")
        .args(["-c", "user.name=Try", "-c", "user.email=try@althar.test"])
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("git runs");
    assert!(
        done.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&done.stderr)
    );
    String::from_utf8_lossy(&done.stdout).trim().to_owned()
}

/// A repository on the task's branch, pushed, with the default branch and another branch on its remote, and a branch of
/// work that is nowhere else (`feature/unmerged`).
struct Repository {
    _folder: TempDir,
    home: PathBuf,
    work: PathBuf,
}

fn repository() -> Repository {
    let folder = tempfile::tempdir().expect("a folder");
    let home = folder.path().canonicalize().expect("it is there");
    let (remote, work) = (home.join("remote.git"), home.join("work"));
    plain(
        &home,
        &["init", "-q", "--bare", "-b", "main", text(&remote)],
    );
    plain(&home, &["init", "-q", "-b", "main", text(&work)]);
    std::fs::write(work.join("README.md"), "# Meridian\n").expect("a file");
    for args in [
        &["add", "."][..],
        &["commit", "-q", "-m", "Start"],
        &["remote", "add", "origin", text(&remote)],
        &["push", "-q", "origin", "main"],
        &["branch", "feature/other"],
        &["push", "-q", "origin", "feature/other"],
        &["switch", "-qc", "feature/unmerged"],
        &["commit", "-q", "--allow-empty", "-m", "Only here"],
        &["switch", "-q", "main"],
        &["switch", "-qc", "althar/retry"],
        &["commit", "-q", "--allow-empty", "-m", "Retry"],
        &["push", "-q", "origin", "althar/retry"],
    ] {
        plain(&work, args);
    }
    Repository {
        _folder: folder,
        home,
        work,
    }
}

/// A guard of a test's own, and what a lead's commands run with.
struct Lead {
    _folder: TempDir,
    guard: Guard,
    env: Vec<(String, String)>,
}

fn lead(repositories: &[&Path]) -> Lead {
    let folder = tempfile::tempdir().expect("a folder");
    let guard = Guard::make(&folder.path().canonicalize().expect("it is there")).expect("a guard");
    let repositories: Vec<String> = repositories.iter().map(|at| text(at).to_owned()).collect();
    let guarding = Guarding {
        session: SESSION,
        task_branch: Some("althar/retry"),
        default_branches: &["main".to_owned()],
        repositories: &repositories,
        ..Guarding::default()
    };
    let env = guard_env(&guarding, &guard, &RealGit, &Machine::local());
    Lead {
        _folder: folder,
        guard,
        env,
    }
}

/// How a command ended and what it said.
struct Done {
    ok: bool,
    said: String,
}

impl Lead {
    /// A command as a lead's shell runs it, with the guard in its environment.
    fn run(&self, cwd: &Path, program: &str, args: &[&str]) -> Done {
        let done = Command::new(program)
            .args(args)
            .current_dir(cwd)
            // A test's repositories are its own, not a live task's inherited guard scope.
            .envs([
                ("ALTHAR_GUARD_REPOSITORIES", ""),
                ("ALTHAR_GUARD_REMOTES", ""),
            ])
            .envs(self.env.iter().map(|(name, value)| (name, value)))
            .envs([
                ("GIT_AUTHOR_NAME", "Try"),
                ("GIT_AUTHOR_EMAIL", "try@althar.test"),
            ])
            .envs([
                ("GIT_COMMITTER_NAME", "Try"),
                ("GIT_COMMITTER_EMAIL", "try@althar.test"),
            ])
            .output()
            .expect("it runs");
        let said = [done.stdout, done.stderr].concat();
        Done {
            ok: done.status.success(),
            said: String::from_utf8_lossy(&said).into_owned(),
        }
    }

    fn git(&self, cwd: &Path, args: &[&str]) -> Done {
        self.run(cwd, "git", args)
    }

    fn goes(&self, cwd: &Path, args: &[&str]) {
        let done = self.git(cwd, args);
        assert!(done.ok, "git {args:?}: {}", done.said);
    }

    fn stops(&self, cwd: &Path, args: &[&str], saying: &str) {
        let done = self.git(cwd, args);
        assert!(!done.ok, "git {args:?} went");
        assert!(done.said.contains(saying), "git {args:?}: {}", done.said);
    }

    /// The person allows a line, read from a worktree.
    fn allows(&self, line: &str, worktree: &Path) {
        let runs = runs_of(line, worktree);
        let passed = self.guard.pass(SESSION, &runs, &RealGit, &Machine::local());
        passed.expect("the pass is written");
    }
}

fn runs_of(line: &str, worktree: &Path) -> Vec<GitRun> {
    let context =
        json!({"worktree": text(worktree), "defaultBranch": "main", "taskBranch": "althar/retry"});
    let context = serde_json::from_value(context).expect("a context");
    git_runs_of(line, &context, &Machine::local())
}

const MAIN: &str = "a push to main, the default branch";
const TO_MAIN: [&str; 5] = ["push", "-q", "origin", "althar/retry:main", "--no-progress"];

#[test]
fn pushes_the_tasks_branch_and_commits_with_the_repositorys_own_hooks() {
    use std::os::unix::fs::PermissionsExt;
    let Repository { work, _folder, .. } = repository();
    let lead = lead(&[]);
    let hook = work.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(work.join(".git/hooks")).expect("a folder");
    std::fs::write(&hook, "#!/bin/sh\necho own pre-commit ran\n").expect("a hook");
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).expect("it runs");
    let committed = lead.git(&work, &["commit", "--allow-empty", "-m", "More"]);
    assert!(
        committed.ok && committed.said.contains("own pre-commit ran"),
        "{}",
        committed.said
    );
    lead.goes(&work, &["push", "-q", "origin", "althar/retry"]);
    // Tags go as before.
    lead.goes(&work, &["tag", "v1"]);
    lead.goes(&work, &["push", "-q", "origin", "v1"]);
}

#[test]
fn stops_a_push_to_the_default_branch_a_force_push_and_deleting_anothers_branch() {
    let Repository { work, _folder, .. } = repository();
    let lead = lead(&[]);
    for args in [
        &["push", "origin", "althar/retry:main"][..],
        &["push", "origin", "--delete", "feature/other"],
    ] {
        lead.stops(&work, args, "Althar stopped this:");
        lead.stops(&work, args, "outside your sandbox: Althar asks the person");
    }
    lead.goes(
        &work,
        &[
            "commit",
            "-q",
            "--amend",
            "--allow-empty",
            "-m",
            "Retry, again",
        ],
    );
    let forced = ["push", "--force", "origin", "althar/retry"];
    lead.stops(
        &work,
        &forced,
        "a force push to althar/retry can't be undone",
    );
    // Here too: deleting another branch, or moving it so it loses commits.
    let deleted = ["branch", "-D", "feature/unmerged"];
    lead.stops(
        &work,
        &deleted,
        "deleting the branch feature/unmerged can't be undone",
    );
    let listed = lead.git(&work, &["branch", "--list", "feature/unmerged"]);
    assert!(listed.said.contains("feature/unmerged"));
    let moved = ["branch", "-f", "feature/unmerged", "main"];
    lead.stops(
        &work,
        &moved,
        "moving feature/unmerged so it loses commits can't be undone",
    );
}

#[test]
fn stops_them_from_a_script_or_a_loop_as_from_a_plain_command() {
    let Repository {
        home,
        work,
        _folder,
    } = repository();
    let lead = lead(&[]);
    let script = home.join("ship.sh");
    std::fs::write(&script, "git push origin althar/retry:main\n").expect("a script");
    let ran = lead.run(&work, "sh", &[text(&script)]);
    assert!(!ran.ok && ran.said.contains(MAIN), "{}", ran.said);
    let line = "for b in main; do git push origin \"althar/retry:$b\" || exit 1; done";
    let looped = lead.run(&work, "sh", &["-c", line]);
    assert!(
        !looped.ok && looped.said.contains("Althar stopped this:"),
        "{}",
        looped.said
    );
}

#[test]
fn names_the_kind_it_stopped_on_a_line_of_its_own() {
    let Repository { work, _folder, .. } = repository();
    let lead = lead(&[]);
    let default_branch = "(stopped by Althar: default-branch)";
    let delete_branch = "(stopped by Althar: delete-branch)";
    lead.stops(
        &work,
        &["push", "origin", "althar/retry:main"],
        default_branch,
    );
    lead.stops(
        &work,
        &["push", "origin", "--delete", "feature/other"],
        delete_branch,
    );
    lead.stops(&work, &["branch", "-D", "feature/unmerged"], delete_branch);
    let pushed = lead.git(&work, &["push", "origin", "althar/retry"]);
    assert!(
        !pushed.said.contains("stopped by Althar"),
        "{}",
        pushed.said
    );
}

#[test]
fn lets_a_branch_go_whose_commits_are_on_another() {
    let Repository { work, _folder, .. } = repository();
    let lead = lead(&[]);
    // feature/other's commit is on main and on the remote's feature/other: nothing is lost here.
    lead.goes(&work, &["branch", "-d", "feature/other"]);
    assert_eq!(
        lead.git(&work, &["branch", "--list", "feature/other"])
            .said
            .trim(),
        ""
    );
    // Nor moving a branch back to where its commits are kept: feature/unmerged's own commit is first kept on a tag.
    lead.goes(&work, &["tag", "kept", "feature/unmerged"]);
    lead.goes(&work, &["branch", "-f", "feature/unmerged", "main"]);
}

#[test]
fn leaves_a_repository_that_isnt_the_tasks_alone() {
    let (task, scratch) = (repository(), repository());
    let lead = lead(&[&task.work]);
    lead.goes(
        &scratch.work,
        &["push", "-q", "origin", "althar/retry:main"],
    );
    lead.goes(&scratch.work, &["branch", "-D", "feature/unmerged"]);
    // The task's own, from any worktree of it, is guarded as before.
    let worktree = task.home.join("second");
    lead.goes(
        &task.work,
        &["worktree", "add", "-q", "--detach", text(&worktree)],
    );
    for cwd in [&task.work, &worktree] {
        lead.stops(cwd, &["push", "origin", "althar/retry:main"], MAIN);
    }
    // A scratch repository pushing to one of the task's remotes is stopped, as the task's own would be.
    let remote = task.home.join("remote.git");
    lead.goes(&scratch.work, &["remote", "add", "task", text(&remote)]);
    lead.stops(&scratch.work, &["push", "task", "althar/retry:main"], MAIN);
}

#[test]
fn lets_through_the_one_git_the_person_allowed_once() {
    let Repository { work, _folder, .. } = repository();
    let lead = lead(&[]);
    let allowed = TO_MAIN.join(" ");
    lead.allows(&format!("git {allowed} 2>&1"), &work);
    // Another irreversible git, in a script or plainly, gets nothing from it.
    let other = lead.run(
        &work,
        "sh",
        &["-c", "git push origin --delete feature/other; exit $?"],
    );
    assert!(
        !other.ok && other.said.contains("deleting feature/other on origin"),
        "{}",
        other.said
    );
    assert!(!lead.git(&work, &["branch", "-D", "feature/unmerged"]).ok);
    // What was allowed goes, once.
    lead.goes(&work, &TO_MAIN);
    lead.goes(&work, &["commit", "-q", "--allow-empty", "-m", "Again"]);
    lead.stops(&work, &TO_MAIN, MAIN);
}

#[test]
fn lets_it_through_only_in_its_repository_and_to_where_its_remote_pointed_then() {
    let (one, two) = (repository(), repository());
    let lead = lead(&[]);
    let allowed = format!("git {}", TO_MAIN.join(" "));
    lead.allows(&allowed, &one.work);
    // The same words in another repository of the task get nothing from it, and leave it unspent.
    lead.stops(&two.work, &TO_MAIN, MAIN);
    lead.goes(&one.work, &TO_MAIN);
    // A remote pointed elsewhere after the person allowed it is another crossing.
    lead.allows(&allowed, &one.work);
    let elsewhere = two.home.join("remote.git");
    lead.goes(
        &one.work,
        &["remote", "set-url", "origin", text(&elsewhere)],
    );
    lead.goes(&one.work, &["commit", "-q", "--allow-empty", "-m", "Again"]);
    assert!(
        !lead.git(&one.work, &TO_MAIN).ok,
        "the push to a remote pointed elsewhere"
    );
    // A line that goes into the other repository first is allowed there, and only there.
    lead.allows(&format!("cd '{}' && {allowed}", text(&two.work)), &one.work);
    assert!(!lead.git(&one.work, &TO_MAIN).ok, "where it didn't go");
    lead.goes(&two.work, &TO_MAIN);
}

fn push(folder: &Path, remote: Option<&str>) -> GitRun {
    GitRun {
        words: "git push".to_owned(),
        folder: Some(text(folder).to_owned()),
        push: Some(Push {
            remote: remote.map(str::to_owned),
        }),
    }
}

#[test]
fn a_pass_names_where_a_push_goes() {
    let folder = tempfile::tempdir().expect("a folder");
    let work = folder.path().canonicalize().expect("it is there");
    plain(&work, &["init", "-q", "-b", "main"]);
    plain(
        &work,
        &["remote", "add", "origin", "https://example.test/a.git"],
    );
    plain(
        &work,
        &["remote", "add", "fork", "https://example.test/fork.git"],
    );
    let passed = |run: GitRun| pass_lines(&[run], &RealGit, &Machine::local());
    let line = |url: &str, words: &str| format!("{}\t{url}\t{words}\n", text(&work));
    assert_eq!(
        passed(push(&work, None)),
        line("https://example.test/a.git", "git push")
    );
    assert_eq!(
        passed(push(&work, Some("fork"))),
        line("https://example.test/fork.git", "git push")
    );
    // A remote it doesn't have is passed as it is named: a URL or a path.
    assert_eq!(
        passed(push(&work, Some("/srv/bare.git"))),
        line("/srv/bare.git", "git push")
    );
    plain(&work, &["config", "remote.pushDefault", "fork"]);
    assert_eq!(
        passed(push(&work, None)),
        line("https://example.test/fork.git", "git push")
    );
    // The branch's own push remote comes first.
    plain(&work, &["config", "branch.main.pushRemote", "origin"]);
    assert_eq!(
        passed(push(&work, None)),
        line("https://example.test/a.git", "git push")
    );
    // Not a push: its repository alone.
    let reset = GitRun {
        words: "git reset --hard".to_owned(),
        push: None,
        ..push(&work, None)
    };
    assert_eq!(passed(reset), line("", "git reset --hard"));
}

#[test]
fn a_pass_is_none_for_a_git_whose_repository_althar_cant_tell() {
    let nowhere = tempfile::tempdir().expect("a folder");
    let at = tempfile::tempdir().expect("a folder");
    let guard = Guard::make(at.path()).expect("a guard");
    let unknown = GitRun {
        folder: None,
        ..push(nowhere.path(), Some("origin"))
    };
    for run in [unknown, push(nowhere.path(), None)] {
        let passed = guard.pass("s6", &[run], &RealGit, &Machine::local());
        passed.expect("nothing to write");
        assert!(!guard.pass_of("s6").exists());
    }
}

#[test]
fn a_sessions_pass_is_a_file_of_its_own() {
    let guard = Guard {
        hooks: PathBuf::from("/guard/hooks"),
        passes: PathBuf::from("/guard/passes"),
    };
    assert_eq!(
        guard.pass_of("sess_a-1"),
        Path::new("/guard/passes/sess_a-1")
    );
    assert_eq!(
        guard.pass_of("../é😀/x"),
        Path::new("/guard/passes/_______x")
    );
    assert!(holds_on(Platform::MacOs) && holds_on(Platform::Linux) && !holds_on(Platform::Windows));
}

#[test]
fn an_environment_says_what_the_guard_reads() {
    let Repository {
        work,
        home,
        _folder,
    } = repository();
    let at = tempfile::tempdir().expect("a folder");
    let guard = Guard::make(at.path()).expect("a guard");
    let names = |list: &[&str]| list.iter().map(|&name| name.to_owned()).collect::<Vec<_>>();
    let guarding = Guarding {
        session: "s 1",
        task_branch: None,
        default_branches: &names(&["main", "trunk", "main"]),
        towards: &names(&["release", "release"]),
        repositories: &names(&[text(&work), text(&work), "/nowhere"]),
        settings: 2,
    };
    let env = guard_env(&guarding, &guard, &RealGit, &Machine::local());
    let expected = [
        ("GIT_CONFIG_COUNT", "3".to_owned()),
        ("GIT_CONFIG_KEY_2", "core.hooksPath".to_owned()),
        ("GIT_CONFIG_VALUE_2", text(&guard.hooks).to_owned()),
        ("ALTHAR_TASK_BRANCH", String::new()),
        ("ALTHAR_DEFAULT_BRANCHES", "main trunk".to_owned()),
        ("ALTHAR_TOWARD_BRANCHES", "release".to_owned()),
        (
            "ALTHAR_GUARD_PASS",
            text(&guard.passes.join("s_1")).to_owned(),
        ),
        (
            "ALTHAR_GUARD_REPOSITORIES",
            text(&work.join(".git")).to_owned(),
        ),
        (
            "ALTHAR_GUARD_REMOTES",
            text(&home.join("remote.git")).to_owned(),
        ),
    ];
    assert_eq!(env, expected.map(|(name, value)| (name.to_owned(), value)));
}

/// The paths a push would send, asked of real git as its caller will ask it.
fn paths_pushed(root: &Path, base: Option<&str>, head: &str, branch: Option<&str>) -> Vec<String> {
    let ran = |args: &[String]| {
        let done = Command::new("git").args(args).current_dir(root).output();
        done.expect("git runs")
    };
    let stops: Vec<String> = [base, branch]
        .into_iter()
        .flatten()
        .filter_map(|candidate| {
            let found = ran(&stop_args(candidate));
            let commit = String::from_utf8_lossy(&found.stdout).trim().to_owned();
            (found.status.success() && !commit.is_empty()).then_some(commit)
        })
        .collect();
    let listed = ran(&paths_args(head, &stops));
    assert!(
        listed.status.success(),
        "{}",
        String::from_utf8_lossy(&listed.stderr)
    );
    let mut paths = paths_in(&String::from_utf8_lossy(&listed.stdout));
    paths.sort_unstable();
    paths
}

/// packages/runtime/tests/policy/rules/repositoryGuard.test.ts, its cases of what a push would send.
fn started() -> (TempDir, PathBuf) {
    let folder = tempfile::tempdir().expect("a folder");
    let root = folder.path().canonicalize().expect("it is there");
    plain(&root, &["init", "-q", "-b", "main"]);
    commit_files(&root, &[("README.md", "hello")]);
    (folder, root)
}

fn commit_files(root: &Path, files: &[(&str, &str)]) -> String {
    for (path, text) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, text).expect("a file");
    }
    plain(root, &["add", "-A"]);
    plain(root, &["commit", "-q", "-m", "Write files"]);
    plain(root, &["rev-parse", "HEAD"])
}

#[test]
fn reads_a_pushs_paths_unquoted_with_a_rename_as_both_and_every_path_without_a_base() {
    let (_folder, root) = started();
    let base = plain(&root, &["rev-parse", "HEAD"]);
    let old = ".claude/skills/old/SKILL.md";
    let before = commit_files(
        &root,
        &[("src/odd name q.ts", "x"), (old, "old"), ("é/ü.md", "u")],
    );
    plain(&root, &["mv", old, "docs-old.md"]);
    plain(&root, &["commit", "-q", "-m", "Move"]);
    let head = plain(&root, &["rev-parse", "HEAD"]);
    assert_eq!(
        paths_pushed(&root, Some(&base), &before, None),
        [old, "src/odd name q.ts", "é/ü.md"]
    );
    assert_eq!(
        paths_pushed(&root, Some(&before), &head, None),
        [old, "docs-old.md"]
    );
    // With no base recorded, from where the branch left the default branch; only then, failing that, every commit's paths.
    assert!(paths_pushed(&root, None, &head, Some("main")).is_empty());
    assert_eq!(
        paths_pushed(&root, None, &head, Some("no-such-ref")),
        [
            old,
            "README.md",
            "docs-old.md",
            "src/odd name q.ts",
            "é/ü.md"
        ]
    );
}

#[test]
fn leaves_out_what_came_in_with_the_default_branch_but_not_what_a_merge_slipped_in() {
    let (_folder, root) = started();
    let base = plain(&root, &["rev-parse", "HEAD"]);
    plain(&root, &["checkout", "-q", "-b", "task"]);
    commit_files(&root, &[("src/mine.ts", "mine")]);
    // The default branch moves on with skill and OpenSpec files of its own, fetched where Althar keeps it.
    plain(&root, &["checkout", "-q", "main"]);
    let theirs = [
        (".claude/skills/theirs/SKILL.md", "theirs"),
        ("openspec/project.md", "spec"),
    ];
    let main = commit_files(&root, &theirs);
    plain(&root, &["update-ref", "refs/althar/base/main", &main]);
    plain(&root, &["checkout", "-q", "task"]);
    plain(&root, &["merge", "-q", "--no-edit", &main]);
    let merged = plain(&root, &["rev-parse", "HEAD"]);
    assert_eq!(
        paths_pushed(&root, Some(&base), &merged, Some("main")),
        ["src/mine.ts"]
    );
    // A resolution that adds a skill the default branch never had is the task's own.
    plain(&root, &["reset", "-q", "--hard", "HEAD~1"]);
    plain(&root, &["merge", "-q", "--no-commit", &main]);
    let slipped = root.join(".claude/skills/slipped");
    std::fs::create_dir_all(&slipped).expect("a folder");
    std::fs::write(slipped.join("SKILL.md"), "slipped").expect("a file");
    plain(&root, &["add", "-A"]);
    plain(&root, &["commit", "-q", "--no-edit"]);
    let head = plain(&root, &["rev-parse", "HEAD"]);
    assert_eq!(
        paths_pushed(&root, Some(&base), &head, Some("main")),
        [".claude/skills/slipped/SKILL.md", "src/mine.ts"]
    );
}
