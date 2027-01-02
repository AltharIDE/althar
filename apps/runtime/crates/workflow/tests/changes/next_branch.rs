//! A worktree's move onto its next pull request's branch: made off to the side, so its folder and its branch stay as they were
//! whatever stops it, and recorded where a stop came between git's switch and the record.

use std::path::PathBuf;

use althar_kit::errors::{ErrorCode, OpenRefusal};
use althar_rt_workflow::failed::Failed;
use serde_json::json;

use crate::merged::id;
use crate::opening::{BRANCH, NEXT, ON, Ready};
use crate::pushing::head;
use crate::waiting::{commit, git};

impl Ready {
    fn on(&self) -> String {
        git(&self.work, &["rev-parse", "--abbrev-ref", "HEAD"])
    }

    fn asides(&self) -> PathBuf {
        self.work.join(".git/althar-moving")
    }

    /// How the folder stands, with each branch it was ever on: a move that doesn't go through leaves all of it.
    fn standing(&self) -> [String; 5] {
        let refs = "--format=%(refname) %(objectname)";
        let aside = std::fs::read_dir(self.asides()).map_or(0, Iterator::count);
        [
            self.on(),
            git(&self.work, &["reflog", "show", "--format=%H %gs", "HEAD"]),
            git(&self.work, &["status", "--porcelain"]),
            git(
                &self.work,
                &["for-each-ref", refs, "refs/heads", "refs/althar/switching"],
            ),
            aside.to_string(),
        ]
    }

    /// Main on the host goes on, with a file in someone's words.
    fn main_moves(&self, file: &str, words: &str) {
        let theirs = tempfile::tempdir().unwrap();
        let from = self.remote.to_str().unwrap();
        git(theirs.path(), &["clone", "-q", from, "."]);
        commit(theirs.path(), file, words);
        git(theirs.path(), &["push", "-q", "origin", "main"]);
    }

    /// Its lead brings main in as the host has it.
    fn fetches_main(&self) {
        let from = self.remote.to_str().unwrap();
        git(&self.work, &["fetch", "-q", from, "main"]);
    }

    /// Its next branch, made with its commits as a move makes it, and marked: a stop came before its record.
    pub fn cut_short(&self) -> String {
        self.fetches_main();
        let [base, source] = ["FETCH_HEAD", BRANCH].map(|name| head(&self.work, name));
        git(&self.work, &["checkout", "-q", "-b", NEXT, &base]);
        let range = format!("{}..{source}", self.there(BRANCH));
        git(&self.work, &["cherry-pick", &range]);
        let made = head(&self.work, "HEAD");
        let to = json!({
            "source": source, "made": made, "base": base, "follows": self.opened()[0].url, "commits": 2,
        });
        let (tree, words) = (format!("{made}^{{tree}}"), to.to_string());
        let mark = [
            "commit-tree",
            "-p",
            &made,
            "-p",
            &source,
            "-m",
            &words,
            &tree,
        ];
        let mark = git(&self.work, &mark);
        let named = format!("refs/althar/switching/{}/{NEXT}", id("ws", 1));
        git(&self.work, &["update-ref", &named, &mark]);
        made
    }

    pub fn is_on(&self, branch: &str) {
        assert_eq!(self.on(), branch);
        assert_eq!(self.stage.one::<String>(ON), branch);
        assert_eq!(self.left_marked(), "");
    }

    /// The files a refusal names, for a conflict with the default branch.
    async fn conflicts(&self) -> String {
        match self.refused().await {
            ErrorCode::NoChangeToOpen {
                why: OpenRefusal::Conflicts,
                files,
                ..
            } => files.unwrap_or_default(),
            other => panic!("another refusal: {other:?}"),
        }
    }

    /// Where the refusal says the folder is.
    async fn elsewhere(&self) -> Option<String> {
        match self.refused().await {
            ErrorCode::NoChangeToOpen {
                why: OpenRefusal::Elsewhere,
                on,
                ..
            } => on,
            other => panic!("another refusal: {other:?}"),
        }
    }

    fn signs_with(&self, program: &str) {
        for set in [
            ["gpg.format", "openpgp"],
            ["gpg.program", program],
            ["commit.gpgsign", "true"],
        ] {
            git(&self.work, &["config", set[0], set[1]]);
        }
    }
}

#[tokio::test]
async fn one_whose_record_fails_goes_back_at_once_and_is_made_again() {
    let on = Ready::merged_with(&[("c.txt", "three")]).await;
    let was = head(&on.work, "HEAD");
    on.stops_at("UPDATE ON folders");
    on.open().await.unwrap_err();
    on.is_on(BRANCH);
    assert_eq!(head(&on.work, "HEAD"), was);
    assert_eq!(git(&on.work, &["branch", "--list", NEXT]), "");
    on.goes_on();
    on.open().await.unwrap();
    on.is_on(NEXT);
    assert_eq!(on.files_past_main(NEXT), ["c.txt"]);
    assert_eq!(on.opened().len(), 2);
}

/// What keeps the folder from going back is a filter of its own that fails.
#[cfg(unix)]
#[tokio::test]
async fn one_whose_record_fails_and_that_can_t_go_back_is_recorded_by_the_next_press() {
    let on = Ready::new().await;
    on.open().await.unwrap();
    on.merges(2).await;
    on.commits("c.txt", "three");
    on.main_moves("a.txt", "one, otherwise");
    // It writes main's of a file as the folder goes there, and never the old one again.
    let smudge = "sh -c 'read all; echo \"$all\"; [ \"$all\" != one ]'";
    for set in [["smudge", smudge], ["clean", "cat"], ["required", "true"]] {
        let named = format!("filter.once.{}", set[0]);
        git(&on.work, &["config", &named, set[1]]);
    }
    let attributes = on.work.join(".git/info/attributes");
    std::fs::write(attributes, "a.txt filter=once\n").unwrap();
    on.stops_at("UPDATE ON folders");
    on.open().await.unwrap_err();
    assert_eq!(on.on(), NEXT);
    assert_ne!(on.left_marked(), "");
    on.goes_on();
    on.open().await.unwrap();
    on.is_on(NEXT);
    assert_eq!(on.files_past_main(NEXT), ["c.txt"]);
    let says = "SELECT count(*) FROM record_events WHERE type = 'folder.branched' AND json_extract(payload, '$.after') IS NOT NULL";
    assert_eq!(on.stage.one::<i64>(says), 1);
}

#[tokio::test]
async fn one_that_conflicts_leaves_the_folder_as_it_was_and_opens_once_main_is_merged_in() {
    let on = Ready::new().await;
    let list = |three: &str, five: &str| format!("1\n2\n{three}\n4\n{five}\n6\n7");
    on.commits("list.txt", &list("3", "5"));
    on.open().await.unwrap();
    on.merges(2).await;
    // One whose change comes out otherwise beside main's, then one that conflicts.
    on.commits("list.txt", &list("3", "five"));
    on.commits("c.txt", "ours");
    on.main_moves("list.txt", &list("three", "5"));
    on.main_moves("c.txt", "theirs");
    let was = on.standing();
    assert_eq!(on.conflicts().await, "c.txt");
    assert_eq!(on.standing(), was);
    // As it says: the default branch merged in, then opened again. Main goes on meanwhile.
    on.fetches_main();
    let merging = ["merge", "-q", "-X", "ours", "--no-commit", "FETCH_HEAD"];
    git(&on.work, &merging);
    std::fs::write(on.work.join("c.txt"), "settled by hand").unwrap();
    git(&on.work, &["commit", "-qam", "Settled"]);
    let settled = head(&on.work, "HEAD");
    on.main_moves("c.txt", "theirs again");
    on.open().await.unwrap();
    on.is_on(NEXT);
    assert_eq!(on.there(NEXT), settled);
}

#[tokio::test]
async fn one_git_can_t_sign_or_with_a_file_in_its_way_leaves_the_folder_as_it_was() {
    let on = Ready::merged_with(&[("c.txt", "three"), ("d.txt", "four")]).await;
    // As where the person's signing key is locked.
    let gone = on.root.path().join("no-such-program");
    on.signs_with(gone.to_str().unwrap());
    let was = on.standing();
    let refused = on.open().await.unwrap_err();
    assert!(matches!(refused, Failed::Git(_)), "{refused:?}");
    assert_eq!(on.standing(), was);
    git(&on.work, &["config", "commit.gpgsign", "false"]);
    on.main_moves("notes.txt", "main's");
    std::fs::write(on.work.join("notes.txt"), "the person's").unwrap();
    let was = on.standing();
    match on.open().await.unwrap_err() {
        Failed::Git(failed) => assert!(failed.stderr.contains("notes.txt"), "{failed:?}"),
        other => panic!("another refusal: {other:?}"),
    }
    assert_eq!(on.standing(), was);
    let kept = std::fs::read_to_string(on.work.join("notes.txt")).unwrap();
    assert_eq!(kept, "the person's");
    std::fs::remove_file(on.work.join("notes.txt")).unwrap();
    on.open().await.unwrap();
    assert_eq!(on.files_past_main(NEXT), ["c.txt", "d.txt"]);
}

/// What happens meanwhile is a shell script git signs with.
#[cfg(unix)]
#[tokio::test]
async fn a_folder_that_went_to_another_branch_or_on_as_it_was_made_is_moved_nowhere() {
    use std::os::unix::fs::PermissionsExt as _;
    let on = Ready::merged_with(&[("c.txt", "three")]).await;
    let meanwhile = |does: &str| {
        let at = tempfile::tempdir_in(on.root.path()).unwrap().keep();
        let (did, signs) = (at.join("did"), at.join("signs"));
        let script = format!(
            "#!/bin/sh\ncat > /dev/null\nif [ ! -e '{did}' ]; then touch '{did}'; cd '{work}'; unset GIT_DIR GIT_INDEX_FILE GIT_WORK_TREE; {does}; fi\necho '[GNUPG:] SIG_CREATED ' >&2\necho made-up-for-a-test\n",
            did = did.display(),
            work = on.work.display(),
        );
        std::fs::write(&signs, script).unwrap();
        std::fs::set_permissions(&signs, std::fs::Permissions::from_mode(0o755)).unwrap();
        on.signs_with(signs.to_str().unwrap());
    };
    meanwhile("git checkout -q -b mine");
    assert_eq!(on.elsewhere().await.as_deref(), Some("mine"));
    assert_eq!(on.on(), "mine");
    git(&on.work, &["switch", "-q", BRANCH]);
    meanwhile("git -c commit.gpgsign=false commit -q --allow-empty -m Meanwhile");
    assert_eq!(on.why().await, OpenRefusal::Working);
    let last = git(&on.work, &["log", "-1", "--format=%s", BRANCH]);
    assert_eq!(last, "Meanwhile");
    on.is_on(BRANCH);
    assert_eq!(git(&on.work, &["branch", "--list", NEXT]), "");
}

#[tokio::test]
async fn what_a_merge_settled_by_hand_is_said_and_never_left_behind() {
    let on = Ready::new().await;
    on.open().await.unwrap();
    // Its lead merges main before its pull request does, with something of its own in the merge, and pushes none of it.
    on.main_moves("theirs.txt", "theirs");
    on.fetches_main();
    git(
        &on.work,
        &["merge", "-q", "--no-commit", "--no-ff", "FETCH_HEAD"],
    );
    std::fs::write(on.work.join("fits.txt"), "only in the merge").unwrap();
    git(&on.work, &["add", "-A"]);
    git(&on.work, &["commit", "-qm", "Merge main"]);
    on.commits("c.txt", "three");
    on.merges(2).await;
    let was = on.standing();
    assert_eq!(on.conflicts().await, "fits.txt");
    assert_eq!(on.standing(), was);
    on.fetches_main();
    git(&on.work, &["merge", "-q", "--no-edit", "FETCH_HEAD"]);
    on.open().await.unwrap();
    assert_eq!(on.files_past_main(NEXT), ["c.txt", "fits.txt"]);
}

#[tokio::test]
async fn a_merge_that_is_git_s_own_is_left_out_with_what_it_brought_of_main() {
    let on = Ready::new().await;
    on.open().await.unwrap();
    on.main_moves("theirs.txt", "theirs");
    on.fetches_main();
    git(&on.work, &["merge", "-q", "--no-edit", "FETCH_HEAD"]);
    on.commits("c.txt", "three");
    on.main_moves("theirs.txt", "theirs, otherwise");
    on.merges(2).await;
    on.open().await.unwrap();
    assert_eq!(on.files_past_main(NEXT), ["c.txt"]);
    let past = format!("main..{NEXT}");
    assert_eq!(git(&on.remote, &["rev-list", "--count", &past]), "1");
}

#[tokio::test]
async fn one_a_stop_kept_from_its_record_has_it_as_althar_starts_with_half_a_pick_of_its_lead_s() {
    let mut on = Ready::merged_with(&[("c.txt", "three"), ("d.txt", "four")]).await;
    on.cut_short();
    // Its lead commits there, then picks one of the old branch's again and is halfway through settling it.
    on.commits("e.txt", "five");
    on.commits("c.txt", "otherwise");
    let again = head(&on.work, &format!("{BRANCH}~1"));
    let picking = ["cherry-pick", &again];
    let picked = std::process::Command::new("git")
        .args(picking)
        .current_dir(&on.work)
        .output();
    assert!(!picked.unwrap().status.success());
    std::fs::write(on.work.join("c.txt"), "half settled").unwrap();
    git(&on.work, &["add", "c.txt"]);
    let [_, been, changed, ..] = on.standing();
    on.stage.starts_again().await;
    on.is_on(NEXT);
    let now = on.standing();
    assert_eq!([&now[1], &now[2]], [&been, &changed]);
    assert_eq!(git(&on.work, &["show", ":c.txt"]), "half settled");
    assert_eq!(head(&on.work, "CHERRY_PICK_HEAD"), again);
    git(&on.work, &["cherry-pick", "--abort"]);
    on.open().await.unwrap();
    assert_eq!(on.files_past_main(NEXT), ["c.txt", "d.txt", "e.txt"]);
    assert_eq!(on.opened().len(), 2);
}

#[tokio::test]
async fn one_whose_folder_never_moved_goes_with_what_was_off_to_the_side_and_marks_of_none() {
    let mut on = Ready::merged_with(&[("c.txt", "three"), ("d.txt", "four")]).await;
    let made = on.cut_short();
    git(&on.work, &["switch", "-q", BRANCH]);
    let gone = "refs/althar/switching/ws_gone/another-2";
    git(&on.work, &["update-ref", gone, &made]);
    let aside = on.asides().join(id("ws", 1));
    let adding = ["worktree", "add", "-q", "--detach"];
    let aside = ["--no-checkout", aside.to_str().unwrap(), &made];
    git(&on.work, &[&adding[..], &aside].concat());
    std::fs::create_dir(on.asides().join("half")).unwrap();
    // One of the person's own whose folder isn't there now, as on a disk that isn't plugged in, stays git's to know.
    let theirs = on.root.path().join("theirs");
    git(
        &on.work,
        &[&adding[..], &[theirs.to_str().unwrap()]].concat(),
    );
    std::fs::rename(&theirs, on.root.path().join("away")).unwrap();
    on.stage.starts_again().await;
    on.is_on(BRANCH);
    assert_eq!(on.standing()[4], "0");
    assert_eq!(git(&on.work, &["branch", "--list", NEXT]), "");
    let listed = git(&on.work, &["worktree", "list", "--porcelain"]);
    assert!(!listed.contains("althar-moving"), "{listed}");
    assert!(listed.contains("/theirs"), "{listed}");
    on.open().await.unwrap();
    assert_eq!(on.files_past_main(NEXT), ["c.txt", "d.txt"]);
}

#[tokio::test]
async fn one_a_stop_kept_from_its_record_is_taken_up_by_the_next_press_on_one_of_its_two_branches()
{
    let on = Ready::merged_with(&[("c.txt", "three")]).await;
    let made = on.cut_short();
    git(&on.work, &["switch", "-q", "-c", "mine", "main"]);
    assert_eq!(on.elsewhere().await.as_deref(), Some("mine"));
    git(&on.work, &["switch", "-q", "--detach"]);
    assert_eq!(on.elsewhere().await, None);
    assert_ne!(on.left_marked(), "");
    assert_eq!(on.opened().len(), 1);
    git(&on.work, &["switch", "-q", NEXT]);
    on.open().await.unwrap();
    on.is_on(NEXT);
    assert_eq!(on.there(NEXT), made);
    assert_eq!(on.opened().len(), 2);
}
