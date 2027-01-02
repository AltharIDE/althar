//! What the person's turns committed is held for Ship on every change of a task's, each on its own: one made since the first of
//! those turns, one of the person's own, and the rest of them where git can't read one or its hold can't be kept.

use std::path::PathBuf;
use std::sync::Arc;

use althar_connectors::testing::FakePullRequest;
use althar_rt_workflow::failed::Failed;

use crate::ends::{switch, turn_ends};
use crate::merged::id;
use crate::opening::{BRANCH, Ready};
use crate::push_left::by_lead;
use crate::pushing::head;
use crate::stage::{Stage, TASK, person};
use crate::support::home::PROJECT;
use crate::waiting::git;

const HELD: &str = "SELECT branch FROM folders WHERE held_at IS NOT NULL ORDER BY rowid";
const HELD_IN: &str = "SELECT path FROM folders WHERE held_at IS NOT NULL ORDER BY rowid";

/// A turn the person's words began, over, which found each of the task's folders on the commit its branch has now.
fn persons_turn(stage: &Stage, nth: u32) {
    let found: Vec<(String, String, String)> = stage
        .column::<String>("SELECT id || ' ' || branch || ' ' || path FROM folders")
        .iter()
        .map(|row| {
            let mut parts = row.splitn(3, ' ').map(str::to_owned);
            let mut next = || parts.next().unwrap();
            (next(), next(), next())
        })
        .collect();
    let heads = found.into_iter().map(|(folder, branch, path)| {
        let at = head(path.as_ref(), &format!("refs/heads/{branch}"));
        format!("'{folder}', '{at}'")
    });
    stage.run(&format!(
        "INSERT INTO turn_deliveries (id, project_id, thread_id, provider_session_id, controller_generation, state, requested_at, delivered_at, ended_at, heads)
           VALUES ('{turn}', '{PROJECT}', '{thread}', '{session}', 1, 'completed', '2026-11-02T08:00:0{nth}.000Z', '2026-11-02T08:00:0{nth}.000Z',
             '2026-11-02T08:01:00.000Z', json_object({heads}))",
        turn = id("turn", nth),
        thread = id("thr", 1),
        session = id("sess", 1),
        heads = heads.collect::<Vec<_>>().join(", "),
    ));
}

#[tokio::test]
async fn a_tweak_on_a_change_made_after_the_person_s_first_turn_waits_for_ship() {
    let on = Ready::new().await;
    on.open().await.unwrap();
    on.stage.look().await;
    persons_turn(&on.stage, 1);
    // The lead makes another with git, and its pull request.
    let docs = format!("{BRANCH}-2");
    switch(&on.work, &["-c", &docs]);
    let sent = by_lead(&on.work, "docs.txt", "docs");
    git(
        &on.work,
        &["push", "-q", on.remote.to_str().unwrap(), &docs],
    );
    on.stage.host.add_pull_request(FakePullRequest {
        path: vec!["meridian".to_owned(), "api".to_owned()],
        title: "Docs".to_owned(),
        author: "you".to_owned(),
        source: Some(docs.clone()),
        target: Some("main".to_owned()),
        ..FakePullRequest::default()
    });
    turn_ends(&on.stage).await;
    let listened = "SELECT key FROM external_links WHERE listening = 1 ORDER BY key";
    assert_eq!(on.stage.column::<String>(listened), ["#2", "#3"]);
    assert!(on.stage.column::<String>(HELD).is_empty());
    persons_turn(&on.stage, 2);
    by_lead(&on.work, "docs.txt", "docs, said twice");
    turn_ends(&on.stage).await;
    assert_eq!(on.stage.column::<String>(HELD), std::slice::from_ref(&docs));
    assert_eq!(on.there(&docs), sent);
}

#[tokio::test]
async fn a_branch_of_the_person_s_own_its_lead_switched_to_waits_for_ship_as_theirs() {
    let on = Ready::new().await;
    switch(&on.work, &["-c", "sam/idea", "main"]);
    // Written outside every turn.
    let mine = on.commits("idea.txt", "an idea");
    turn_ends(&on.stage).await;
    assert_eq!(on.stage.column::<String>(HELD), ["sam/idea"]);
    let from = "SELECT (payload ->> '$.from') || ' ' || (payload ->> '$.head') FROM record_events WHERE type = 'folder.held_for_ship'";
    let whole = format!("{} {mine}", head(&on.work, "main"));
    assert_eq!(on.stage.one::<String>(from), whole);
    assert_eq!(head(&on.work, "sam/idea"), mine);
}

#[tokio::test]
async fn a_branch_with_its_lead_s_own_commits_alone_is_not_held_as_it_is_followed() {
    let on = Ready::new().await;
    persons_turn(&on.stage, 1);
    switch(&on.work, &["-c", "retry-twice", "main"]);
    by_lead(&on.work, "c.txt", "three");
    turn_ends(&on.stage).await;
    assert!(on.stage.column::<String>(HELD).is_empty());
}

/// A task with a pull request in each of two repositories, and what its lead committed in both in a turn the person began.
struct Two {
    on: Ready,
    web: PathBuf,
    /// What the pull requests have.
    sent: [String; 2],
}

impl Two {
    async fn new() -> Self {
        let on = Ready::hosted(|options| {
            let (pushes, of) = (options.push_url.clone(), options.head_of.clone());
            let (pushes, of) = (pushes.unwrap(), of.unwrap());
            options.head_of = Some(Arc::new(move |number| match number {
                3 => {
                    let web = pushes(&["meridian".to_owned(), "web".to_owned()]);
                    Some(head(web.as_ref(), BRANCH))
                }
                other => of(other),
            }));
        })
        .await;
        on.changes_web();
        on.open().await.unwrap();
        assert_eq!(on.opened().len(), 2);
        on.stage.look().await;
        let web = on.root.path().join("web");
        let mut two = Self {
            on,
            web,
            sent: Default::default(),
        };
        two.sent = two.there();
        persons_turn(&two.on.stage, 1);
        by_lead(&two.on.work, "c.txt", "three");
        by_lead(&two.web, "x.txt", "web too");
        two
    }

    fn there(&self) -> [String; 2] {
        let web = head(&self.on.root.path().join("web.git"), BRANCH);
        [self.on.there(BRANCH), web]
    }

    /// Its web's worktree as git can't read it, or as it was.
    fn web_is_readable(&self, readable: bool) {
        let [git, away] = [".git", "git-away"].map(|name| self.web.join(name));
        let (from, to) = if readable { (away, git) } else { (git, away) };
        std::fs::rename(from, to).unwrap();
    }

    fn held(&self) -> Vec<PathBuf> {
        let held = self.on.stage.column::<String>(HELD_IN);
        held.into_iter().map(PathBuf::from).collect()
    }

    async fn push(&self, repository: &str, seen: String) -> Result<(), Failed> {
        let mut opened = self.on.opened().into_iter();
        let url = opened.find(|one| one.url.contains(repository)).unwrap().url;
        let changes = &self.on.stage.changes;
        changes
            .push(person(), TASK.to_owned(), seen, Some(url))
            .await
            .map(drop)
    }
}

#[tokio::test]
async fn one_git_cannot_read_leaves_the_others_held_and_the_person_s_own_push_of_them() {
    let two = Two::new().await;
    two.web_is_readable(false);
    turn_ends(&two.on.stage).await;
    assert_eq!(two.held(), std::slice::from_ref(&two.on.work));
    two.web_is_readable(true);
    assert_eq!(two.there(), two.sent);
    // The person's own push of one asks nothing of the other.
    two.on.stage.run("UPDATE folders SET held_at = NULL");
    two.web_is_readable(false);
    let pushed = two.push("/api/", head(&two.on.work, "HEAD")).await;
    // Theirs to send with Ship, as it was held before it could go: never git's words on the other.
    let said = format!("{:?}", pushed.unwrap_err());
    assert!(said.contains("Ship"), "{said}");
    assert_eq!(two.held(), std::slice::from_ref(&two.on.work));
    two.web_is_readable(true);
    turn_ends(&two.on.stage).await;
    assert_eq!(two.held(), [two.on.work.clone(), two.web.clone()]);
    assert_eq!(two.there(), two.sent);
}

#[tokio::test]
async fn where_a_hold_can_t_be_kept_nothing_of_it_goes_up_by_itself_even_at_the_next_launch() {
    let mut two = Two::new().await;
    two.on.stage.run(&format!(
        "CREATE TRIGGER stop BEFORE UPDATE OF held_at ON folders WHEN NEW.id = '{}' BEGIN SELECT RAISE(ABORT, 'stopped here'); END;",
        id("ws", 2)
    ));
    two.on.stage.starts_again().await;
    assert_eq!(two.held(), std::slice::from_ref(&two.on.work));
    assert_eq!(two.there(), two.sent);
    turn_ends(&two.on.stage).await;
    assert_eq!(two.there(), two.sent);
    two.on.goes_on();
    two.on.stage.starts_again().await;
    assert_eq!(two.held(), [two.on.work.clone(), two.web.clone()]);
    assert_eq!(two.there(), two.sent);
}
