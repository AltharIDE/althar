//! The hooks folder a lead's git runs (packages/runtime/tests/policy/rules/pushGuard.test.ts, its cases of the hooks
//! themselves): real git, in a repository with a remote of its own on this computer. What a lead's environment adds for it
//! and the passes are written here by hand, as `guardEnv` and `passGuard` write them; those two, and what reads a command's
//! words, are the rules' crate's. The scripts are byte for byte the TypeScript's by the vector it writes.

use althar_git::push_guard::{Guards, HOOKS};

use crate::support::folder;

#[test]
fn is_made_once_with_every_hook_and_no_pass() {
    let place = folder();
    let guards = Guards::default();
    // One that couldn't be made is tried again.
    guards
        .guard(&place.join("nowhere"))
        .expect_err("no folder to make it in");
    let made = guards.guard(&place).expect("made");
    assert_eq!(guards.guard(&folder()).expect("the same"), made);
    let names = |of: &std::path::Path| {
        let mut names: Vec<String> = std::fs::read_dir(of)
            .expect("a folder")
            .map(|entry| {
                entry
                    .expect("an entry")
                    .file_name()
                    .into_string()
                    .expect("text")
            })
            .collect();
        names.sort();
        names
    };
    let mut hooks = HOOKS.to_vec();
    hooks.sort_unstable();
    assert_eq!(names(&made.hooks), hooks);
    assert_eq!(names(&made.passes), Vec::<String>::new());
    let root = made.hooks.parent().expect("its folder");
    assert_eq!(names(root), ["guard", "hooks", "passes"]);
    let name = root.file_name().and_then(|name| name.to_str());
    assert!(name.is_some_and(|name| name.starts_with("althar-guard-") && name.len() == 19));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        for script in [root.join("guard"), made.hooks.join("pre-push")] {
            let mode = std::fs::metadata(script).expect("written").permissions();
            assert_eq!(mode.mode() & 0o777, 0o755);
        }
    }
}

// No guard on Windows, where the project's rules ask before what it stops.
#[cfg(unix)]
mod a_leads_git {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use althar_git::environment::Variables;
    use althar_git::push_guard::{Guard, Guards};

    use crate::support::{Folder, environment, executable, folder, git, text, write};

    /// A repository on the task's branch, pushed, with the default branch and another branch on its remote, and a branch of
    /// work that is nowhere else (`feature/unmerged`); and the guard.
    struct Lead {
        home: Folder,
        work: PathBuf,
        guard: Guard,
        env: Variables,
    }

    /// How a command ended, and what it said.
    struct Ran {
        worked: bool,
        said: String,
    }

    impl Ran {
        fn went(&self) {
            assert!(self.worked, "{}", self.said);
        }

        fn stopped(&self, why: &str) {
            assert!(!self.worked, "{}", self.said);
            let how = "Althar stopped this: ";
            assert!(
                self.said.contains(how) && self.said.contains(why),
                "{}",
                self.said
            );
        }
    }

    impl Lead {
        fn new() -> Self {
            let home = folder();
            let work = home.join("work");
            git(&home, &["init", "-q", "--bare", "-b", "main", "remote.git"]);
            git(&home, &["init", "-q", "-b", "main", "work"]);
            write(&work.join("README.md"), "# Meridian\n");
            let remote = home.join("remote.git");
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
                git(&work, args);
            }
            let guard = Guards::default().guard(&home).expect("made");
            let mut env = environment().variables().clone();
            for (name, value) in [
                ("GIT_CONFIG_COUNT", "1"),
                ("GIT_CONFIG_KEY_0", "core.hooksPath"),
                ("GIT_CONFIG_VALUE_0", text(&guard.hooks)),
                ("ALTHAR_TASK_BRANCH", "althar/retry"),
                ("ALTHAR_DEFAULT_BRANCHES", "main"),
                ("ALTHAR_GUARD_PASS", text(&guard.passes.join("sess"))),
                ("ALTHAR_GUARD_REPOSITORIES", ""),
                ("ALTHAR_GUARD_REMOTES", ""),
                ("GIT_AUTHOR_NAME", "Try"),
                ("GIT_AUTHOR_EMAIL", "try@althar.test"),
                ("GIT_COMMITTER_NAME", "Try"),
                ("GIT_COMMITTER_EMAIL", "try@althar.test"),
            ] {
                env.insert(name.to_owned(), value.to_owned());
            }
            Self {
                home,
                work,
                guard,
                env,
            }
        }

        /// A command as a lead's shell runs it, with the guard in its environment.
        fn run_in(&self, cwd: &Path, program: &str, args: &[&str]) -> Ran {
            let ended = Command::new(program)
                .args(args)
                .current_dir(cwd)
                .env_clear()
                .envs(&self.env)
                .output()
                .expect("it starts");
            Ran {
                worked: ended.status.success(),
                said: String::from_utf8_lossy(&[ended.stdout, ended.stderr].concat()).into_owned(),
            }
        }

        fn git(&self, args: &[&str]) -> Ran {
            self.run_in(&self.work, "git", args)
        }

        /// Writes the session's pass, naming one git to one URL from one folder.
        fn allow(&self, top: &Path, url: &str, words: &str) {
            let pass = self.guard.passes.join("sess");
            write(&pass, format!("{}\t{url}\t{words}\n", text(top)));
        }
    }

    const TO_MAIN: [&str; 3] = ["push", "origin", "althar/retry:main"];
    const MAIN: &str = "a push to main, the default branch, can't be undone from the task.";

    #[test]
    fn pushes_the_tasks_branch_and_commits_with_the_repositorys_own_hooks() {
        let lead = Lead::new();
        let own = lead.work.join(".git").join("hooks").join("pre-commit");
        executable(&own, "#!/bin/sh\necho own pre-commit ran\n");
        let committed = lead.git(&["commit", "--allow-empty", "-m", "More"]);
        committed.went();
        assert!(committed.said.contains("own pre-commit ran"));
        lead.git(&["push", "-q", "origin", "althar/retry"]).went();
        // Tags go as before.
        lead.git(&["tag", "v1"]).went();
        lead.git(&["push", "-q", "origin", "v1"]).went();
        // Hooks where the repository's config points them run too, and are handed what git hands them.
        let elsewhere = lead.home.join("their-hooks");
        let script = "#!/bin/sh\necho own pre-push \"$1\"\ncat\nexit 1\n";
        executable(&elsewhere.join("pre-push"), script);
        lead.git(&["config", "core.hooksPath", text(&elsewhere)])
            .went();
        lead.git(&["commit", "-q", "--allow-empty", "-m", "More"])
            .went();
        let pushed = lead.git(&["push", "-q", "origin", "althar/retry"]);
        assert!(!pushed.worked);
        assert!(pushed.said.contains("own pre-push origin"));
        assert!(pushed.said.contains("refs/heads/althar/retry"));
    }

    #[test]
    fn stops_what_cant_be_undone_saying_how_to_ask() {
        let lead = Lead::new();
        let stopped = lead.git(&TO_MAIN);
        stopped.stopped(MAIN);
        assert!(stopped.said.contains(
            "outside your sandbox: Althar asks the person, and lets it through once they allow it."
        ));
        assert!(
            stopped
                .said
                .contains("\n(stopped by Althar: default-branch)\n")
        );
        let deleted = lead.git(&["push", "origin", "--delete", "feature/other"]);
        deleted.stopped("deleting feature/other on origin can't be undone");
        assert!(
            deleted
                .said
                .contains("\n(stopped by Althar: delete-branch)\n")
        );
        let amend = ["commit", "-q", "--amend", "--allow-empty", "-m", "Again"];
        lead.git(&amend).went();
        let forced = lead.git(&["push", "--force", "origin", "althar/retry"]);
        forced.stopped("a force push to althar/retry can't be undone");
        assert!(forced.said.contains("\n(stopped by Althar: force-push)\n"));
        // Here too: deleting another branch, or moving it so it loses commits.
        let deleted = lead.git(&["branch", "-D", "feature/unmerged"]);
        deleted.stopped("deleting the branch feature/unmerged can't be undone");
        let listed = lead.git(&["branch", "--list", "feature/unmerged"]);
        assert!(listed.said.contains("feature/unmerged"));
        let moved = lead.git(&["branch", "-f", "feature/unmerged", "main"]);
        moved.stopped("moving feature/unmerged so it loses commits can't be undone");
    }

    #[test]
    fn stops_a_push_to_the_branch_its_work_goes_into() {
        let mut lead = Lead::new();
        lead.env.insert(
            "ALTHAR_TOWARD_BRANCHES".to_owned(),
            "feature/other".to_owned(),
        );
        lead.git(&["push", "origin", "althar/retry:feature/other"])
            .stopped(
                "a push to feature/other, the branch the task's work goes into, can't be undone",
            );
    }

    #[test]
    fn stops_them_from_a_script_as_from_a_plain_command() {
        let lead = Lead::new();
        let script = "for b in main; do git push origin \"althar/retry:$b\" || exit 1; done";
        lead.run_in(&lead.work, "sh", &["-c", script]).stopped(MAIN);
    }

    #[test]
    fn lets_a_branch_go_whose_commits_are_on_another() {
        let lead = Lead::new();
        // feature/other's commit is on main and on the remote's feature/other: nothing is lost here.
        lead.git(&["branch", "-d", "feature/other"]).went();
        assert_eq!(lead.git(&["branch", "--list", "feature/other"]).said, "");
        // Nor moving a branch back to where its commits are kept: its own commit is first kept on a tag.
        lead.git(&["tag", "kept", "feature/unmerged"]).went();
        lead.git(&["branch", "-f", "feature/unmerged", "main"])
            .went();
    }

    #[test]
    fn leaves_a_repository_that_isnt_the_tasks_alone_but_for_a_push_to_its_remotes() {
        let mut lead = Lead::new();
        let scratch = Lead::new();
        let (common, remote) = (lead.work.join(".git"), lead.home.join("remote.git"));
        for (name, value) in [
            ("ALTHAR_GUARD_REPOSITORIES", text(&common)),
            ("ALTHAR_GUARD_REMOTES", text(&remote)),
        ] {
            lead.env.insert(name.to_owned(), value.to_owned());
        }
        let there = |args: &[&str]| lead.run_in(&scratch.work, "git", args);
        there(&TO_MAIN).went();
        there(&["branch", "-D", "feature/unmerged"]).went();
        // The task's own, from any worktree of it, is guarded as before.
        let second = lead.home.join("second");
        lead.git(&["worktree", "add", "-q", "--detach", text(&second)])
            .went();
        for cwd in [&lead.work, &second] {
            lead.run_in(cwd, "git", &TO_MAIN).stopped(MAIN);
        }
        // A scratch repository pushing to one of the task's remotes is stopped, as the task's own would be.
        there(&["remote", "add", "task", text(&remote)]).went();
        there(&["push", "task", "althar/retry:main"]).stopped(MAIN);
    }

    #[test]
    fn lets_through_the_one_git_a_pass_names_once_in_its_repository_and_to_its_url() {
        let lead = Lead::new();
        let remote = lead.home.join("remote.git");
        let words = "git push origin althar/retry:main";
        // In another repository, or to where its remote no longer points, it lets nothing through.
        lead.allow(&lead.home, text(&remote), words);
        lead.git(&TO_MAIN).stopped(MAIN);
        lead.allow(&lead.work, "https://elsewhere.test/api.git", words);
        lead.git(&TO_MAIN).stopped(MAIN);
        lead.allow(&lead.work, text(&remote), words);
        // Another git gets nothing from it.
        lead.git(&["push", "origin", "--delete", "feature/other"])
            .stopped("deleting feature/other");
        // What was allowed goes, once.
        lead.git(&TO_MAIN).went();
        git(&lead.work, &["commit", "-q", "--allow-empty", "-m", "More"]);
        lead.git(&TO_MAIN).stopped(MAIN);
        // A pass past its two minutes holds nothing.
        lead.allow(&lead.work, text(&remote), words);
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(5 * 60);
        let pass = std::fs::File::options()
            .write(true)
            .open(lead.guard.passes.join("sess"));
        pass.and_then(|pass| pass.set_modified(old)).expect("aged");
        lead.git(&TO_MAIN).stopped(MAIN);
    }
}
