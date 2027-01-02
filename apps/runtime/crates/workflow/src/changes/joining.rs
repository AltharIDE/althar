//! A task's changes put back together or dropped (`joinChanges`, `dropChange`,
//! packages/runtime/src/workflow/changes/changePublishing.ts; a task is a conversation plus parts, "Starting and splitting").
//! Nothing is lost: what a folder hadn't committed is committed before it goes, and every branch stays.
//!
//! Unlike the TypeScript's, one whose folder is the person's own checkout is refused, and commits carried onto a change whose
//! other folder then won't go are taken off it again, as the words that refuse it say.

mod leaving;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_domain::AggregateType;
use althar_record::json::{Json, sha256_hex};
use althar_record::rusqlite::Connection;
use althar_record::{Cause, Fact, Writing, fields, set};
use althar_rt_place::setups::Torn;
use althar_rt_place::worktrees::removal::{Stayed, remove_worktree};
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, Content, add_item};
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, ReadError, content};

use super::aside::{lines, settled_by_hand};
use super::keeping::stop_listening;
use super::lead::Told;
use super::next_branch::files_word;
use super::shipping::commits_word;
use super::turns::Listening;
use super::{Changes, Inner, cut_short};
use crate::failed::Failed;

/// One of a task's changes, with its folder here.
#[derive(Clone)]
struct Row {
    id: String,
    project_id: String,
    thread_id: Option<String>,
    binding_id: String,
    name: Option<String>,
    path: PathBuf,
    branch: String,
    /// It has its branch; else its folder is a copy, detached where its work starts.
    is_branched: bool,
    base_commit: Option<String>,
    /// The branch it works toward.
    base: Option<String>,
    /// Its folder is there; else it was left for another change's, whose folder it is now.
    is_ready: bool,
    /// It works Local: its folder is the person's own checkout.
    is_local: bool,
    /// Another tool made its folder: never removed, committed in or switched by Althar.
    made_elsewhere: bool,
}

fn rows_of(connection: &Connection, task_id: &str, device: &str) -> Result<Vec<Row>, ReadError> {
    rows(
        connection,
        "SELECT w.id, w.project_id, (SELECT t.id FROM threads t WHERE t.task_id = w.task_id AND t.kind = 'task'),
              w.binding_id, w.name, w.path, w.branch, w.base_commit, w.state = 'ready', coalesce(w.kind = 'checkout', 0),
              w.made_by IS NOT NULL, w.branched_at IS NOT NULL,
              coalesce(w.toward, (SELECT b.default_base_ref FROM repository_bindings b WHERE b.id = w.binding_id), w.base_ref)
            FROM folders w WHERE w.task_id = ?1 AND w.device_id = ?2 AND w.access = 'write'
              AND w.reviewing IS NULL AND w.state IN ('ready', 'away')
            ORDER BY w.created_at, w.rowid",
        [task_id, device],
        |row| {
            Ok(Row {
                id: row.get(0)?,
                project_id: row.get(1)?,
                thread_id: row.get(2)?,
                binding_id: row.get(3)?,
                name: row.get(4)?,
                path: row.get::<_, String>(5)?.into(),
                branch: row.get(6)?,
                base_commit: row.get(7)?,
                is_ready: row.get(8)?,
                is_local: row.get(9)?,
                made_elsewhere: row.get(10)?,
                is_branched: row.get(11)?,
                base: row.get(12)?,
            })
        },
    )
}

fn refused(words: String) -> Failed {
    Failed::Refused(words.into())
}

impl Row {
    fn is_called(&self, asked: &str) -> bool {
        let wanted = asked.trim().to_lowercase();
        let name = self.name.as_deref().unwrap_or_default();
        name.to_lowercase() == wanted || self.branch.to_lowercase() == wanted
    }

    /// The change, in a sentence.
    fn said(&self) -> String {
        match &self.name {
            None => "the task’s first change".to_owned(),
            Some(name) => format!("“{name}”"),
        }
    }

    fn called(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.branch)
    }

    /// Refuses one whose folder isn't Althar's to take away.
    fn may_go(&self) -> Result<(), Failed> {
        let said = self.said();
        if self.is_local {
            return Err(refused(format!(
                "{said} works Local: move it to a worktree first."
            )));
        }
        if self.made_elsewhere {
            return Err(refused(format!(
                "{said} is in a folder another tool made, which Althar leaves where it is: its branch stays the task's, and the folder is that tool's to remove."
            )));
        }
        Ok(())
    }

    /// What became of it, as its task's thread says it.
    fn step(&self, title: String, kind: &str, branch: &str) -> Content {
        let step = fields! { "kind" => kind, "name" => self.called(), "branch" => branch, "toward" => Json::Null };
        content!(Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => title,
            "description" => Json::Null,
            "step" => step,
        )
    }
}

fn find<'a>(all: &'a [Row], asked: &str) -> Option<&'a Row> {
    all.iter().find(|one| one.is_called(asked))
}

/// The repository a worktree's git folder is in, as git names it there.
fn root_of(common: &str) -> &str {
    common.strip_suffix("/.git").unwrap_or(common)
}

/// Marks a folder gone, and says what became of its change.
struct Gone<'a> {
    row: &'a Row,
    kind: &'static str,
    payload: Json,
    actor_id: &'a str,
}

impl Gone<'_> {
    fn write(self, writing: &Writing<'_>) -> Result<(), ActError> {
        let at = writing.timestamp()?;
        let set = set!("folders"; "state" => "cleaned".to_owned(), "cleaned_at" => at, "waits_for" => None::<String>);
        let revision = writing.change(&self.row.id, &set)?;
        writing.record(&Fact {
            project_id: Some(&self.row.project_id),
            aggregate_type: AggregateType::Folder,
            aggregate_id: &self.row.id,
            revision,
            kind: self.kind,
            payload: self.payload,
            actor_id: self.actor_id,
            command_id: None,
        })?;
        Ok(())
    }
}

impl Changes {
    /// Keeps two of a task's changes together: one's commits carried onto the other, before either ships, and its folder goes.
    pub async fn join(
        &self,
        cause: Cause,
        task_id: String,
        change: String,
        into: Option<String>,
    ) -> Result<(), Failed> {
        let by = cause.actor_id.clone();
        let joining = move |of: Arc<Inner>, task_id: String| async move {
            let asked = (change.as_str(), into.as_deref());
            of.listening.join(&task_id, asked, &by).await
        };
        self.asked(cause, "Changes.joinChanges", task_id, joining)
            .await
    }

    /// Drops one of a task's changes: its folder goes, its branch and any pull request stay, the pull request followed no more.
    pub async fn drop_change(
        &self,
        cause: Cause,
        task_id: String,
        change: String,
    ) -> Result<(), Failed> {
        let said = cause.clone();
        let dropping = move |of: Arc<Inner>, task_id: String| async move {
            of.listening.drop_change(&task_id, &change, &said).await
        };
        self.asked(cause, "Changes.dropChange", task_id, dropping)
            .await
    }
}

impl Listening {
    async fn changes_of(&self, task_id: &str) -> Result<Vec<Row>, Failed> {
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let read = self.read(move |connection| rows_of(connection, &task, &device));
        Ok(read.await?)
    }

    /// The pull requests of a change's folder: each one's address, and whether it is open.
    async fn pulled_of(&self, row: &Row) -> Result<Vec<(String, bool)>, ReadError> {
        let folder = row.id.clone();
        let sql =
            "SELECT c.pull_request_url, coalesce(l.state = 'open', 0) FROM repository_changes c
            LEFT JOIN external_links l ON l.url = c.pull_request_url AND l.kind = 'change' AND l.task_id = (SELECT task_id FROM folders WHERE id = c.folder_id)
            WHERE c.folder_id = ?1 AND c.pull_request_url IS NOT NULL";
        self.read(move |connection| {
            rows(connection, sql, [folder], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
        })
        .await
    }

    /// Refuses one whose folder isn't on its branch: what is committed there isn't on the branch that stays, and would go with
    /// the folder. A copy with no branch yet may go only with nothing in it, as no branch would keep that.
    async fn put_back_first(&self, row: &Row) -> Result<(), Failed> {
        let on = self.branch_in(&row.path).await?;
        if !row.is_branched {
            let head = self.git.commit_of(&row.path, "HEAD").await?;
            let is_empty = self.git.uncommitted_files(&row.path).await?.is_empty()
                && row.base_commit.as_ref() == Some(&head);
            if on.is_none() && is_empty {
                return Ok(());
            }
            let said = row.said();
            return Err(refused(format!(
                "{said} has work of its own and no branch for it yet: it takes one as its lead’s turn ends, and then it goes."
            )));
        }
        if on.as_ref() == Some(&row.branch) {
            return Ok(());
        }
        let on = on.unwrap_or_else(|| "no branch".to_owned());
        let (said, branch) = (row.said(), &row.branch);
        Err(refused(format!(
            "{said}'s folder is on {on}, not on its branch, {branch}: put it back there first."
        )))
    }

    /// Refuses where a submodule in a change's folder holds what is nowhere else: its repository would go with the folder.
    async fn submodules_done(&self, row: &Row) -> Result<(), Failed> {
        let left = self.git.uncommitted_in_submodules(&row.path).await?;
        let said = row.said();
        if !left.is_empty() {
            let files = files_word(&left);
            return Err(refused(format!(
                "Commit and push what's changed in the submodules of {said} first ({files}): they go with its folder."
            )));
        }
        let from = row.base_commit.as_deref();
        if self.git.commits_in_submodules(&row.path, from).await? > 0 {
            return Err(refused(format!(
                "A submodule in {said} has commits pushed nowhere, which would go with its folder: push them first."
            )));
        }
        Ok(())
    }

    /// Commits all a change's folder hasn't committed, on its branch: whether there was any.
    async fn commit_left_in(&self, row: &Row, message: &str) -> Result<bool, Failed> {
        let (git, path) = (&self.git, row.path.as_path());
        if git.uncommitted_files(path).await?.is_empty() {
            return Ok(false);
        }
        git.git(path, ["add", "-A"]).await?;
        let who = self.as_committer(row, path).await?;
        git.git_with(who, path, ["commit", "-q", "-m", message])
            .await?;
        git.made_by_althar(path).await;
        Ok(true)
    }

    /// Who a commit Althar makes in a change's folder is written as; what git would have written otherwise is said in its
    /// task's thread, where it has one.
    async fn as_committer(
        &self,
        row: &Row,
        path: &Path,
    ) -> Result<althar_git::environment::Variables, Failed> {
        match &row.thread_id {
            Some(thread_id) => {
                self.committer_in(path, &At::of(&row.project_id, thread_id))
                    .await
            }
            None => {
                let git = &self.git;
                Ok(git.committer_identity(path, git.environment()).await.env)
            }
        }
    }

    /// Takes a change's worktree away, what its setup started outside it undone first, in it, as its repository's teardown says.
    /// What that writes there is committed: its branch stays.
    async fn take_away(&self, row: &Row) -> Result<(), Failed> {
        if self.local.undo_setup(&row.id).await == Torn::Cut {
            return Err(cut_short());
        }
        self.commit_left_in(row, "Work in progress, as its folder was torn down")
            .await?;
        let common = ["rev-parse", "--git-common-dir"];
        let common = self.git.git(&row.path, common).await?;
        let root = Path::new(root_of(&common));
        let gone = remove_worktree(&self.git, root, &row.path).await;
        gone.map_err(|stayed| match stayed {
            Stayed::Git(failed) => failed.into(),
            Stayed::Left(why) => refused(format!("{}'s folder stays: {why}.", row.said())),
        })
    }

    /// What became of a change of its task, which needs nothing of the lead now: read with its next turn, never starting one.
    async fn lead_hears(&self, row: &Row, (what, by_actor): (&str, &str), body: String) {
        let Some(thread_id) = row.thread_id.clone().filter(|_| self.lead.hears()) else {
            return;
        };
        let by = sha256_hex(&format!("told {what}\0{}", row.id));
        let told = Told {
            command_id: format!("cmd_{}", &by[..32]),
            actor_id: Some(by_actor.to_owned()),
            thread_id,
            about: ("heard", row.id.clone()),
            attempt: None,
            body,
            note: true,
        };
        if let Err(error) = self.lead.tell(told).await {
            tracing::warn!(%error, "Could not tell a lead what became of its task's change");
        }
    }

    /// Cherry-picked onto its branch in its folder; then the joined one's folder goes, and its branch stays. Refused where
    /// either has a pull request, where either folder has what it hasn't committed, or where the commits conflict, saying which
    /// files.
    async fn join(
        &self,
        task_id: &str,
        (asked, into_asked): (&str, Option<&str>),
        actor_id: &str,
    ) -> Result<(), Failed> {
        let all = self.changes_of(task_id).await?;
        let Some(from) = find(&all, asked).filter(|one| one.is_ready) else {
            return Err(refused(format!(
                "The task has no change “{asked}” here to keep together with another."
            )));
        };
        let may_take =
            |one: &&Row| one.id != from.id && one.binding_id == from.binding_id && one.is_ready;
        // Into the change named; else the task's first, or, where that one has shipped, another that hasn't.
        let into = match into_asked {
            Some(asked) => find(&all, asked).filter(may_take),
            None => {
                let mut candidates: Vec<&Row> = all.iter().filter(may_take).collect();
                candidates.sort_by_key(|one| one.name.is_some());
                let mut into = None;
                for one in candidates {
                    if self.pulled_of(one).await?.is_empty() {
                        into = Some(one);
                        break;
                    }
                }
                into
            }
        };
        let Some(into) = into else {
            let said = from.said();
            return Err(refused(format!(
                "Name the change of the task's to keep {said} together with: one in the same repository."
            )));
        };
        // Joining takes the folder of the change joined away.
        from.may_go()?;
        for one in [from, into] {
            if !self.pulled_of(one).await?.is_empty() {
                let said = one.said();
                return Err(refused(format!(
                    "{said} has a pull request already: changes go together only before either ships."
                )));
            }
        }
        for one in [from, into] {
            // One that stays, with no branch yet, takes one for what it is given as its lead's turn ends.
            if one.id == from.id || one.is_branched {
                self.put_back_first(one).await?;
            }
            let left = self.local.left_in(&one.id, &one.path).await?;
            if !left.is_empty() {
                let (said, files) = (one.said(), files_word(&left));
                return Err(refused(format!(
                    "Commit what's changed in {said} first ({files})."
                )));
            }
        }
        self.submodules_done(from).await?;
        let before = self.git.commit_of(&into.path, "HEAD").await?;
        let own = self.own_of(from, into, &before).await?;
        let who = self.as_committer(into, &into.path).await?;
        match self.pick_onto(&into.path, &own, &who).await {
            Ok(None) => {}
            Ok(Some(files)) => {
                self.back_to(into, &before).await;
                let (from, into, files) = (from.said(), into.said(), files_word(&files));
                return Err(refused(format!(
                    "{from}'s commits conflict with {into} in {files}: both stay as they were."
                )));
            }
            Err(failed) => {
                self.back_to(into, &before).await;
                return Err(failed);
            }
        }
        let carried = self.git.commit_of(&into.path, "HEAD").await?;
        let count = own.len();
        // Its folder goes and its row says so with nothing bringing the folder back between.
        let going = async {
            if let Err(stayed) = self.take_away(from).await {
                // Only what was carried is taken off: a commit made there since stays, with those it stands on.
                let now = self.git.commit_of(&into.path, "HEAD").await;
                if now.is_ok_and(|now| now == carried) {
                    self.back_to(into, &before).await;
                }
                return Err(stayed);
            }
            let title = format!(
                "Kept together: {}'s {} {} on {} now.",
                from.called(),
                commits_word(count as u64),
                if count == 1 { "is" } else { "are" },
                into.branch
            );
            let said = from.step(title, "joined", &into.branch);
            let gone = fields! { "into" => into.id.as_str(), "commits" => count as f64 };
            self.gone(
                task_id,
                (from, None),
                ("folder.joined", gone, said),
                actor_id,
            )
            .await
        };
        self.local.while_it_goes(task_id, &from.id, going).await?;
        let body = format!(
            "{} is kept together with {}: its {} {} on {}, in {}. Its folder went; its branch, {}, stays. Work on it there from now on.",
            from.said(),
            into.said(),
            commits_word(count as u64),
            if count == 1 { "is" } else { "are" },
            into.branch,
            into.path.display(),
            from.branch
        );
        self.lead_hears(from, ("joined", actor_id), body).await;
        Ok(())
    }

    /// The commits a change made of its own, oldest first, from where its work started: not what the other has at `before`, nor
    /// those of the branch it works toward, merged in since. Refuses where a merge among them was settled by hand, which they
    /// alone don't have.
    async fn own_of(&self, from: &Row, into: &Row, before: &str) -> Result<Vec<String>, Failed> {
        let (git, path) = (&self.git, from.path.as_path());
        let start = match &from.base_commit {
            Some(base) => base.clone(),
            None => git.git(path, ["merge-base", "HEAD", &into.branch]).await?,
        };
        let mut range = vec![format!("{start}..HEAD"), format!("^{before}")];
        if let Some(base) = &from.base {
            let toward = ["heads/", "remotes/", "remotes/*/"].map(|at| format!("refs/{at}{base}"));
            let mut listing = vec!["for-each-ref", "--format=^%(objectname)"];
            listing.extend(toward.iter().map(String::as_str));
            range.extend(lines(&git.git(path, listing).await?));
        }
        let range: Vec<&str> = range.iter().map(String::as_str).collect();
        if let Some(files) = settled_by_hand(git, path, &range).await? {
            let files = match files.as_slice() {
                [] => String::new(),
                files => format!(" in {}", files_word(files)),
            };
            return Err(refused(format!(
                "A merge in {} was settled by hand{files}, which its commits alone don't have: both stay as they were.",
                from.said()
            )));
        }
        let listing = ["rev-list", "--reverse", "--no-merges"];
        Ok(lines(
            &git.git(path, [&listing[..], &range].concat()).await?,
        ))
    }

    async fn back_to(&self, row: &Row, before: &str) {
        let back = ["reset", "-q", "--keep", before];
        self.git.outcome(&row.path, back).await;
    }

    /// Marks a change's folder gone, a change that left it for this one back in it, and says so in the task's thread.
    async fn gone(
        &self,
        task_id: &str,
        (row, left): (&Row, Option<&Row>),
        (kind, payload, said): (&'static str, Json, Content),
        actor_id: &str,
    ) -> Result<(), Failed> {
        let (task, row, left) = (task_id.to_owned(), row.clone(), left.cloned());
        let actor_id = actor_id.to_owned();
        let going = move |writing: &Writing<'_>| {
            if let Some(left) = &left {
                let set = set!("folders"; "state" => "ready".to_owned());
                let revision = writing.change(&left.id, &set)?;
                writing.record(&Fact {
                    project_id: Some(&left.project_id),
                    aggregate_type: AggregateType::Folder,
                    aggregate_id: &left.id,
                    revision,
                    kind: "folder.back",
                    payload: fields! { "from" => row.id.as_str() },
                    actor_id: &actor_id,
                    command_id: None,
                })?;
            }
            let gone = Gone {
                row: &row,
                kind,
                payload,
                actor_id: &actor_id,
            };
            gone.write(writing)?;
            if let Some(thread_id) = &row.thread_id {
                add_item(writing, &At::of(&row.project_id, thread_id), &said)?;
            }
            touch_card(writing, &task)
        };
        Ok(self.ledger.write(None, going).await?)
    }

    /// What it hadn't committed is committed first. A branch the lead made in another change's folder gives that folder back to
    /// that change.
    async fn drop_change(&self, task_id: &str, asked: &str, cause: &Cause) -> Result<(), Failed> {
        let all = self.changes_of(task_id).await?;
        let Some(row) = find(&all, asked).filter(|one| one.is_ready) else {
            return Err(refused(format!("The task has no change “{asked}” here.")));
        };
        row.may_go()?;
        // The folder another change left, as the lead made this branch there: it goes back to that change, clean or not at all.
        let left = all
            .iter()
            .find(|one| one.id != row.id && !one.is_ready && one.path == row.path);
        let has_others = all.iter().any(|one| one.id != row.id && one.is_ready);
        if !has_others && left.is_none() {
            let said = row.said();
            return Err(refused(format!(
                "{said} is the task's only change: its lead needs a folder. Remove the task's worktree instead, which keeps its branch."
            )));
        }
        self.put_back_first(row).await?;
        if left.is_none() {
            self.submodules_done(row).await?;
        }
        let committed = self
            .commit_left_in(row, "Work in progress, as its change was dropped")
            .await?;
        // Its folder goes, or back to the change that left it, and its row says so with nothing bringing the folder back between.
        let going = async {
            match left {
                Some(left) => {
                    let switching = ["switch", "--quiet", &left.branch];
                    self.git.git(&row.path, switching).await?;
                }
                None => self.take_away(row).await?,
            }
            let stays = if row.is_branched {
                format!(", {} stays", row.branch)
            } else {
                String::new()
            };
            let title = format!("Dropped {}: its folder went{stays}.", row.called());
            let said = row.step(title, "dropped", &row.branch);
            let gone = fields! { "committed" => committed };
            self.gone(
                task_id,
                (row, left),
                ("folder.dropped", gone, said),
                &cause.actor_id,
            )
            .await
        };
        self.local.while_it_goes(task_id, &row.id, going).await?;
        for (url, is_open) in self.pulled_of(row).await? {
            let on = (&self.reads, &self.git);
            let stopping = stop_listening(
                on,
                &self.ledger,
                &self.instance,
                cause.clone(),
                (task_id, &url),
            );
            if is_open && let Err(error) = stopping.await {
                tracing::warn!(%error, "Could not stop following a dropped change's pull request");
            }
        }
        let stays = if row.is_branched {
            format!(", and its branch, {}, stays", row.branch)
        } else {
            String::new()
        };
        let body = format!(
            "{} was dropped: its folder went{}{stays}. Its work isn't the task's any more; start it again with start_change if it is needed.",
            row.said(),
            if committed {
                ", what it hadn’t committed committed first"
            } else {
                ""
            }
        );
        self.lead_hears(row, ("dropped", &cause.actor_id), body)
            .await;
        Ok(())
    }
}
