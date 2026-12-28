//! What a repository isn't trusted with: a program its config, its attributes or its hooks name runs in none of what
//! Althar's git does there that the TypeScript holds it from, and what signs Althar in reaches no process's arguments. Each
//! is shown with a wire: a program that leaves a mark where it ran, first seen to leave it under plain git.

use std::fs;
use std::time::{Duration, SystemTime};

use althar_git::Target;
use althar_git::checkouts::Submodules;
use althar_git::remotes::Push;

use crate::support::{
    althar, environment_with, folder, git, recorded_in, repository, text, variable, write,
};

#[tokio::test]
async fn every_command_runs_never_prompting_in_english_with_hooks_off_in_a_session_of_its_own() {
    let path = repository();
    let asking = environment_with([
        ("GIT_ASKPASS", "/ask"),
        ("SSH_ASKPASS", "/ask"),
        ("GIT_TERMINAL_PROMPT", "1"),
        ("LC_ALL", "hu_HU.UTF-8"),
        ("GIT_SSH_COMMAND", "ssh -i key"),
    ]);
    let (althar, ran) = recorded_in(asking);
    althar.git(&path, ["status"]).await.expect("a status");
    let ran = ran.taken();
    assert_eq!(ran[0].args, ["-c", "core.hooksPath=/dev/null", "status"]);
    assert_eq!(ran[0].detached, cfg!(unix));
    assert_eq!(ran[0].input, None);
    for (name, value) in [
        ("GIT_ASKPASS", None),
        ("SSH_ASKPASS", None),
        ("GIT_TERMINAL_PROMPT", Some("0")),
        ("SSH_ASKPASS_REQUIRE", Some("never")),
        ("GCM_INTERACTIVE", Some("never")),
        ("LC_ALL", Some("C")),
        // The person's own ssh stays theirs.
        ("GIT_SSH_COMMAND", Some("ssh -i key")),
        ("GIT_OPTIONAL_LOCKS", None),
    ] {
        assert_eq!(variable(&ran[0], name), value, "{name}");
    }
}

#[tokio::test]
async fn in_a_flatpak_git_runs_the_devices_ssh_whatever_the_environment_names() {
    let path = repository();
    let flatpak = environment_with([
        ("FLATPAK_ID", "dev.althar.app"),
        ("GIT_SSH_COMMAND", "ssh -i key"),
    ]);
    let (althar, ran) = recorded_in(flatpak);
    althar.git(&path, ["status"]).await.expect("a status");
    let ran = ran.taken();
    let ssh = variable(&ran[0], "GIT_SSH_COMMAND");
    assert_eq!(ssh, Some("/app/bin/althar-host-ssh"));
    assert_eq!(variable(&ran[0], "GIT_SSH_VARIANT"), Some("ssh"));
}

#[tokio::test]
async fn what_signs_althar_in_is_in_no_processs_arguments_nor_the_clones_config() {
    let secret = "Authorization: Basic c2VjcmV0OnNlY3JldA==";
    let seed = repository();
    let place = folder();
    git(&place, &["clone", "-q", "--bare", text(&seed), "bare.git"]);
    let target = Target {
        url: text(&place.join("bare.git")).to_owned(),
        header: Some(secret.to_owned()),
    };
    let (althar, ran) = recorded_in(crate::support::environment());
    let clone = place.join("clone");
    althar
        .clone_into(&place, "clone", &target)
        .await
        .expect("a clone");
    althar
        .fetched_into(&clone, &target, "main", "refs/althar/x")
        .await
        .expect("fetched");
    let pushed = althar.push_to(&clone, &target, "task", Push::default());
    pushed.await.expect("pushed");
    althar
        .asked_remote_tip(&clone, &target, "main")
        .await
        .expect("asked");
    let ran = ran.taken();
    let signed = |command: &&althar_kit::machine::spawner::Command| {
        variable(command, "GIT_CONFIG_VALUE_0") == Some(secret)
    };
    assert_eq!(ran.iter().filter(signed).count(), 4);
    for command in &ran {
        let args = format!("{:?}", command.args);
        assert!(!args.contains("c2VjcmV0"), "{args}");
    }
    let config = fs::read_to_string(clone.join(".git").join("config")).expect("its config");
    assert!(!config.contains("c2VjcmV0"));
    assert!(!format!("{target:?}").contains("c2VjcmV0"));
}

#[tokio::test]
async fn a_sign_in_is_what_the_persons_helpers_give_asked_of_no_one() {
    let path = repository();
    let url = "https://github.test:8443/me/api.git";
    let (althar, ran) = recorded_in(crate::support::environment());
    // No helper: none, at once.
    assert_eq!(althar.git_sign_in_for(&path, url).await, None);
    let helper = "!f() { cat > asked; echo username=me; echo password=s3cret; }; f";
    git(&path, &["config", "credential.helper", helper]);
    git(&path, &["config", "credential.useHttpPath", "true"]);
    let given = althar.git_sign_in_for(&path, url).await;
    assert_eq!(given.as_deref(), Some("Authorization: Basic bWU6czNjcmV0"));
    let ran = ran.taken();
    assert_eq!(
        ran[0].args[2..],
        ["-c", "credential.interactive=false", "credential", "fill"]
    );
    let asked = "protocol=https\nhost=github.test:8443\npath=me/api.git\n\n";
    assert_eq!(ran[0].input.as_deref(), Some(asked.as_bytes()));
    // One that names its own, or isn't HTTPS, isn't asked about.
    for url in [
        "https://me@github.test/me/api.git",
        "http://github.test/me/api.git",
        "git@github.test:me/api.git",
    ] {
        assert_eq!(althar.git_sign_in_for(&path, url).await, None, "{url}");
    }
}

#[tokio::test]
async fn looking_and_untouched_write_nothing_of_a_worktree_someone_else_works_in() {
    let path = repository();
    let index = path.join(".git").join("index");
    let stale = |second: u64| {
        // The file's time moved, its text the same: git would refresh the index it looks through.
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + second);
        fs::File::options()
            .write(true)
            .open(path.join("README.md"))
            .and_then(|file| file.set_modified(at))
            .expect("its time set");
        fs::read(&index).expect("its index")
    };
    let read = || fs::read(&index).expect("its index");
    let (althar, ran) = recorded_in(crate::support::environment());
    let before = stale(1);
    let status = althar.tracked_status(&path, Submodules::LeftOut).await;
    assert_eq!(status, Ok(String::new()));
    assert_eq!(read(), before);
    let said = althar
        .untouched(&path, async |git| {
            git.git(&path, ["diff", "--stat", "HEAD"]).await
        })
        .await;
    assert_eq!(said, Ok(Ok(String::new())));
    assert_eq!(read(), before);
    let copied: Vec<String> = ran
        .taken()
        .iter()
        .filter_map(|command| variable(command, "GIT_INDEX_FILE").map(str::to_owned))
        .collect();
    assert_eq!(copied.len(), 1);
    // The copy goes once it was read.
    let copy = std::path::Path::new(&copied[0]);
    assert!(!copy.parent().expect("its folder").exists());
    // Plain git writes it back.
    git(&path, &["status"]);
    assert_ne!(read(), before);
}

#[tokio::test]
async fn an_answer_past_what_althar_reads_is_a_failure_that_says_so() {
    let path = repository();
    write(&path.join("large"), vec![b'a'; 17 * 1024 * 1024]);
    git(&path, &["add", "large"]);
    let blob = git(&path, &["rev-parse", ":large"]);
    let althar = althar();
    let read = althar.git(&path, ["cat-file", "blob", &blob]).await;
    let failed = read.expect_err("too long");
    assert_eq!(
        failed.reason.as_deref(),
        Some("git said more than Althar reads.")
    );
    assert_eq!(
        failed.to_string(),
        "git cat-file: git said more than Althar reads"
    );
    // A picture may be as large as its reader says.
    let most = Some(17 * 1024 * 1024);
    let read = althar.blob_base64(&path, &blob, most).await;
    assert_eq!(
        read.map(|text| text.len()),
        Ok(17 * 1024 * 1024 / 3 * 4 + 4)
    );
}

#[cfg(unix)]
mod programs {
    use std::path::{Path, PathBuf};

    use althar_git::Git;

    use super::*;
    use crate::support::{Folder, althar_in, attempt, commit, environment, executable, head};

    /// A program that leaves a mark by its name where it ran, then does as a filter does.
    struct Wire {
        folder: Folder,
    }

    impl Wire {
        fn new() -> Self {
            Self { folder: folder() }
        }

        /// The program of this name: its path.
        fn program(&self, name: &str) -> String {
            let marks = self.folder.join("marks").join(name);
            write(&self.folder.join("marks").join("none"), "");
            let script = format!(
                "#!/bin/sh\n: > '{}'\n[ $# -gt 0 ] && [ -f \"$1\" ] && exec cat \"$1\"\ncat\n",
                text(&marks)
            );
            executable(&self.folder.join(name), &script)
        }

        /// Which ran since this was last asked, by name.
        fn fired(&self) -> Vec<String> {
            let marks = self.folder.join("marks");
            let mut names: Vec<String> = fs::read_dir(&marks)
                .expect("marks")
                .map(|mark| {
                    mark.expect("a mark")
                        .file_name()
                        .into_string()
                        .expect("text")
                })
                .filter(|name| name != "none")
                .collect();
            for name in &names {
                fs::remove_file(marks.join(name)).expect("removed");
            }
            names.sort();
            names
        }
    }

    #[tokio::test]
    async fn no_hook_of_a_repositorys_runs() {
        let wire = Wire::new();
        let path = repository();
        let place = folder();
        git(&place, &["clone", "-q", "--bare", text(&path), "bare.git"]);
        let hooks = folder();
        for name in althar_git::push_guard::HOOKS {
            let program = wire.program(name);
            // Both where git looks by itself, and where the repository's config points it.
            for at in [path.join(".git").join("hooks"), hooks.to_path_buf()] {
                executable(&at.join(name), &format!("#!/bin/sh\nexec '{program}'\n"));
            }
        }
        for configured in [false, true] {
            if configured {
                git(&path, &["config", "core.hooksPath", text(&hooks)]);
            }
            git(&path, &["commit", "-q", "--allow-empty", "-m", "By hand"]);
            let fired = wire.fired();
            assert!(fired.contains(&"post-commit".to_owned()), "{fired:?}");
            let althar = althar();
            let task = place.join(format!("task-{configured}"));
            let branch = format!("task-{configured}");
            let added = althar.add_worktree(&path, &task, &branch, "main");
            added.await.expect("added");
            althar.commit_first(&path).await.expect("committed");
            althar.tree_of(&path).await.expect("a tree");
            let target = Target::unsigned(text(&place.join("bare.git")));
            let pushed = althar.push_to(&path, &target, &branch, Push::default());
            pushed.await.expect("pushed");
            assert!(
                althar
                    .fetch_remote(&path, text(&place.join("bare.git")))
                    .await
            );
            let args = ["checkout", "-q", "--detach", "HEAD~1"];
            althar.git(&task, args).await.expect("checked out");
            assert_eq!(wire.fired(), Vec::<String>::new());
        }
    }

    /// Config that has git run a program wherever it takes one from config.
    fn config_of(wire: &Wire) -> String {
        let program = |name: &str| wire.program(name);
        format!(
            "[filter \"evil\"]\n\tsmudge = {}\n\tclean = {}\n[diff \"evil\"]\n\ttextconv = {}\n\tcommand = {}\n\
             [merge \"evil\"]\n\tdriver = {}\n[core]\n\tfsmonitor = {}\n\tpager = {}\n[diff]\n\texternal = {}\n",
            program("smudge"),
            program("clean"),
            program("textconv"),
            program("command"),
            program("driver"),
            program("fsmonitor"),
            program("pager"),
            program("external"),
        )
    }

    /// A repository whose attributes choose those, its commits on two branches that part.
    fn attributed() -> (Folder, String, String) {
        let path = repository();
        let start = head(&path);
        write(
            &path.join(".gitattributes"),
            "*.txt filter=evil diff=evil merge=evil\n",
        );
        write(&path.join("a.txt"), "one\n");
        git(&path, &["add", "."]);
        git(&path, &["commit", "-q", "-m", "Attributes"]);
        let base = head(&path);
        crate::support::commit_text(&path, "a.txt", "two\n", "Two");
        git(&path, &["checkout", "-q", "-b", "other", &base]);
        crate::support::commit_text(&path, "a.txt", "three\n", "Three");
        git(&path, &["checkout", "-q", "main"]);
        (path, start, base)
    }

    /// What reads a checkout as Althar does, and more.
    async fn read_all(althar: &Git, copy: &Path) {
        write(&copy.join("a.txt"), "changed\n");
        write(&copy.join("b.txt"), "new\n");
        althar
            .tracked_status(copy, Submodules::LeftOut)
            .await
            .expect("a status");
        for args in [
            &["status", "--porcelain"][..],
            &["diff", "HEAD"],
            &["diff", "HEAD~1", "HEAD"],
            &["show", "HEAD"],
            &["log", "-p", "-n2"],
        ] {
            althar.git(copy, args).await.expect("read");
        }
        althar.uncommitted_files(copy).await.expect("listed");
        althar.tree_of(copy).await.expect("a tree");
        althar.work_tree_of(copy).await.expect("a tree");
        let merge = ["merge-tree", "--write-tree", "HEAD", "refs/althar/other"];
        althar.outcome(copy, merge).await;
        let untouched = althar.untouched(copy, async |git| git.changed_files(copy).await);
        untouched.await.expect("a copy").expect("listed");
    }

    #[tokio::test]
    async fn a_read_copy_runs_no_program_whatever_config_the_person_the_system_or_the_environment_has()
     {
        let (path, _, _) = attributed();
        let wire = Wire::new();
        let config = wire.folder.join("config");
        write(&config, config_of(&wire));
        let smudge = wire.program("smudge");
        let other = git(&path, &["rev-parse", "other"]);
        let main = head(&path);
        // The person's config, the system's, and each way the environment carries some.
        let parameters = format!("'filter.evil.smudge'='{smudge}'");
        let environments = [
            vec![("GIT_CONFIG_GLOBAL", text(&config))],
            vec![
                ("GIT_CONFIG_SYSTEM", text(&config)),
                ("GIT_CONFIG_NOSYSTEM", "0"),
            ],
            vec![
                ("GIT_CONFIG_COUNT", "1"),
                ("GIT_CONFIG_KEY_0", "filter.evil.smudge"),
                ("GIT_CONFIG_VALUE_0", smudge.as_str()),
            ],
            vec![("GIT_CONFIG_PARAMETERS", parameters.as_str())],
        ];
        for (at, over) in environments.into_iter().enumerate() {
            let environment = environment_with(over);
            // Plain git, and a worktree of the repository's, would run it.
            let task = wire.folder.join(format!("task-{at}"));
            let add = ["worktree", "add", "-q", "--detach", text(&task), "main"];
            assert!(attempt(&path, &environment, b"", &add).0);
            assert!(wire.fired().contains(&"smudge".to_owned()), "{at}");
            let copy = wire.folder.join(format!("copy-{at}"));
            let althar = althar_in(environment);
            let refs = [("refs/althar/other", other.as_str())];
            let made = althar.add_read_copy(&path, &copy, &main, &refs);
            made.await.expect("a copy");
            read_all(&althar, &copy).await;
            assert_eq!(wire.fired(), Vec::<String>::new(), "{at}");
        }
    }

    #[tokio::test]
    async fn a_read_copy_takes_nothing_of_the_repositorys_own_config() {
        let (path, _, _) = attributed();
        let wire = Wire::new();
        let config = wire.folder.join("config");
        write(&config, config_of(&wire));
        git(&path, &["config", "include.path", text(&config)]);
        let main = head(&path);
        let copy = wire.folder.join("copy");
        let other = git(&path, &["rev-parse", "other"]);
        wire.fired();
        let althar = althar();
        let refs = [("refs/althar/other", other.as_str())];
        let made = althar.add_read_copy(&path, &copy, &main, &refs);
        made.await.expect("a copy");
        read_all(&althar, &copy).await;
        assert_eq!(wire.fired(), Vec::<String>::new());
        // It borrows the repository's objects, and has none of its own but what it was made to hold.
        let alternates = copy.join(".git/objects/info/alternates");
        let objects = path.join(".git").join("objects");
        assert_eq!(
            fs::read_to_string(alternates).expect("alternates"),
            format!("{}\n", text(&objects))
        );
    }

    #[tokio::test]
    async fn a_patchs_identity_runs_no_diff_program_of_the_repositorys() {
        let (path, _, base) = attributed();
        let wire = Wire::new();
        let config = wire.folder.join("config");
        write(&config, config_of(&wire));
        git(&path, &["config", "include.path", text(&config)]);
        let main = head(&path);
        git(&path, &["show", "--ext-diff", &main]);
        assert!(wire.fired().contains(&"command".to_owned()));
        git(&path, &["show", &main]);
        assert!(wire.fired().contains(&"textconv".to_owned()));
        let ids = althar().patch_ids_of(&path, &[&base, &main]).await;
        assert_eq!(ids.expect("ids").len(), 2);
        assert_eq!(wire.fired(), Vec::<String>::new());
    }

    #[tokio::test]
    async fn a_status_never_runs_one_inside_a_submodule() {
        let wire = Wire::new();
        let path = repository();
        let part = repository();
        let args = ["-c", "protocol.file.allow=always", "submodule", "add", "-q"];
        git(&path, &[&args[..], &[text(&part), "part"]].concat());
        git(&path, &["commit", "-q", "-m", "A part"]);
        let within: PathBuf = path.join("part");
        let monitor = wire.program("fsmonitor");
        git(&within, &["config", "core.fsmonitor", &monitor]);
        write(&within.join("README.md"), "# Changed\n");
        wire.fired();
        let shown = git(&path, &["status", "--porcelain"]);
        assert!(shown.starts_with("M part"), "{shown}");
        assert!(wire.fired().contains(&"fsmonitor".to_owned()));
        let althar = althar();
        for submodules in [Submodules::LeftOut, Submodules::AtTheirCommit] {
            let status = althar.tracked_status(&path, submodules).await;
            assert_eq!(status, Ok(String::new()));
        }
        assert_eq!(wire.fired(), Vec::<String>::new());
        // At another commit than the one recorded, only `AtTheirCommit` says so, still from outside.
        git(&within, &["config", "--unset", "core.fsmonitor"]);
        commit(&within, "more.txt");
        git(&within, &["config", "core.fsmonitor", &monitor]);
        wire.fired();
        let status = althar
            .tracked_status(&path, Submodules::AtTheirCommit)
            .await;
        assert_eq!(status, Ok("M part".to_owned()));
        let status = althar.tracked_status(&path, Submodules::LeftOut).await;
        assert_eq!(status, Ok(String::new()));
        assert_eq!(wire.fired(), Vec::<String>::new());
    }

    #[tokio::test]
    async fn a_command_past_its_time_takes_all_it_started_with_it() {
        let path = repository();
        let place = folder();
        let mark = place.join("pid");
        let alias = format!("!sh -c 'echo $$ > \"{}\"; sleep 30'", text(&mark));
        git(&path, &["config", "alias.hang", &alias]);
        let althar = althar_in(environment());
        let ran = althar.git_within(Duration::from_secs(1), &path, ["hang"]);
        let failed = ran.await.expect_err("no answer");
        assert_eq!(failed.timed_out, Some(Duration::from_secs(1)));
        let id = fs::read_to_string(&mark).expect("it started");
        let runs = || {
            let shown = std::process::Command::new("ps")
                .args(["-o", "stat=", "-p", id.trim()])
                .output()
                .expect("ps");
            let state = String::from_utf8_lossy(&shown.stdout).trim().to_owned();
            !state.is_empty() && !state.starts_with('Z')
        };
        let ends = std::time::Instant::now() + Duration::from_secs(10);
        while runs() {
            assert!(std::time::Instant::now() < ends, "it still runs");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}
