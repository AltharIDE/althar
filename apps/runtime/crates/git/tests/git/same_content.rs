//! Whether a branch holds a pull request's work on another history, told by trees and patches, never by commits' ids
//! (packages/runtime/tests/kit/git/sameContent.test.ts). Only where its own commits come after all the copies can a plain
//! push carry it.

use althar_git::same_content::SameWork;

use crate::support::{Folder, althar, commit_text, git, head, repository};

/// A pull request's branch, two commits on main, and main, moved on by someone else's change since.
struct Parted {
    cwd: Folder,
    a: String,
    b: String,
    main: String,
}

fn parted() -> Parted {
    let cwd = repository();
    let base = head(&cwd);
    git(&cwd, &["checkout", "-q", "-b", "theirs"]);
    let a = commit_text(&cwd, "a.txt", "a\n", "A");
    let b = commit_text(&cwd, "b.txt", "CPU load\n", "B");
    git(&cwd, &["checkout", "-q", "-B", "main", &base]);
    let main = commit_text(&cwd, "main.txt", "main\n", "Someone else’s");
    Parted { cwd, a, b, main }
}

/// A commit picked, or one of a branch's own.
enum Step<'a> {
    Pick(&'a str),
    Own(&'a str),
}
use Step::{Own, Pick};

/// A branch from main of these commits in order.
fn picked(at: &Parted, steps: &[Step<'_>]) -> Vec<String> {
    let cwd = &at.cwd;
    git(cwd, &["checkout", "-q", "-B", "mine", &at.main]);
    let make = |step: &Step<'_>| match step {
        Pick(commit) => {
            git(cwd, &["cherry-pick", commit]);
            head(cwd)
        }
        Own(name) => commit_text(cwd, &format!("{name}.txt"), &format!("{name}\n"), name),
    };
    steps.iter().map(make).collect()
}

#[tokio::test]
async fn is_the_commit_whose_tree_is_the_pull_requests_its_own_commits_after_it() {
    let at = parted();
    let (cwd, tree) = (&at.cwd, format!("{}^{{tree}}", at.b));
    git(cwd, &["checkout", "-q", "-B", "mine", &at.main]);
    let squash = git(
        cwd,
        &["commit-tree", &tree, "-p", &at.main, "-m", "Squashed"],
    );
    git(cwd, &["reset", "-q", "--hard", &squash]);
    let c = commit_text(cwd, "c.txt", "c\n", "C");
    assert_eq!(
        althar().same_work_on(cwd, &at.b, "HEAD", &[]).await,
        Some(SameWork {
            from: squash,
            after: vec![c]
        })
    );
}

#[tokio::test]
async fn is_its_copies_of_each_of_the_pull_requests_commits_and_only_its_own_after_them_goes() {
    let at = parted();
    let cwd = &at.cwd;
    let made = picked(&at, &[Pick(&at.a), Pick(&at.b), Own("c")]);
    let althar = althar();
    assert_eq!(
        althar.same_work_on(cwd, &at.b, "HEAD", &[&at.main]).await,
        Some(SameWork {
            from: made[1].clone(),
            after: vec![made[2].clone()]
        })
    );
    // Made again on the pull request: one commit past it, with C's file and what the pull request had.
    let onto = althar.made_onto(cwd, &at.b, "HEAD", &[&at.main]).await;
    let onto = onto.expect("made again");
    assert_eq!(onto.after, [made[2].clone()]);
    assert_eq!(git(cwd, &["rev-parse", &format!("{}^", onto.made)]), at.b);
    assert_eq!(
        git(cwd, &["ls-tree", "--name-only", &onto.made]),
        "README.md\na.txt\nb.txt\nc.txt"
    );
}

async fn is_parted(at: &Parted) {
    let althar = althar();
    let (cwd, tips) = (&at.cwd, [at.main.as_str()]);
    assert_eq!(althar.same_work_on(cwd, &at.b, "HEAD", &tips).await, None);
    assert_eq!(althar.made_onto(cwd, &at.b, "HEAD", &tips).await, None);
}

#[tokio::test]
async fn isnt_where_a_commit_of_its_own_sits_among_the_copies() {
    let at = parted();
    picked(&at, &[Pick(&at.a), Own("x"), Pick(&at.b)]);
    is_parted(&at).await;
}

#[tokio::test]
async fn isnt_where_a_copy_differs_in_its_whitespace_alone() {
    let at = parted();
    let cwd = &at.cwd;
    picked(&at, &[Pick(&at.a)]);
    commit_text(cwd, "b.txt", "CPUload\n", "B");
    commit_text(cwd, "c.txt", "c\n", "C");
    // Git counts it a copy…
    let parted = format!("{}...HEAD", at.b);
    let not = format!("^{}", at.main);
    let marked = git(
        cwd,
        &[
            "rev-list",
            "--right-only",
            "--cherry-mark",
            "--no-merges",
            &parted,
            &not,
        ],
    );
    let marks: Vec<&str> = marked.lines().map(|row| &row[..1]).collect();
    assert_eq!(marks, ["+", "=", "="]);
    // …but its files aren't the pull request's: parted, never made again over it.
    is_parted(&at).await;
}

#[tokio::test]
async fn isnt_where_a_commit_of_the_pull_requests_has_no_copy_nor_where_its_head_is_in_the_history()
{
    let at = parted();
    picked(&at, &[Pick(&at.a), Own("c")]);
    is_parted(&at).await;
    git(&at.cwd, &["checkout", "-q", "-B", "mine", &at.b]);
    commit_text(&at.cwd, "c.txt", "c\n", "C");
    is_parted(&at).await;
}
