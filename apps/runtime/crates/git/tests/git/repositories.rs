//! Repositories read, copied and fetched (packages/runtime/tests/kit/git/git.test.ts). Its words for a client
//! (`words(missing)`) are `@althar/words`', owed to the crate that says errors.

use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use althar_git::address::{host_name_of, redact_url};
use althar_git::environment::{Variables, is_read_copy};
use althar_git::failure::{Ending, System, no_git};
use althar_git::forks::Remote;
use althar_git::remotes::Which;
use althar_git::{Git, Outcome, Parts, Target, git_in};
use althar_kit::background::AfterOpen;

use crate::support::{
    Recording, althar, attempt, environment, environment_with, folder, git, git_reading, head,
    parts, repository, repository_of, text, write,
};

fn args(all: &[&str]) -> Vec<OsString> {
    all.iter().map(OsString::from).collect()
}

#[test]
fn a_command_starts_in_the_folder_itself() {
    let home = Path::new("/home/me");
    for at in [
        "/home/me/project",
        "/home/me/.var/app/dev.althar.app/data/althar/worktrees/p/t",
        // A path that only begins like the portal is an ordinary folder.
        "/run/flatpak/docx/project",
    ] {
        let runs = git_in(Path::new(at), &["status"], home);
        assert_eq!((runs.args, runs.cwd), (args(&["status"]), at.into()));
    }
}

#[test]
fn names_the_git_directory_and_the_work_tree_in_the_document_portal() {
    let home = Path::new("/home/me");
    for (at, given) in [
        ("/run/flatpak/doc/abc/project", vec!["-c", "x=y", "status"]),
        ("/run/flatpak/doc", vec!["status"]),
    ] {
        let runs = git_in(Path::new(at), &given, home);
        let git_dir = format!("{at}/.git");
        let named = ["--git-dir", &git_dir, "--work-tree", at];
        assert_eq!(runs.args, args(&[&named[..], &given].concat()));
        assert_eq!(runs.cwd, home);
    }
}

#[tokio::test]
async fn a_read_copy_is_a_repository_of_its_own_whatever_the_object_format() {
    for format in ["sha1", "sha256"] {
        let path = repository_of(format);
        let start = head(&path);
        let copies = folder();
        let copy = copies.join("copy");
        let althar = althar();
        althar
            .add_read_copy(&path, &copy, &start, &[("refs/althar/review/head", &start)])
            .await
            .expect("a copy");
        assert!(is_read_copy(&copy), "{format}");
        assert_eq!(
            althar
                .git(&copy, ["rev-parse", "HEAD", "refs/althar/review/head"])
                .await,
            Ok(format!("{start}\n{start}"))
        );
        // Its git folder is its own, not the person's repository's.
        assert_eq!(
            althar.git(&copy, ["rev-parse", "--git-common-dir"]).await,
            Ok(".git".to_owned())
        );
        assert!(!is_read_copy(&path));
    }
}

#[tokio::test]
async fn a_read_copy_goes_only_in_a_folder_of_its_own_and_leaves_none_half_made() {
    let path = repository();
    let taken = folder();
    fs::create_dir(taken.join("keep")).expect("a folder");
    let refused = althar()
        .add_read_copy(&path, &taken, &head(&path), &[])
        .await
        .expect_err("taken");
    assert_eq!(refused.stderr, "The copy’s folder is taken.");
    assert!(taken.join("keep").exists());
    let copies = folder();
    let copy = copies.join("copy");
    althar()
        .add_read_copy(&path, &copy, &"0".repeat(40), &[])
        .await
        .expect_err("no such commit");
    assert!(!copy.exists());
}

#[tokio::test]
async fn a_read_copy_stopped_in_making_is_left_nowhere() {
    let path = repository();
    let start = head(&path);
    let copies = folder();
    let copy = copies.join("copy");
    // Refs enough that it is still at them as it is stopped.
    let names: Vec<String> = (0..500)
        .map(|at| format!("refs/althar/review/{at}"))
        .collect();
    let refs: Vec<(&str, &str)> = names.iter().map(|name| (&**name, &*start)).collect();
    let althar = althar();
    let first = copy.join(".git").join("refs/althar/review/0");
    let begun = async {
        while !first.exists() {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    };
    tokio::select! {
        made = althar.add_read_copy(&path, &copy, &start, &refs) => panic!("it was made: {made:?}"),
        () = begun => {}
    }
    let left = fs::read_dir(&*copies).expect("a folder").count();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn a_read_copy_is_read_as_one_from_any_folder_in_it_whatever_is_there() {
    let path = repository();
    let copies = folder();
    let copy = copies.join("copy");
    althar()
        .add_read_copy(&path, &copy, &head(&path), &[])
        .await
        .expect("a copy");
    let althar = Git::new(Parts {
        environment: environment_with([
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", "althar.theirs"),
            ("GIT_CONFIG_VALUE_0", "yes"),
        ]),
        ..parts()
    });
    let theirs = async |at: &Path| althar.outcome(at, ["config", "althar.theirs"]).await.stdout;
    // An empty `.git` is no repository to git, which goes on up to the copy's.
    for at in [
        copy.clone(),
        copy.join("src"),
        copy.join("src").join("deep"),
    ] {
        fs::create_dir_all(at.join(".git")).expect("folders");
        assert!(is_read_copy(&at), "{}", at.display());
        assert_eq!(theirs(&at).await, "", "{}", at.display());
    }
    let beside = path.join("src");
    fs::create_dir(&beside).expect("a folder");
    assert!(!is_read_copy(&beside));
    assert_eq!(theirs(&beside).await, "yes");
}

#[test]
fn a_host_is_past_the_last_at_before_its_path_and_no_part_of_a_password() {
    let url = "https://me:p@ss@host.test/a@b";
    assert_eq!(host_name_of(url).as_deref(), Some("host.test"));
    assert_eq!(redact_url(url), "https://host.test/a@b");
    assert_eq!(redact_url("https://host.test/a@b"), "https://host.test/a@b");
}

#[tokio::test]
async fn a_partial_clones_remotes_are_there_though_git_writes_their_filter_after_them() {
    let path = repository();
    let url = "https://github.test/meridian/api.git";
    git(&path, &["remote", "add", "origin", url]);
    git(&path, &["config", "remote.origin.promisor", "true"]);
    let filter = "remote.origin.partialCloneFilter";
    git(&path, &["config", filter, "blob:none"]);
    let origin = Remote {
        name: "origin".to_owned(),
        url: url.to_owned(),
    };
    assert_eq!(althar().remote_urls(&path).await, Ok(vec![url.to_owned()]));
    for which in [Which::Fetch, Which::Push] {
        let named = althar().named_remotes(&path, which).await;
        assert_eq!(named, Ok(vec![origin.clone()]));
    }
}

#[tokio::test]
async fn a_remotes_branch_is_the_one_asked_for_never_one_whose_name_only_ends_in_it() {
    let remote = repository();
    let start = head(&remote);
    git(&remote, &["commit", "-q", "--allow-empty", "-m", "Next"]);
    // As `git push origin HEAD:refs/heads/refs/heads/x` makes by mistake, and listed first.
    git(&remote, &["update-ref", "refs/heads/refs/heads/x", &start]);
    let target = Target {
        url: text(&remote).to_owned(),
        header: None,
    };
    let tip = async || althar().asked_remote_tip(&remote, &target, "x").await;
    assert_eq!(tip().await, Ok(None));
    git(&remote, &["update-ref", "refs/heads/x", "HEAD"]);
    assert_eq!(tip().await, Ok(Some(head(&remote))));
}

#[test]
fn reads_the_host_a_remote_names() {
    for (url, host) in [
        (
            "https://gitlab.fnt.example/fnt/engine.git",
            "gitlab.fnt.example",
        ),
        (
            "https://user:token@GitLab.FNT.example:8443/fnt/engine.git",
            "gitlab.fnt.example",
        ),
        (
            "ssh://git@gitlab.fnt.example:2222/fnt/engine.git",
            "gitlab.fnt.example",
        ),
        (
            "git@gitlab.fnt.example:fnt/engine.git",
            "gitlab.fnt.example",
        ),
        ("gitlab.fnt.example:fnt/engine.git", "gitlab.fnt.example"),
    ] {
        assert_eq!(host_name_of(url).as_deref(), Some(host), "{url}");
    }
    for url in [
        "/Users/me/code/engine",
        "../engine",
        "file:///Users/me/engine.git",
        "",
        "engine",
        "C:\\code\\engine",
    ] {
        assert_eq!(host_name_of(url), None, "{url}");
    }
}

#[tokio::test]
async fn the_default_branch_is_what_origin_says_as_last_seen_or_by_asking_it() {
    let remote = repository();
    git(&remote, &["branch", "-m", "main", "trunk"]);
    let path = repository();
    git(&path, &["remote", "add", "origin", text(&remote)]);
    // Never fetched: origin is asked.
    assert_eq!(althar().default_branch(&path, "origin").await, "trunk");
    // Fetched, git knows it.
    git(&path, &["fetch", "-q", "origin"]);
    git(&path, &["remote", "set-head", "origin", "trunk"]);
    assert_eq!(althar().default_branch(&path, "origin").await, "trunk");
    // A branch here of the same name as origin's has git write it longer.
    git(&path, &["branch", "origin/trunk"]);
    assert_eq!(althar().default_branch(&path, "origin").await, "trunk");
}

#[tokio::test]
async fn the_default_branch_is_the_first_usual_name_without_a_remote_else_main() {
    let path = repository();
    let althar = althar();
    git(&path, &["branch", "-m", "main", "feature"]);
    assert_eq!(althar.default_branch(&path, "origin").await, "main");
    git(&path, &["branch", "develop"]);
    assert_eq!(althar.default_branch(&path, "origin").await, "develop");
    git(&path, &["branch", "master"]);
    assert_eq!(althar.default_branch(&path, "origin").await, "master");
}

// A remote is asked only once the window has opened, which a project made as the runtime starts would wait for forever.
#[tokio::test]
async fn the_default_branch_is_read_without_asking_a_remote_before_the_window_opens() {
    let path = repository();
    let (opened, _never) = AfterOpen::gate();
    let waiting = Git::new(Parts { opened, ..parts() });
    let named = waiting.default_branch(&path, "origin");
    let named = tokio::time::timeout(Duration::from_secs(5), named).await;
    assert_eq!(named, Ok("main".to_owned()));
}

// The window's first screen comes before anything that waits on the network.
#[tokio::test]
async fn a_fetch_waits_for_the_first_screen_while_local_reads_still_answer() {
    let path = repository();
    git(&path, &["remote", "add", "origin", text(&path)]);
    let (opened, open) = AfterOpen::gate();
    let recording = Arc::new(Recording::default());
    let waiting = Git::new(Parts {
        spawner: recording.clone(),
        opened,
        ..parts()
    });
    let mut fetch = Box::pin(waiting.fetch_branch(&path, "main", "origin"));
    let held = tokio::time::timeout(Duration::from_millis(100), &mut fetch).await;
    assert!(held.is_err(), "it fetched before the window opened");
    let read = waiting.git(&path, ["rev-parse", "HEAD"]).await;
    assert_eq!(read, Ok(head(&path)));
    assert_eq!(recording.taken().len(), 1, "only the read was started");
    open.open();
    assert!(fetch.await);
}

#[tokio::test]
async fn work_goes_to_the_remote_the_default_branch_follows_else_origin_else_the_only_one() {
    let path = repository();
    let althar = althar();
    let remote = async || althar.remote_of(&path, "main").await;
    let named = |name: &str| Some(name.to_owned());
    assert_eq!(remote().await, None);
    let add = |name: &str| {
        let url = format!("https://github.test/{name}/api.git");
        git(&path, &["remote", "add", name, &url]);
    };
    add("upstream");
    assert_eq!(remote().await, named("upstream"));
    add("fork");
    assert_eq!(remote().await, None);
    add("origin");
    assert_eq!(remote().await, named("origin"));
    git(&path, &["config", "branch.main.remote", "fork"]);
    git(&path, &["config", "branch.main.merge", "refs/heads/main"]);
    assert_eq!(remote().await, named("fork"));
    // A default branch that follows a branch here follows no remote.
    git(&path, &["config", "branch.main.remote", "."]);
    assert_eq!(remote().await, named("origin"));
}

#[tokio::test]
async fn names_are_each_read_as_one_commit_never_as_an_option() {
    let path = repository();
    let start = head(&path);
    let althar = althar();
    let asked = ["HEAD", "main", "nope", "--all", "two words", "HEAD^{tree}"];
    assert_eq!(
        althar.commits_of(&path, &asked).await,
        [Some(start.clone()), Some(start), None, None, None, None]
    );
    // None that is one name asks git nothing.
    assert_eq!(
        althar.commits_of(&path, &["two words", "a:b"]).await,
        [None, None]
    );
    // Outside a repository, none is known.
    assert_eq!(althar.commits_of(&folder(), &["HEAD"]).await, [None]);
}

#[tokio::test]
async fn a_tree_is_of_a_worktrees_files_even_before_anything_was_staged() {
    let path = folder();
    git(&path, &["init", "-q", "-b", "main"]);
    write(&path.join("new.txt"), "new\n");
    let tree = althar().tree_of(&path).await.expect("a tree");
    assert_eq!(git(&path, &["ls-tree", "--name-only", &tree]), "new.txt");
    // The worktree's own staging is as it was: nothing.
    assert_eq!(git(&path, &["ls-files"]), "");
}

fn written_at(file: &Path, at: SystemTime) {
    fs::File::options()
        .write(true)
        .open(file)
        .and_then(|file| file.set_modified(at))
        .expect("its time set");
}

// A checkout and an edit just after it, in the same tick of the disk's clock, to a file of the same size: git reads the
// file again as its index was written in that moment too. A copy of the index made later said it was unchanged. To the
// second, and to the nanosecond.
#[tokio::test]
async fn a_tree_has_an_edit_made_in_the_moment_its_index_was_written() {
    for nanoseconds in [0, 2_000_000, 2_000_100] {
        let path = repository();
        // Its times alone tell: what a change of a file's ctime would give away is left out, as git can be told to.
        git(&path, &["config", "core.trustctime", "false"]);
        let moment = SystemTime::UNIX_EPOCH + Duration::new(1_700_000_000, nanoseconds);
        let file = path.join("a.txt");
        write(&file, "one\n");
        written_at(&file, moment);
        git(&path, &["add", "a.txt"]);
        written_at(&path.join(".git").join("index"), moment);
        write(&file, "two\n");
        written_at(&file, moment);
        let althar = althar();
        for tree in [
            althar.tree_of(&path).await,
            althar.work_tree_of(&path).await,
        ] {
            let named = format!("{}:a.txt", tree.expect("a tree"));
            assert_eq!(
                git(&path, &["cat-file", "-p", &named]),
                "two",
                "{nanoseconds}"
            );
        }
    }
}

#[tokio::test]
async fn work_has_althars_own_folder_as_its_head_does() {
    let path = repository();
    let althar = althar();
    // What the repository tracks there stays as its head has it; what the lead added or changed there doesn't count.
    let own = path.join(".althar");
    write(&own.join("setup.md"), "Kept\n");
    git(&path, &["add", ".althar/setup.md"]);
    git(&path, &["commit", "-q", "-m", "Keep setup"]);
    let committed = git(&path, &["rev-parse", "HEAD^{tree}"]);
    assert_eq!(althar.work_tree_of(&path).await, Ok(committed.clone()));
    write(&own.join("shots").join("welcome.png"), "a picture\n");
    write(&own.join("setup.md"), "Changed\n");
    git(&path, &["add", ".althar/setup.md"]);
    assert_eq!(althar.work_tree_of(&path).await, Ok(committed.clone()));
    let whole = althar.tree_of(&path).await.expect("a tree");
    assert_ne!(whole, committed);
    assert!(althar.same_work(&path, &whole, &committed).await);
    // The rest of the work counts as ever, staged or not.
    write(&path.join("new.txt"), "new\n");
    let work = althar.work_tree_of(&path).await.expect("a tree");
    assert!(git(&path, &["ls-tree", "--name-only", &work]).contains("new.txt"));
    assert!(!althar.same_work(&path, &work, &committed).await);
    // The person's own staging is as it was.
    assert!(git(&path, &["diff", "--cached", "--name-only"]).contains(".althar/setup.md"));
}

#[tokio::test]
async fn work_never_reads_a_repository_left_in_althars_own_folder() {
    let path = repository();
    let committed = git(&path, &["rev-parse", "HEAD^{tree}"]);
    let clone = path.join(".althar").join("scratch").join("clone");
    write(&clone.join("notes.md"), "A clone to read\n");
    git(&clone, &["init", "-q"]);
    assert_eq!(althar().work_tree_of(&path).await, Ok(committed));
}

#[tokio::test]
async fn work_differs_where_a_submodules_commit_does_whatever_a_diff_skips() {
    let path = repository();
    git(&path, &["config", "diff.ignoreSubmodules", "all"]);
    let at = |digit: &str| {
        let entry = format!("160000,{},vendor", digit.repeat(40));
        git(&path, &["update-index", "--add", "--cacheinfo", &entry]);
        git(&path, &["write-tree"])
    };
    let (one, other) = (at("1"), at("2"));
    let althar = althar();
    assert!(!althar.same_work(&path, &one, &other).await);
    // Althar's own folder aside, the same submodule commit is the same work.
    write(
        &path.join(".althar").join("shots").join("welcome.png"),
        "a picture\n",
    );
    git(&path, &["add", ".althar"]);
    let shot = git(&path, &["write-tree"]);
    assert_ne!(shot, other);
    assert!(althar.same_work(&path, &shot, &other).await);
    assert!(!althar.same_work(&path, &shot, &one).await);
    // Where git can't tell, never the same.
    assert!(!althar.same_work(&path, "nope", "nope").await);
}

#[tokio::test]
async fn an_index_stamp_changes_as_it_stages_in_a_linked_worktree_too() {
    let path = repository();
    let althar = althar();
    let place = folder();
    let linked = place.join("linked");
    git(
        &path,
        &["worktree", "add", "-q", "-b", "other", text(&linked)],
    );
    let before = althar.index_stamp(&linked).await;
    assert_ne!(before, "");
    write(&linked.join("more.txt"), "more\n");
    git(&linked, &["add", "more.txt"]);
    assert_ne!(althar.index_stamp(&linked).await, before);
    assert_ne!(althar.index_stamp(&path).await, "");
    assert_eq!(althar.index_stamp(&folder()).await, "");
}

#[tokio::test]
async fn an_outcome_is_an_exit_code_and_output_and_128_where_git_couldnt_start() {
    let path = repository();
    let start = head(&path);
    let althar = althar();
    assert_eq!(
        althar.outcome(&path, ["rev-parse", "HEAD"]).await,
        Outcome {
            code: 0,
            stdout: start.clone()
        }
    );
    let nobody = "0".repeat(40);
    let args = ["merge-base", "--is-ancestor", &start, &nobody];
    assert_eq!(althar.outcome(&path, args).await.code, 128);
    let args = ["config", "--get", "no.such"];
    assert_eq!(althar.outcome(&path, args).await.code, 1);
    let gone = path.join("gone");
    assert_eq!(althar.outcome(&gone, ["status"]).await.code, 128);
}

#[tokio::test]
async fn a_branch_is_fetched_by_url_into_a_ref_here_signed_in_or_not() {
    let remote = repository();
    let start = head(&remote);
    let path = repository();
    let althar = althar();
    let signed = Target {
        url: text(&remote).to_owned(),
        header: Some("Authorization: Basic eDp5".to_owned()),
    };
    let fetched = althar.fetch_into(&path, &signed, "main", "refs/althar/base/main");
    assert_eq!(fetched.await.as_ref(), Some(&start));
    assert_eq!(git(&path, &["rev-parse", "refs/althar/base/main"]), start);
    let unsigned = Target::unsigned(text(&remote));
    let fetched = althar.fetch_into(&path, &unsigned, "main", "refs/althar/other");
    assert_eq!(fetched.await, Some(start));
    let fetched = althar.fetch_into(&path, &signed, "nope", "refs/althar/nope");
    assert_eq!(fetched.await, None);
    // Nothing of a fetch is left where the person's own would be.
    assert!(!path.join(".git").join("FETCH_HEAD").exists());
}

#[tokio::test]
async fn a_computer_with_no_git_is_said_and_a_folder_that_is_gone_isnt_that() {
    let folder = folder();
    let nowhere = text(&folder.join("nothing")).to_owned();
    let env = Variables::from([("PATH".to_owned(), nowhere)]);
    let missing = althar()
        .git_with(env, &folder, ["init"])
        .await
        .expect_err("no git");
    assert_eq!(missing.missing, Some(System::here()));
    assert!(!missing.gone);
    let gone = althar()
        .git(&folder.join("gone"), ["status"])
        .await
        .expect_err("no folder");
    assert_eq!(gone.missing, None);
    assert!(gone.gone);
}

#[test]
fn a_computer_has_no_git_where_none_starts_or_a_macs_stands_for_tools_it_lacks() {
    let none = Ending {
        start_code: Some("ENOENT"),
        stderr: "",
    };
    let said = |stderr| Ending {
        start_code: None,
        stderr,
    };
    for system in [System::Macos, System::Windows, System::Linux] {
        assert_eq!(no_git(none, true, system), Some(system));
        assert_eq!(no_git(none, false, system), None);
    }
    let stub = said("xcode-select: note: No developer tools were found, requesting install.");
    let updated =
        said("xcrun: error: invalid active developer path (/Library/Developer/CommandLineTools)");
    assert_eq!(no_git(stub, true, System::Macos), Some(System::Macos));
    assert_eq!(no_git(updated, true, System::Macos), Some(System::Macos));
    assert_eq!(no_git(stub, true, System::Linux), None);
    let other = said("fatal: not a git repository");
    assert_eq!(no_git(other, true, System::Macos), None);
}

/// Every other command of Althar's on real repositories: a remote's branches read, pushed to, cloned.
#[tokio::test]
async fn reads_clones_and_pushes_to_a_remote_by_url() {
    use althar_git::remotes::{BranchOn, Head, IN_TARGET, PUSHED, Push};
    assert_eq!(IN_TARGET, "refs/althar/in-target/");
    let althar = althar();
    let seed = repository();
    let place = folder();
    let bare = place.join("bare.git");
    git(&place, &["clone", "-q", "--bare", text(&seed), "bare.git"]);
    let start = head(&seed);
    let target = Target::unsigned(text(&bare));
    althar
        .clone_into(&place, "clone", &target)
        .await
        .expect("a clone");
    let clone = place.join("clone");
    assert_eq!(althar.current_branch(&clone).await.as_deref(), Some("main"));
    assert_eq!(althar.remote_has_refs(&clone, &target).await, Ok(true));
    let one = |name: &str, commit: &str| Head {
        name: name.to_owned(),
        commit: commit.to_owned(),
    };
    assert_eq!(
        althar.remote_heads(&clone, &target).await,
        Some(vec![one("main", &start)])
    );
    git(&clone, &["config", "user.name", "Test"]);
    git(&clone, &["config", "user.email", "test@althar.test"]);
    let next = crate::support::commit(&clone, "next.txt");
    althar
        .push_to(&clone, &target, "task", Push::default())
        .await
        .expect("pushed");
    assert_eq!(git(&clone, &["rev-parse", &format!("{PUSHED}task")]), next);
    assert_eq!(
        althar.branch_on(&clone, &target, "task").await,
        BranchOn::At(next.clone())
    );
    assert_eq!(
        althar.branch_on(&clone, &target, "nope").await,
        BranchOn::NotThere
    );
    let away = Target::unsigned(text(&place.join("nowhere")));
    assert_eq!(
        althar.branch_on(&clone, &away, "task").await,
        BranchOn::Unasked
    );
    assert_eq!(althar.remote_heads(&clone, &away).await, None);
    assert_eq!(
        althar.remote_tip(&clone, &target, "task").await,
        Some(next.clone())
    );
    // A lease on what isn't there any more replaces nothing; on what is, it does.
    let lease = |lease| Push {
        commit: Some(&start),
        lease: Some(lease),
        onto: Some("task"),
    };
    althar
        .push_to(&clone, &target, "main", lease(&start))
        .await
        .expect_err("stale");
    althar
        .push_to(&clone, &target, "main", lease(&next))
        .await
        .expect("replaced");
    assert_eq!(
        althar.remote_tip(&clone, &target, "task").await,
        Some(start)
    );
    assert!(althar.fetch_branch(&clone, "task", "origin").await);
    assert!(!althar.fetch_branch(&clone, "nope", "origin").await);
    assert!(althar.fetch_remote(&clone, "origin").await);
    assert_eq!(
        althar.remote_branches(&clone, "origin", "main").await,
        ["main", "task"]
    );
    assert!(
        althar
            .fetch_specs(&clone, &target, &["+refs/heads/*:refs/althar/all/*"])
            .await
    );
    assert!(!clone.join(".git").join("FETCH_HEAD").exists());
}

#[tokio::test]
async fn worktrees_are_added_put_back_and_repaired() {
    let althar = althar();
    let path = repository();
    let start = head(&path);
    let place = folder();
    let (task, copy) = (place.join("task"), place.join("copy"));
    althar
        .add_worktree(&path, &task, "task", "main")
        .await
        .expect("added");
    althar
        .add_detached_worktree(&path, &copy, &start)
        .await
        .expect("added");
    assert_eq!(althar.current_branch(&task).await.as_deref(), Some("task"));
    assert_eq!(althar.current_branch(&copy).await, None);
    for gone in [&task, &copy] {
        fs::remove_dir_all(gone).expect("removed");
    }
    althar
        .restore_worktree(&path, &task, "task")
        .await
        .expect("back");
    althar
        .restore_detached_worktree(&path, &copy, &start)
        .await
        .expect("back");
    let moved = place.join("moved");
    fs::rename(&task, &moved).expect("moved");
    let said = althar
        .repair_worktree(&path, &moved)
        .await
        .expect("repaired");
    assert!(said.contains("repair:"), "{said}");
    assert_eq!(althar.top_level(&moved).await.ok(), {
        let shown = git(&moved, &["rev-parse", "--show-toplevel"]);
        Some(shown)
    });
}

#[tokio::test]
async fn a_new_repository_starts_with_the_persons_commit_or_althars_never_signed() {
    let path = folder();
    let env = environment();
    // Git may make up someone from the computer's own names; told not to, it knows no one.
    git(&path, &["init", "-q", "-b", "main"]);
    git(&path, &["config", "user.useConfigOnly", "true"]);
    git(&path, &["config", "commit.gpgsign", "true"]);
    althar().start_repository(&path).await.expect("started");
    let shown = ["log", "-1", "--format=%an <%ae> %s|%G?"];
    assert_eq!(
        attempt(&path, &env, b"", &shown).1,
        "Althar <althar@localhost> Initial commit|N"
    );
    let theirs = folder();
    git(&theirs, &["init", "-q", "-b", "main"]);
    git(&theirs, &["config", "user.name", "Ada"]);
    git(&theirs, &["config", "user.email", "ada@pm.me"]);
    write(&theirs.join("a.txt"), "a\n");
    git(&theirs, &["add", "a.txt"]);
    althar().commit_first(&theirs).await.expect("committed");
    assert_eq!(git(&theirs, &shown), "Ada <ada@pm.me> Initial commit|N");
    assert!(althar().branch_exists(&theirs, "main").await);
}

#[tokio::test]
async fn lists_files_as_they_are_named_never_quoted() {
    let path = repository();
    let althar = althar();
    let mut names = vec!["with space.txt", "é.txt", "zz.txt"];
    if cfg!(unix) {
        names.extend(["a\nline.txt", "a\ttab \"quoted\".txt"]);
    }
    for name in &names {
        write(&path.join(name), "x\n");
    }
    names.sort_by_key(|name| name.encode_utf16().collect::<Vec<_>>());
    assert_eq!(althar.untracked_files(&path).await, Ok(owned(&names)));
    git(&path, &["add", "-A"]);
    git(&path, &["mv", "README.md", "MOVED.md"]);
    let changed = althar.changed_files(&path).await.expect("listed");
    // A move is one file gone and one new, or its new name alone, as the repository's config has it: here, renames found.
    assert!(changed.contains(&"MOVED.md".to_owned()), "{changed:?}");
    write(&path.join("new.txt"), "x\n");
    let all = althar.uncommitted_files(&path).await.expect("listed");
    assert!(all.contains(&"new.txt".to_owned()) && all.contains(&"é.txt".to_owned()));
    write(&path.join(".gitignore"), "*.log\n");
    let asked = ["a.log", "b.txt", "é.log"];
    assert_eq!(
        althar.ignored_among(&path, &asked).await,
        Ok(owned(&["a.log", "é.log"]))
    );
    assert_eq!(althar.ignored_among(&path, &["b.txt"]).await, Ok(vec![]));
    assert_eq!(althar.ignored_among::<&str>(&path, &[]).await, Ok(vec![]));
    althar
        .ignored_among(&folder(), &asked)
        .await
        .expect_err("no repository");
}

fn owned(all: &[&str]) -> Vec<String> {
    all.iter().map(|one| (*one).to_owned()).collect()
}

// Linux's file systems keep any bytes as a name; macOS and Windows refuse one that isn't text.
#[tokio::test]
#[cfg(target_os = "linux")]
async fn a_path_that_isnt_utf8_reads_as_the_typescript_reads_it() {
    use std::os::unix::ffi::OsStrExt as _;
    let path = repository();
    write(
        &path.join(std::ffi::OsStr::from_bytes(b"caf\xE9.txt")),
        "x\n",
    );
    let read = Ok(owned(&["caf\u{FFFD}.txt"]));
    assert_eq!(althar().untracked_files(&path).await, read);
}

#[tokio::test]
async fn a_blob_comes_whole_as_base64_and_text_exactly() {
    let path = repository();
    let bytes = [0u8, 159, 146, 150, 10, 13, 10];
    let blob = git_reading(&path, &bytes, &["hash-object", "-w", "--stdin"]);
    let althar = althar();
    let read = althar.blob_base64(&path, &blob, Some(4)).await;
    assert_eq!(read, Ok("AJ+SlgoNCg==".to_owned()));
    let text = git_reading(&path, b"  two\n\n", &["hash-object", "-w", "--stdin"]);
    assert_eq!(
        althar.exactly(&path, ["cat-file", "blob", &text]).await,
        Ok("  two\n\n".to_owned())
    );
    let failed = althar
        .blob_base64(&path, "nope", None)
        .await
        .expect_err("no such blob");
    assert_eq!(failed.stderr, "fatal: Not a valid object name nope");
    assert_eq!(failed.code, None);
}
