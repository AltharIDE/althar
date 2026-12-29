//! A worktree's move onto its next pull request's branch cut short before its record: put back, or finished, with nothing of
//! either branch lost; and a change's folder on a branch that isn't its own, whose commits are never sent as the change's.

use althar_kit::errors::{ErrorCode, MergeRefusal, OpenRefusal, ShipRefusal};
use althar_rt_workflow::failed::Failed;
use serde_json::json;

use crate::merged::id;
use crate::opening::{BRANCH, NEXT, ON, Ready};
use crate::pushing::{Pushed, code, head};
use crate::stage::{TASK, person};
use crate::waiting::{commit, git};

const AT: &str = "2026-11-02T08:00:00.000Z";

impl Ready {
    /// Its pull request merged, with commits after it: `files`, each with its words.
    async fn merged_with(files: &[(&str, &str)]) -> Self {
        let on = Self::new().await;
        on.open().await.unwrap();
        on.merges(2).await;
        for (file, words) in files {
            on.commits(file, words);
        }
        on
    }

    /// Althar stopped moving it onto its next branch before the record had it: as many of its commits picked as `picks` says.
    fn stopped_moving(&self, picks: usize) {
        let to = self.remote.to_str().unwrap();
        git(
            &self.work,
            &["fetch", "-q", to, "+main:refs/althar/base/main"],
        );
        let [started, source] =
            ["refs/althar/base/main", "HEAD"].map(|name| head(&self.work, name));
        let after = self.there(BRANCH);
        let follows = self.opened()[0].url.clone();
        let commits = git(
            &self.work,
            &["rev-list", "--reverse", &format!("{after}..{source}")],
        );
        let commits: Vec<_> = commits.lines().collect();
        let to = json!({
            "started": started, "after": after, "base": started, "follows": follows, "commits": commits.len(),
        });
        let tree = format!("{started}^{{tree}}");
        let words = to.to_string();
        let mark = [
            "commit-tree",
            "-p",
            &started,
            "-p",
            &source,
            "-m",
            &words,
            &tree,
        ];
        let mark = git(&self.work, &mark);
        let named = format!("refs/althar/moving/{}/{NEXT}", id("ws", 1));
        git(&self.work, &["update-ref", &named, &mark]);
        git(&self.work, &["checkout", "-q", "-b", NEXT, &started]);
        for commit in &commits[..picks] {
            git(&self.work, &["cherry-pick", commit]);
        }
    }

    fn is_on(&self, branch: &str) {
        assert_eq!(git(&self.work, &["branch", "--show-current"]), branch);
        assert_eq!(self.stage.one::<String>(ON), branch);
        assert_eq!(self.left_marked(), "");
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

#[tokio::test]
async fn one_with_nothing_but_its_picks_goes_back_as_althar_starts() {
    let mut on = Ready::merged_with(&[("c.txt", "three"), ("d.txt", "four")]).await;
    let was = head(&on.work, "HEAD");
    on.stopped_moving(1);
    on.stage.starts_again().await;
    on.is_on(BRANCH);
    assert_eq!(head(&on.work, "HEAD"), was);
    assert_eq!(git(&on.work, &["branch", "--list", NEXT]), "");
    on.open().await.unwrap();
    assert_eq!(on.files_past_main(NEXT), ["c.txt", "d.txt"]);
}

#[tokio::test]
async fn one_its_lead_went_on_in_is_finished_with_the_merge_it_made_and_nothing_of_either_lost() {
    let mut on = Ready::merged_with(&[("c.txt", "three"), ("d.txt", "four")]).await;
    on.stopped_moving(1);
    // Someone changes main, and its lead merges that by hand, then goes on.
    let theirs = on.root.path().join("theirs");
    git(on.root.path(), &["clone", "-q", "remote.git", "theirs"]);
    commit(&theirs, "c.txt", "theirs");
    git(&theirs, &["push", "-q", "origin", "main"]);
    let to = on.remote.to_str().unwrap();
    git(&on.work, &["fetch", "-q", to, "main"]);
    let merging = ["merge", "-q", "-X", "ours", "--no-commit", "FETCH_HEAD"];
    git(&on.work, &merging);
    std::fs::write(on.work.join("c.txt"), "both").unwrap();
    git(&on.work, &["commit", "-qam", "Settled"]);
    let settled = head(&on.work, "HEAD");
    on.commits("e.txt", "five");
    on.stage.starts_again().await;
    on.is_on(NEXT);
    let says = std::fs::read_to_string(on.work.join("c.txt")).unwrap();
    assert_eq!(says, "both");
    git(&on.work, &["merge-base", "--is-ancestor", &settled, "HEAD"]);
    on.open().await.unwrap();
    assert_eq!(on.files_past_main(NEXT), ["c.txt", "d.txt", "e.txt"]);
    assert_eq!(on.opened().len(), 2);
}

#[tokio::test]
async fn one_with_an_agent_at_work_or_someone_s_pick_or_on_their_branch_is_left_and_nothing_opens()
{
    let on = Ready::merged_with(&[("c.txt", "three"), ("d.txt", "four")]).await;
    on.stopped_moving(1);
    // Never half of it, with its lead on its way.
    let waits = format!("UPDATE threads SET waits_for_place = '{AT}'");
    on.stage.run(&waits);
    assert_eq!(on.why().await, OpenRefusal::Working);
    on.stage.run("UPDATE threads SET waits_for_place = NULL");
    // Someone picks onto it meanwhile, and is halfway.
    let theirs = ["commit-tree", "main^{tree}", "-p", "main", "-m", "theirs"];
    let theirs = git(&on.work, &theirs);
    git(&on.work, &["update-ref", "CHERRY_PICK_HEAD", &theirs]);
    assert_eq!(on.why().await, OpenRefusal::Working);
    assert_eq!(head(&on.work, "CHERRY_PICK_HEAD"), theirs);
    git(&on.work, &["cherry-pick", "--quit"]);
    // On a branch of the person's, nothing opens without what is on the other.
    git(&on.work, &["switch", "-q", "-c", "mine"]);
    assert_eq!(on.why().await, OpenRefusal::Working);
    assert_ne!(on.left_marked(), "");
    assert_eq!(on.opened().len(), 1);
    git(&on.work, &["switch", "-q", NEXT]);
    git(&on.work, &["branch", "-q", "-D", "mine"]);
    on.open().await.unwrap();
    on.is_on(NEXT);
    assert_eq!(on.files_past_main(NEXT), ["c.txt", "d.txt"]);
}

#[tokio::test]
async fn a_commit_git_can_t_make_again_is_never_dropped() {
    let on = Ready::merged_with(&[("c.txt", "three"), ("d.txt", "four")]).await;
    let was = head(&on.work, "HEAD");
    // As where the person's signing key is locked.
    let gone = on.root.path().join("no-such-program");
    let gone = gone.to_str().unwrap();
    for set in [
        ["gpg.format", "openpgp"],
        ["gpg.program", gone],
        ["commit.gpgsign", "true"],
    ] {
        git(&on.work, &["config", set[0], set[1]]);
    }
    let refused = on.open().await.unwrap_err();
    assert!(matches!(refused, Failed::Git(_)), "{refused:?}");
    on.is_on(BRANCH);
    assert_eq!(head(&on.work, "HEAD"), was);
    assert_eq!(on.opened().len(), 1);
    git(&on.work, &["config", "commit.gpgsign", "false"]);
    on.open().await.unwrap();
    assert_eq!(on.files_past_main(NEXT), ["c.txt", "d.txt"]);
}

#[tokio::test]
async fn one_that_conflicts_after_a_pick_that_came_out_otherwise_goes_back() {
    let on = Ready::new().await;
    let list = |three: &str, five: &str| format!("1\n2\n{three}\n4\n{five}\n6\n7");
    on.commits("list.txt", &list("3", "5"));
    on.open().await.unwrap();
    on.merges(2).await;
    on.commits("list.txt", &list("3", "five"));
    let was = on.commits("c.txt", "ours");
    let theirs = on.root.path().join("theirs");
    git(on.root.path(), &["clone", "-q", "remote.git", "theirs"]);
    commit(&theirs, "list.txt", &list("three", "5"));
    commit(&theirs, "c.txt", "theirs");
    git(&theirs, &["push", "-q", "origin", "main"]);
    assert_eq!(on.why().await, OpenRefusal::Conflicts);
    on.is_on(BRANCH);
    assert_eq!(head(&on.work, "HEAD"), was);
    assert_eq!(git(&on.work, &["branch", "--list", NEXT]), "");
}

#[tokio::test]
async fn a_base_git_no_longer_has_is_found_again_before_anything_counts_from_it() {
    let on = Ready::new().await;
    let gone = format!("UPDATE folders SET base_commit = '{}'", "0".repeat(40));
    on.stage.run(&gone);
    on.open().await.unwrap();
    on.closes(2).await;
    on.commits("c.txt", "three");
    on.stage.run(&gone);
    on.open().await.unwrap();
    assert_eq!(on.opened().len(), 2);

    let on = Pushed::new().await;
    on.stage.run(&gone);
    commit(&on.work, "c.txt", "three");
    let seen = head(&on.work, "HEAD");
    let changes = &on.stage.changes;
    let push = changes.push(person(), TASK.to_owned(), seen.clone(), None);
    push.await.unwrap();
    assert_eq!(head(&on.remote, "refs/heads/althar/round-up"), seen);
}

/// The refusal that names where a change's folder is.
fn elsewhere(refused: ErrorCode, its: &str) -> String {
    match refused {
        ErrorCode::NoChangeToOpen {
            why: OpenRefusal::Elsewhere,
            branch,
            on,
            ..
        } => {
            assert_eq!(branch.as_deref(), Some(its));
            on.unwrap_or_default()
        }
        other => panic!("another refusal: {other:?}"),
    }
}

#[tokio::test]
async fn a_colleague_s_branch_checked_out_to_look_at_it_never_goes_up_as_the_task_s() {
    let on = Ready::new().await;
    git(&on.work, &["switch", "-q", "-c", "fix-login"]);
    on.commits("theirs.txt", "theirs");
    assert_eq!(elsewhere(on.refused().await, BRANCH), "fix-login");
    let heads = vec![("api".to_owned(), head(&on.work, "HEAD"))];
    let changes = &on.stage.changes;
    let push = changes.push_branch(person(), TASK.to_owned(), heads);
    assert_eq!(elsewhere(code(push.await), BRANCH), "fix-login");
    git(&on.work, &["switch", "-q", "--detach"]);
    assert_eq!(elsewhere(on.refused().await, BRANCH), "");
    assert_eq!(git(&on.remote, &["branch", "--list", "althar/*"]), "");
    git(&on.work, &["switch", "-q", BRANCH]);
    on.open().await.unwrap();
    assert_eq!(on.files_past_main(BRANCH), ["b.txt"]);

    let on = Pushed::new().await;
    git(&on.work, &["switch", "-q", "-c", "fix-login"]);
    commit(&on.work, "theirs.txt", "theirs");
    let seen = head(&on.work, "HEAD");
    let push = changes_push(&on, &seen).await;
    assert_eq!(elsewhere(code(push), "althar/round-up"), "fix-login");
    assert_eq!(head(&on.remote, "refs/heads/althar/round-up"), on.first);
}

async fn changes_push(on: &Pushed, seen: &str) -> Result<(), Failed> {
    let changes = &on.stage.changes;
    changes
        .push(person(), TASK.to_owned(), seen.to_owned(), None)
        .await
}

#[tokio::test]
async fn a_folder_its_lead_switched_to_another_change_s_branch_sends_only_that_one() {
    // The first row says it left, and a second has its folder.
    let left = |branch: &str| {
        format!(
            "UPDATE folders SET state = 'away';
             INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, branch, state, created_at, branched_at)
               SELECT '{}', project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, '{branch}', 'ready', created_at, branched_at FROM folders;",
            id("ws", 2)
        )
    };
    let on = Ready::new().await;
    git(&on.work, &["switch", "-q", "-c", "two"]);
    on.commits("two.txt", "two");
    on.stage.run(&left("two"));
    on.open().await.unwrap();
    let opened = on.opened();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].source, "two");
    assert_eq!(git(&on.remote, &["branch", "--list", "althar/*"]), "");

    // Nor does the pull request it left count or take what is there now.
    let on = Pushed::new().await;
    git(&on.work, &["switch", "-q", "-c", "two"]);
    commit(&on.work, "two.txt", "two");
    on.stage.run(&left("two"));
    let seen = head(&on.work, "HEAD");
    let refused = code(changes_push(&on, &seen).await);
    assert_eq!(elsewhere(refused, "althar/round-up"), "two");
    assert_eq!(head(&on.remote, "refs/heads/althar/round-up"), on.first);
}

#[tokio::test]
async fn of_several_branches_the_one_that_went_up_is_said_though_the_next_is_refused_and_no_tag_goes()
 {
    let on = Ready::new().await;
    on.changes_web();
    let web = on.root.path().join("web");
    let to = on.remote.to_str().unwrap();
    git(&on.work, &["remote", "set-url", "--push", "origin", to]);
    let gone = on.root.path().join("gone.git");
    let gone = gone.to_str().unwrap();
    git(&web, &["remote", "set-url", "--push", "origin", gone]);
    // As a person may have it, for their own pushes.
    git(&on.work, &["config", "push.followTags", "true"]);
    let tag = ["tag", "-a", "mine", "-m", "Mine alone", "HEAD~1"];
    git(&on.work, &tag);
    let heads = [("api", &on.work), ("web", &web)];
    let heads = heads.map(|(slug, at)| (slug.to_owned(), head(at, "HEAD")));
    let changes = &on.stage.changes;
    let push = changes.push_branch(person(), TASK.to_owned(), heads.to_vec());
    let refused = push.await.unwrap_err();
    assert!(matches!(refused, Failed::Push(_)), "{refused:?}");
    assert_eq!(on.there(BRANCH), head(&on.work, "HEAD"));
    assert_eq!(git(&on.remote, &["tag"]), "");
    assert_eq!(on.stage.lines(), [format!("Pushed {BRANCH}.")]);

    // One that is seen to have moved on since goes nowhere.
    let heads = vec![("web".to_owned(), "0".repeat(40))];
    let push = changes.push_branch(person(), TASK.to_owned(), heads);
    let refused = code(push.await);
    let why = MergeRefusal::Changed;
    assert!(matches!(refused, ErrorCode::CantMerge { why: said, .. } if said == why));

    // Nor does a tag go with a pull request's.
    on.commits("c.txt", "three");
    on.open().await.unwrap();
    assert_eq!(on.there(BRANCH), head(&on.work, "HEAD"));
    assert_eq!(git(&on.remote, &["tag"]), "");
}

#[tokio::test]
async fn what_a_turn_committed_before_a_stop_waits_for_ship() {
    // Its end was never heard: Open holds it, a first pull request's too.
    let on = Ready::new().await;
    let turn = |on: &Ready, state: &str| {
        format!(
            "INSERT INTO turn_deliveries (id, project_id, thread_id, provider_session_id, controller_generation, state, requested_at, delivered_at, ended_at, heads)
               SELECT '{}', project_id, '{}', '{}', 1, '{state}', '{AT}', '{AT}', '{AT}', json_object(id, '{}') FROM folders",
            id("turn", 1),
            id("thr", 1),
            id("sess", 1),
            head(&on.work, "HEAD"),
        )
    };
    on.stage.run(&turn(&on, "delivered"));
    on.commits("c.txt", "three");
    let held = ErrorCode::ShipRefused {
        why: ShipRefusal::Held,
    };
    assert_eq!(on.refused().await, held);
    assert_eq!(on.opened(), []);

    // As Althar starts, it is held whether or not anyone asks.
    let mut on = Ready::merged_with(&[]).await;
    on.stage.run(&turn(&on, "interrupted"));
    on.commits("c.txt", "three");
    on.stage.starts_again().await;
    let holds = "SELECT count(*) FROM folders WHERE held_at IS NOT NULL";
    assert_eq!(on.stage.one::<i64>(holds), 1);
}
