//! What a worktree's refs stand on, so the commits read for each worktree on every read come from git only when its refs
//! moved (packages/runtime/tests/kit/git/refStamps.test.ts).

use std::fs;

use althar_git::ref_stamps::ref_stamp;

use crate::support::{althar, commit, folder, git, head, repository, text, write};

#[test]
fn a_stamp_holds_while_nothing_moves_and_changes_as_refs_do() {
    let cwd = repository();
    let stamp = || ref_stamp(&cwd, &["HEAD", "main", "origin/main"]);
    let first = stamp();
    assert!(first.is_some());
    assert_eq!(stamp(), first);
    commit(&cwd, "one.txt");
    let committed = stamp();
    assert_ne!(committed, first);
    git(&cwd, &["branch", "other"]);
    // A branch not asked about leaves it as it was.
    assert_eq!(stamp(), committed);
    git(&cwd, &["switch", "-q", "other"]);
    let switched = stamp();
    assert_ne!(switched, committed);
    git(&cwd, &["pack-refs", "--all"]);
    assert_ne!(stamp(), switched);
}

#[test]
fn a_stamp_moves_with_a_linked_worktrees_head_and_with_the_objects_a_commit_could_be_among() {
    let cwd = repository();
    let place = folder();
    let linked = place.join("work");
    let add = ["worktree", "add", "-q", "-b", "althar/retry", text(&linked)];
    git(&cwd, &add);
    let before = ref_stamp(&linked, &["HEAD", "main"]);
    assert!(before.is_some());
    commit(&linked, "retry.ts");
    assert_ne!(ref_stamp(&linked, &["HEAD", "main"]), before);
    // A commit by its id, made elsewhere and fetched: the objects it is among moved.
    let other = repository();
    let theirs = commit(&other, "theirs.txt");
    let missing = ref_stamp(&cwd, &[&theirs]);
    git(&cwd, &["fetch", "-q", text(&other), "main"]);
    assert_ne!(ref_stamp(&cwd, &[&theirs]), missing);
}

#[test]
fn there_is_no_stamp_for_what_it_cannot_tell() {
    let cwd = repository();
    for name in ["HEAD~1", "../main", "/main", "a b"] {
        assert_eq!(ref_stamp(&cwd, &[name]), None, "{name}");
    }
    assert_eq!(ref_stamp(&folder(), &["HEAD"]), None);
    // Nor for refs that follow one another round and round, nor where objects are borrowed.
    write(&cwd.join(".git").join("LOOP"), "ref: LOOP\n");
    assert!(ref_stamp(&cwd, &["LOOP"]).is_some());
    let borrowed = cwd.join(".git").join("objects").join("info");
    write(&borrowed.join("alternates"), "/elsewhere\n");
    assert_eq!(ref_stamp(&cwd, &["HEAD"]), None);
}

#[tokio::test]
async fn the_commits_named_are_what_git_says_now() {
    let cwd = repository();
    let start = head(&cwd);
    let althar = althar();
    let names = ["HEAD", "main", "nope"];
    let of = |commit: &String| vec![Some(commit.clone()), Some(commit.clone()), None];
    let (both, again) = tokio::join!(
        althar.commits_of(&cwd, &names),
        althar.commits_of(&cwd, &names)
    );
    assert_eq!(both, of(&start));
    assert_eq!(again, both);
    let next = commit(&cwd, "two.txt");
    assert_eq!(althar.commits_of(&cwd, &names).await, of(&next));
    git(&cwd, &["reset", "-q", "--hard", &start]);
    assert_eq!(althar.commits_of(&cwd, &names).await, of(&start));
}

#[tokio::test]
async fn the_commits_named_are_asked_of_git_again_after_it_failed() {
    let cwd = repository();
    let start = head(&cwd);
    let althar = althar();
    let config = cwd.join(".git").join("config");
    let kept = fs::read(&config).expect("its config");
    let before = ref_stamp(&cwd, &["HEAD", "main"]);
    // Git can't read the repository for now, as for one that timed out or couldn't start: it fails, and says nothing of
    // the refs.
    write(&config, "[core\n");
    let names = ["HEAD", "main"];
    assert_eq!(althar.commits_of(&cwd, &names).await, [None, None]);
    write(&config, kept);
    assert_eq!(ref_stamp(&cwd, &names), before);
    assert_eq!(
        althar.commits_of(&cwd, &names).await,
        [Some(start.clone()), Some(start)]
    );
}
