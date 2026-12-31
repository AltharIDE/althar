//! What a task's branch conflicts with, found by merging it here whatever its host says, and why its lead isn't asked, on its
//! card until that is past.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use althar_rt_read::board::board;
use althar_rt_store::Lane;
use serde_json::Value;

use crate::merged::id;
use crate::opening::{BRANCH, Ready};
use crate::stage::TASK;
use crate::support::home::PROJECT;
use crate::waiting::{commit, git};

pub const STOPPED: &str = "UPDATE runs SET state = 'suspended'";
pub const OVER: &str = "UPDATE runs SET state = 'succeeded'";

/// What the host says of whether the pull request conflicts.
#[derive(Clone, Default)]
pub struct Says(Arc<AtomicU8>);

impl Says {
    fn conflicts(&self, says: Option<bool>) {
        let kept = says.map_or(0, |says| 1 + u8::from(says));
        self.0.store(kept, Ordering::Relaxed);
    }

    fn now(&self) -> Option<bool> {
        match self.0.load(Ordering::Relaxed) {
            0 => None,
            said => Some(said == 2),
        }
    }
}

/// A task with a pull request of its own, its host saying what the test does.
pub async fn opened() -> (Ready, Says) {
    let says = Says::default();
    let said = says.clone();
    let on = Ready::hosted(|options| {
        options.conflicts_of = Some(Arc::new(move |_| said.now()));
    })
    .await;
    on.open().await.unwrap();
    on.stage.home.background.settled().await;
    (on, says)
}

impl Ready {
    /// Main moves on its host, with `words` in the file the task wrote.
    pub fn main_goes_on(&self, words: &str) {
        let other = self.root.path().join("other");
        if !other.exists() {
            git(self.root.path(), &["clone", "-q", "remote.git", "other"]);
        }
        commit(&other, "b.txt", words);
        git(&other, &["push", "-q", "origin", "main"]);
    }

    /// So does main here, moved to where its host has it.
    pub fn main_moved_on_here(&self, words: &str) {
        self.main_goes_on(words);
        let remote = self.remote.to_str().unwrap();
        git(&self.work, &["fetch", "-q", remote, "+main:main"]);
    }

    /// Why the task's conflict wasn't asked of its lead, and why it couldn't be looked for, as its card says them.
    pub async fn card(&self) -> (Option<String>, Option<String>) {
        let read = self
            .stage
            .queries
            .read_cards(Lane::Interactive, |connection, reading| {
                board(connection, reading, PROJECT)
            });
        let board = serde_json::to_value(read.await.unwrap()).unwrap();
        let card = &board["tasks"][0];
        let said = |field: &str| card.get(field).and_then(Value::as_str).map(str::to_owned);
        (said("conflictUnsent"), said("conflictUnchecked"))
    }

    pub async fn unsent(&self) -> Option<String> {
        self.card().await.0
    }

    async fn unchecked(&self) -> Option<String> {
        self.card().await.1
    }

    pub async fn resolve_now(&self) {
        self.stage.changes.resolve_now(TASK.to_owned()).await;
        self.stage.home.background.settled().await;
    }

    /// The next look at every open task, what it goes into fetched again.
    pub async fn sweep(&self) {
        self.stage.later(125).await;
    }

    /// The branch takes main in as its host has it, keeping its own.
    pub fn takes_main_in(&self) {
        let remote = self.remote.to_str().unwrap();
        git(&self.work, &["fetch", "-q", remote, "main"]);
        let merge = ["merge", "-q", "-X", "ours", "--no-edit", "FETCH_HEAD"];
        git(&self.work, &merge);
    }

    fn heads(&self) -> String {
        git(&self.work, &["for-each-ref", "refs/heads"])
    }
}

#[tokio::test]
async fn one_whose_host_says_nothing_is_found_here_and_its_card_says_why_its_lead_isn_t_asked() {
    let (on, _) = opened().await;
    on.stage.run(STOPPED);
    let was = on.heads();
    on.main_goes_on("theirs");
    on.sweep().await;
    assert_eq!(on.card().await, (Some("It’s stopped.".to_owned()), None));
    // Nothing moved, here or there.
    assert_eq!(on.heads(), was);
    assert_eq!(git(&on.work, &["status", "--porcelain"]), "");
    assert_eq!(
        on.stage
            .one::<i64>("SELECT count(*) FROM conflict_resolutions"),
        0
    );
    // Said once, however often it is looked at.
    let changes = "SELECT count(*) FROM change_log WHERE aggregate_type = 'task'";
    let told: i64 = on.stage.one(changes);
    on.sweep().await;
    assert_eq!(on.stage.one::<i64>(changes), told);
    // Merged there, it conflicts no more.
    on.takes_main_in();
    on.stage.look().await;
    assert_eq!(on.card().await, (None, None));
}

#[tokio::test]
async fn the_sweep_has_the_pull_request_asked_about_as_it_first_finds_that_it_conflicts() {
    let (on, says) = opened().await;
    says.conflicts(Some(false));
    on.stage.run(STOPPED);
    let asked = || {
        let calls = on.stage.host.calls().into_iter();
        calls.filter(|call| call == "change").count()
    };
    let turns = async |count: usize| {
        for _ in 0..count {
            on.stage.later(30).await;
        }
    };
    // Quiet for a while, it is asked about every few minutes: just now, and so not again for as long as this looks.
    turns(24).await;
    let was = asked();
    while asked() == was {
        turns(1).await;
    }
    on.main_goes_on("theirs");
    turns(8).await;
    assert_eq!(asked(), was + 2);
}

#[tokio::test]
async fn resolve_now_says_nothing_of_the_last_look_until_its_own_is_over() {
    let (on, says) = opened().await;
    on.stage.run(STOPPED);
    says.conflicts(Some(true));
    on.main_goes_on("theirs");
    on.stage.look().await;
    assert_eq!(on.unsent().await.as_deref(), Some("It’s stopped."));
    let changes = on.stage.changes.clone();
    changes.resolve_now(TASK.to_owned()).await;
    // Its look has the store to wait for, so the press is what is read first.
    assert_eq!(on.unsent().await, None);
    on.stage.home.background.settled().await;
    // It is its lead's now, whom nothing here asks: what kept it stays said, not that it is on its way.
    assert_eq!(on.unsent().await.as_deref(), Some("It’s stopped."));
    on.takes_main_in();
    on.resolve_now().await;
    assert_eq!(on.unsent().await, None);
}

#[tokio::test]
async fn turned_off_it_is_the_persons_where_its_host_says_so_and_nothing_is_merged_for_it() {
    let (on, says) = opened().await;
    on.stage.run(&format!(
        "UPDATE tasks SET resolve_conflicts = 0 WHERE id = '{TASK}'"
    ));
    on.main_goes_on("theirs");
    on.stage.look().await;
    assert_eq!(on.card().await, (None, None));
    says.conflicts(Some(true));
    on.stage.look().await;
    let off = "“Resolve conflicts automatically” is off for this task.";
    assert_eq!(on.unsent().await.as_deref(), Some(off));
    says.conflicts(Some(false));
    on.stage.look().await;
    assert_eq!(on.card().await, (None, None));
}

#[tokio::test]
async fn one_that_can_t_be_looked_at_says_why_until_it_can() {
    let (on, _) = opened().await;
    on.stage.run("UPDATE folders SET access = 'read'");
    on.sweep().await;
    let gone = "Its folder isn’t on this computer, so Althar can’t merge main into it here.";
    assert_eq!(on.card().await, (None, Some(gone.to_owned())));
    on.stage.run("UPDATE folders SET access = 'write'");
    // What it goes into can't be fetched.
    git(&on.remote, &["branch", "-m", "main", "elsewhere"]);
    on.resolve_now().await;
    let why = on.unchecked().await.unwrap();
    let couldnt = "Althar couldn’t fetch main to merge it with the branch here: ";
    assert!(why.starts_with(couldnt) && why.ends_with('.'), "{why}");
    git(&on.remote, &["branch", "-m", "elsewhere", "main"]);
    on.resolve_now().await;
    assert_eq!(on.card().await, (None, None));
}

#[tokio::test]
async fn held_for_ship_it_waits_and_one_its_lead_couldn_t_resolve_stays_handed_back() {
    let (on, says) = opened().await;
    says.conflicts(Some(true));
    on.main_goes_on("theirs");
    on.stage
        .run("UPDATE folders SET held_at = '2026-11-02T09:00:00.000Z'");
    on.stage.run(STOPPED);
    on.sweep().await;
    on.stage.look().await;
    // Not looked at: what the card says is from the record, as its host has it.
    assert_eq!(on.unsent().await.as_deref(), Some("It’s stopped."));
    on.stage.run("UPDATE folders SET held_at = NULL");
    on.stage.run(OVER);
    let main = git(&on.remote, &["rev-parse", "main"]);
    let head = git(&on.work, &["rev-parse", BRANCH]);
    on.stage.run(&format!(
        r#"INSERT INTO conflict_resolutions (id, project_id, task_id, pull_request_url, conflicts, attempt, state, ended, failure, created_at, updated_at, settled_at)
            SELECT '{round}', project_id, task_id, url,
              '[{{"repository":"api","name":"API","branch":"main","ref":"origin/main","target":"{main}","from":"{head}","pushed":null,"files":["b.txt"]}}]',
              2, 'failed', '[{{"repository":"api","head":"{head}"}}]', 'It is still in conflict.', created_at, created_at, created_at
            FROM external_links WHERE state = 'open'"#,
        round = id("cres", 1),
    ));
    on.sweep().await;
    assert_eq!(on.card().await, (None, None));
    let handed = "SELECT count(*) FROM conflict_resolutions";
    assert_eq!(on.stage.one::<i64>(handed), 1);
}

#[tokio::test]
async fn a_branch_with_no_pull_request_is_merged_with_main_here() {
    let on = Ready::new().await;
    on.stage.run(STOPPED);
    on.sweep().await;
    assert_eq!(on.card().await, (None, None));
    on.main_moved_on_here("theirs");
    on.stage.changes.look_for_conflicts(PROJECT.to_owned());
    on.stage.home.background.settled().await;
    assert_eq!(on.unsent().await.as_deref(), Some("It’s stopped."));
    git(&on.work, &["branch", "-m", "main", "elsewhere"]);
    on.sweep().await;
    let couldnt = "Git couldn’t merge main with the branch here.";
    assert_eq!(on.card().await, (None, Some(couldnt.to_owned())));
    git(&on.work, &["branch", "-m", "elsewhere", "main"]);
    git(
        &on.work,
        &["merge", "-q", "-X", "ours", "--no-edit", "main"],
    );
    on.sweep().await;
    assert_eq!(on.card().await, (None, None));
}
