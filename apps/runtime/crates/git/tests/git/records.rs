//! What the runtime reads of a repository by itself (packages/runtime/tests/kit/git/gitRecords.test.ts): a commit's record
//! exactly as git keeps it, even one git wrote oddly; what a worktree holds before anything was ever staged in it; and the
//! default branch where no remote says. Its cases of a fetch by URL and the remote work goes to say what `repositories`'
//! do.

use althar_git::commits::{CommitRecord, Signature};

use crate::support::{althar, commit_text, folder, git, git_reading, head, repository, write};

/// A commit object written as given, whether or not git would make one so: as an older git, or another tool, may have.
fn written(cwd: &std::path::Path, text: impl AsRef<[u8]>) -> String {
    let args = [
        "hash-object",
        "-t",
        "commit",
        "-w",
        "--literally",
        "--stdin",
    ];
    git_reading(cwd, text.as_ref(), &args)
}

const AUTHOR: &str = "author Ada Lovelace <ada@althar.test> 1760000000 +0200";
const COMMITTER: &str = "committer Grace Hopper <grace@althar.test> 1760000100 -0130";

fn who(name: &str, email: &str, date: &str) -> Signature {
    Signature {
        name: name.to_owned(),
        email: email.to_owned(),
        date: date.to_owned(),
    }
}

fn ada() -> Signature {
    who("Ada Lovelace", "ada@althar.test", "1760000000 +0200")
}

fn grace() -> Signature {
    who("Grace Hopper", "grace@althar.test", "1760000100 -0130")
}

#[tokio::test]
async fn a_commits_record_is_read_as_git_keeps_it_with_what_making_it_again_would_lose() {
    let path = repository();
    let althar = althar();
    let tree = git(&path, &["rev-parse", "HEAD^{tree}"]);
    let start = head(&path);
    let plain = althar.commit_record(&path, &start).await.expect("read");
    assert_eq!(
        (plain.tree.as_str(), plain.message.as_str()),
        (&*tree, "Start\n")
    );
    assert_eq!(
        (plain.author.name.as_str(), plain.keeps, plain.signed),
        ("Test", false, false)
    );

    // Its message in Latin-1, as git keeps it: read here as UTF-8, so making it again would change it.
    let headers = format!("tree {tree}\nparent {start}\n{AUTHOR}\n{COMMITTER}\n");
    let latin = [headers.as_bytes(), b"encoding ISO-8859-1\n\nCaf\xE9\n"].concat();
    let latin = written(&path, latin);
    assert_eq!(
        althar.commit_record(&path, &latin).await,
        Ok(CommitRecord {
            tree: tree.clone(),
            parents: vec![start.clone()],
            author: ada(),
            committer: grace(),
            message: "Caf\u{FFFD}\n".to_owned(),
            keeps: true,
            signed: false,
        })
    );

    // One that names UTF-8, however it spells it, loses nothing.
    for encoding in ["UTF-8", "utf8"] {
        let named = written(&path, format!("{headers}encoding {encoding}\n\nCafé\n"));
        let record = althar.commit_record(&path, &named).await.expect("read");
        assert!(!record.keeps, "{encoding}");
        assert_eq!(record.message, "Café\n");
    }

    // A merge of a signed tag carries the tag in it, which a commit made again wouldn't.
    let side = written(&path, format!("{headers}\nSide\n"));
    let merged = written(
        &path,
        format!(
            "tree {tree}\nparent {start}\nparent {side}\n{AUTHOR}\n{COMMITTER}\nmergetag object {side}\n type commit\n \
             tag v1.0\n tagger Ada Lovelace <ada@althar.test> 1760000000 +0200\n \n Version one\n\nMerge tag 'v1.0'\n"
        ),
    );
    let record = althar.commit_record(&path, &merged).await.expect("read");
    assert_eq!(record.parents, [start, side]);
    assert_eq!((record.keeps, record.signed), (true, false));
    assert_eq!(record.message, "Merge tag 'v1.0'\n");

    // One signed says so.
    let signature = "gpgsig -----BEGIN PGP SIGNATURE-----\n \n -----END PGP SIGNATURE-----\n";
    let signed = written(&path, format!("{headers}{signature}\nSigned\n"));
    let record = althar.commit_record(&path, &signed).await.expect("read");
    assert_eq!((record.keeps, record.signed), (false, true));
    assert_eq!(record.message, "Signed\n");
}

#[tokio::test]
async fn a_commits_record_has_no_message_where_it_has_none_and_is_refused_where_it_cant_be_read() {
    let path = repository();
    let althar = althar();
    let tree = git(&path, &["rev-parse", "HEAD^{tree}"]);

    // No line between its headers and a message: it has none.
    let bare = written(&path, format!("tree {tree}\n{AUTHOR}\n{COMMITTER}\n"));
    assert_eq!(
        althar.commit_record(&path, &bare).await,
        Ok(CommitRecord {
            tree: tree.clone(),
            parents: vec![],
            author: ada(),
            committer: grace(),
            message: String::new(),
            keeps: false,
            signed: false,
        })
    );

    // Its author without an address, or no author, committer or tree at all: nothing to make it again from.
    for text in [
        format!("tree {tree}\nauthor Ada Lovelace\n{COMMITTER}\n\nStart\n"),
        format!(
            "tree {tree}\n{AUTHOR}\ncommitter Grace Hopper <grace@althar.test> yesterday\n\nStart\n"
        ),
        format!("tree {tree}\n{COMMITTER}\n\nStart\n"),
        format!("tree {tree}\n{AUTHOR}\n\nStart\n"),
        format!("{AUTHOR}\n{COMMITTER}\n\nStart\n"),
    ] {
        let commit = written(&path, &text);
        let refused = althar.commit_record(&path, &commit).await;
        let refused = refused.expect_err("not read");
        assert_eq!(refused.stderr, "A commit git could not be read.", "{text}");
        assert_eq!(refused.args, ["cat-file", "commit", &commit]);
    }
}

#[tokio::test]
async fn a_commit_is_made_again_with_its_people_and_times_kept() {
    let path = repository();
    let althar = althar();
    let headers = {
        let tree = git(&path, &["rev-parse", "HEAD^{tree}"]);
        format!(
            "tree {tree}\nparent {}\n{AUTHOR}\n{COMMITTER}\n",
            head(&path)
        )
    };
    let first = written(&path, format!("{headers}\nFirst\n"));
    let record = althar.commit_record(&path, &first).await.expect("read");
    let parents: Vec<&str> = record.parents.iter().map(String::as_str).collect();
    // The same again is the same commit; with other words, only those differ.
    let again = althar.recommit(&path, &record, &parents, "First\n", false);
    assert_eq!(again.await, Ok(first.clone()));
    let reworded = althar.recommit(&path, &record, &parents, "# Second\n\n", false);
    let reworded = reworded.await.expect("made");
    let read = althar.commit_record(&path, &reworded).await.expect("read");
    assert_eq!(
        read,
        CommitRecord {
            message: "# Second\n\n".to_owned(),
            ..record
        }
    );
    // A snapshot of a tree is Althar's, on no branch.
    let snapshot = althar
        .commit_tree(&path, &read.tree, &[&first], "Snapshot")
        .await
        .expect("made");
    let read = althar.commit_record(&path, &snapshot).await.expect("read");
    assert_eq!(read.author.email, "althar@localhost");
    assert_eq!(read.parents, [first]);
    assert!(!althar.on_head(&path, &snapshot).await);
    assert!(!althar.signs_commits(&path).await);
    git(&path, &["config", "commit.gpgSign", "yes"]);
    assert!(althar.signs_commits(&path).await);
}

#[tokio::test]
async fn a_patchs_identity_is_by_its_text_whitespace_too() {
    let path = repository();
    let althar = althar();
    let start = head(&path);
    let one = commit_text(&path, "a.txt", "a b\n", "One");
    git(&path, &["reset", "-q", "--hard", &start]);
    let other = commit_text(&path, "a.txt", "ab\n", "Other");
    git(&path, &["reset", "-q", "--hard", &start]);
    write(&path.join("b.txt"), "b\n");
    git(&path, &["add", "."]);
    git(&path, &["commit", "-q", "-m", "Between"]);
    git(&path, &["cherry-pick", &one]);
    let copy = head(&path);
    let ids = althar
        .patch_ids_of(&path, &[&one, &other, &copy])
        .await
        .expect("read");
    assert_eq!(ids.len(), 3);
    assert_eq!(ids[&one], ids[&copy]);
    assert_ne!(ids[&one], ids[&other]);
    assert!(
        althar
            .patch_ids_of(&path, &[])
            .await
            .expect("none")
            .is_empty()
    );
}

#[tokio::test]
async fn a_worktrees_tree_is_what_it_holds_where_nothing_was_ever_staged() {
    let path = folder();
    git(&path, &["init", "-q", "-b", "main"]);
    write(&path.join("README.md"), "# New\n");
    write(&path.join("notes.txt"), "Not committed yet.\n");
    // A new repository has no index until something is staged.
    let index = path.join(".git").join("index");
    assert!(!index.exists());
    let tree = althar().tree_of(&path).await.expect("a tree");
    assert!(!index.exists());
    git(&path, &["add", "-A"]);
    assert_eq!(tree, git(&path, &["write-tree"]));
    assert_eq!(
        git(&path, &["ls-tree", "--name-only", &tree]),
        "README.md\nnotes.txt"
    );
}

#[tokio::test]
async fn the_default_branch_is_the_first_usual_name_where_no_remote_says() {
    let path = repository();
    let althar = althar();
    git(&path, &["branch", "-m", "main", "trunk"]);
    git(&path, &["branch", "develop"]);
    // Neither main nor master: trunk comes before develop.
    assert_eq!(althar.default_branch(&path, "origin").await, "trunk");
    git(&path, &["branch", "-m", "trunk", "feature"]);
    assert_eq!(althar.default_branch(&path, "origin").await, "develop");
    git(&path, &["branch", "-D", "develop"]);
    // None of them: main, never the feature branch that happens to be checked out.
    assert_eq!(althar.default_branch(&path, "origin").await, "main");
}
