//! `push_to_pull_request` (packages/runtime/src/workflow/changes/changeLeadTools.ts, with its `toPush` and `pendingAtFailure`):
//! what a task's lead committed goes up to its pull request at once where the project's rules push it on their own, or as a fix
//! for failing checks that are its to see through; else the person is asked, shown the commits with a Push button. Never while
//! its run has yet to publish, never what waits for Ship, and never where it would need forcing.

use std::path::Path;

use althar_connectors::model::ChangeState;
use althar_kit::js::{slice_to, trim};
use althar_record::Writing;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_read::standing::{FixingOn, checks_on};
use althar_rt_store::device::this_device;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError, content};

use super::Changes;
use super::ahead::{Ahead, Standing};
use super::heard::thread_of;
use super::holding::{is_held, kept_open};
use super::kept::{asked_of, settle_asked};
use super::lead_reads::{is_named, short_name_of};
use super::next_branch::files_word;
use super::plan_ending::step_owes;
use super::pushed::{Pull, push_target_of, sent_to};
use super::reaching::Reached;
use super::records::{Snapshot, word_of};
use super::shipping::commits_word;
use super::turns::Listening;
use crate::failed::Failed;

/// A push the lead asks for, of one of its task's pull requests.
struct ToPush {
    on: Reached,
    /// The pull request, as the lead calls it.
    to: String,
    head: String,
    from: String,
    count: u64,
    commits: Vec<Json>,
    /// What isn't committed, and so doesn't go.
    left: Vec<String>,
    folder: althar_rt_read::standing::Folder,
}

impl ToPush {
    fn commits(&self) -> String {
        commits_word(self.count)
    }

    /// What doesn't go with it, as another sentence; none where nothing is left.
    fn unpushed(&self) -> Option<String> {
        let left = files_word(&self.left);
        (!left.is_empty()).then(|| format!("Not included, since they aren't committed: {left}."))
    }
}

fn refused<T>(words: impl Into<String>) -> Result<T, Failed> {
    Err(Failed::Refused(words.into().into()))
}

/// Where the branch was when the lead was last told the checks on a commit failed.
fn branch_as_told(
    connection: &Connection,
    link_id: &str,
    sha: &str,
) -> Result<Option<String>, ReadError> {
    let told: Option<Option<String>> = first(
        connection,
        "SELECT json_extract(payload, '$.branch') FROM observations
            WHERE subject_type = 'external_link' AND subject_id = ?1 AND kind = 'checks_told'
              AND json_extract(payload, '$.sha') = ?2
            ORDER BY observed_at DESC, rowid DESC LIMIT 1",
        [link_id, sha],
        |row| row.get(0),
    )?;
    Ok(told.flatten())
}

fn joined(said: impl IntoIterator<Item = String>) -> String {
    said.into_iter().collect::<Vec<_>>().join(" ")
}

impl Changes {
    pub(crate) async fn push_for_lead(
        &self,
        task_id: &str,
        named: Option<&str>,
    ) -> Result<String, Failed> {
        let listening = &self.0.listening;
        let pushing = Box::pin(listening.pushes_for_lead(task_id, named));
        let (words, is_up) = listening.locks.with_lock(task_id, pushing).await?;
        if is_up {
            // Its host has it, and its checks run again: it is looked at now.
            self.refresh(task_id);
        }
        Ok(words)
    }

    /// The host moved by what Althar did there: the project's coordinator reads it in its copies from its next turn.
    pub(crate) fn host_moved(&self, project_id: &str) {
        self.0.listening.lead.host_moved(project_id);
    }
}

impl Listening {
    /// What a push the lead asks for would send to one of the task's pull requests, which it calls `to`; refused, in words it can
    /// act on, where the pull request isn't open, the branch has nothing new for it, or a push would need forcing.
    async fn to_push(&self, task_id: &str, url: &str, to: String) -> Result<ToPush, Failed> {
        let on = self.current(task_id, Some(url)).await?;
        let (host, repository, seen) = (on.host.as_ref(), &on.repository, &on.seen);
        // As its host has it now: one merged since Althar last asked has nothing to push to (ADR-034).
        let now = host.change(repository, seen.number(), false).await?;
        if now.state != ChangeState::Open {
            let state = word_of(now.state);
            return refused(format!(
                "{to} is {state}, so there's nothing to push to. What you committed after it goes in a new pull request, which Althar opens as a draft once you call finish_step: if you haven't, call it with your summary."
            ));
        }
        let folder = self.worktree_of(task_id, seen.url()).await?;
        let Some(folder) = folder.filter(|folder| folder.path.exists()) else {
            return refused(format!(
                "The task's worktree isn't on {}, so Althar can't see what is on its branch. Tell the person.",
                this_device()
            ));
        };
        let path = folder.path.as_path();
        // What the pull request has: its branch as the remote says now, else as its host says, else as Althar last pushed it,
        // else as last seen.
        let pull = Pull {
            number: now.number,
            source: now.source.clone(),
            head: now.head_repository.clone().or_else(|| seen.head()),
        };
        let target = match push_target_of(&self.git, host, repository, path, &pull).await {
            Err(failed @ Failed::Push(_)) => {
                return refused(format!("{} Tell the person.", (self.says)(failed)));
            }
            target => target?,
        };
        let tip = self.git.remote_tip(path, &target, &now.source).await;
        let (project, at) = (on.link.project_id.clone(), seen.url().to_owned());
        let sent = self.read(move |connection| sent_to(connection, &project, &at));
        let sent = sent.await?;
        let known = [now.head_sha.as_deref(), sent.as_deref(), seen.head_sha()];
        let Ahead { head, standing } = self.ahead_of(path, tip.as_deref(), &known).await?;
        let left = self.git.uncommitted_files(path).await.unwrap_or_default();
        // Commits from elsewhere come in as the default branch does: fetched by Althar, merged, never rebased over.
        let bring_in = format!(
            "Call fetch_from_remote with pull_request {}, merge what it says it got into your branch (never rebase, nor force a push), then call push_to_pull_request again.",
            now.number
        );
        match standing {
            Standing::Behind => refused(format!(
                "{to} has commits your branch doesn't: someone pushed to it from elsewhere, so nothing can go up until they're in your branch. {bring_in}"
            )),
            Standing::Unknown => refused(format!(
                "Althar can't tell which of the branch's commits {to} has: your worktree has none of the commits it was pushed with. {bring_in}"
            )),
            Standing::Rewritten => {
                let mut all: Vec<&str> = tip.as_deref().into_iter().collect();
                all.extend(known.iter().flatten());
                let from = self.first_known(path, &all).await;
                let from = slice_to(&from, 7);
                refused(format!(
                    "Your branch no longer has {to}'s head, {from}: it was rewritten since the pull request last got commits, so pushing it would need forcing, which isn't done from a task. Put your new commits back on top of {from}, then ask again; or tell the person."
                ))
            }
            Standing::Ahead { count: 0, .. } => {
                let left = files_word(&left);
                let left = match left.is_empty() {
                    true => String::new(),
                    false => format!(
                        " What you changed isn't committed yet ({left}): commit it, then ask again."
                    ),
                };
                refused(format!(
                    "{to} already has every commit on the branch, so there's nothing new to push.{left}"
                ))
            }
            Standing::Ahead {
                from,
                count,
                commits,
            } => Ok(ToPush {
                on,
                to,
                head,
                from,
                count,
                commits,
                left,
                folder,
            }),
        }
    }

    /// The first of these the worktree has, which is what the pull request is taken to have.
    async fn first_known(&self, path: &Path, known: &[&str]) -> String {
        let found = self.git.commits_of(path, known).await;
        found.into_iter().flatten().next().unwrap_or_default()
    }

    /// The one of these its lead means: the one it names, or, among several, the open one whose branch has something new for it.
    async fn chosen_to_push(
        &self,
        task_id: &str,
        seen: &[Snapshot],
        named: Option<&str>,
    ) -> Result<ToPush, Failed> {
        let several = seen.len() > 1;
        let named = named.map(|named| trim(named).to_lowercase());
        let is_it = |one: &&Snapshot| named.as_ref().is_none_or(|named| is_named(one, named));
        let mut meant: Vec<&Snapshot> = seen.iter().filter(is_it).collect();
        if named.is_some() && meant.len() != 1 {
            let names: Vec<String> = match several {
                true => seen.iter().map(short_name_of).collect(),
                false => seen.iter().map(Snapshot::name).collect(),
            };
            let names = names.join(", ");
            return refused(match several {
                true => format!(
                    "This task has several pull requests: {names}. Say which with pull_request, as one of those."
                ),
                false => format!(
                    "This task's pull request is {names}. Leave pull_request out, or name it so."
                ),
            });
        }
        if meant.len() != 1 {
            meant.retain(|one| one.is_open());
        }
        let (mut ready, mut refusals, mut broke) = (Vec::new(), Vec::new(), None);
        for one in meant {
            let to = if several {
                short_name_of(one)
            } else {
                one.name()
            };
            match Box::pin(self.to_push(task_id, one.url(), to)).await {
                Ok(push) => ready.push(push),
                Err(Failed::Refused(words)) => refusals.push(words.into_owned()),
                Err(failed) => broke = broke.or(Some(failed)),
            }
        }
        if ready.len() > 1 {
            let names: Vec<&str> = ready.iter().map(|one| one.to.as_str()).collect();
            return refused(format!(
                "Several of this task's pull requests have new commits: {}. Ask once for each, naming it with pull_request.",
                names.join(", ")
            ));
        }
        if let Some(one) = ready.pop() {
            return Ok(one);
        }
        // Why none can take a push: what went wrong, or else each one's refusal.
        if let Some(failed) = broke {
            return Err(failed);
        }
        if !refusals.is_empty() {
            return refused(refusals.join(" "));
        }
        let (task, device) = (task_id.to_owned(), self.instance.device_id.clone());
        let held = self.read(move |connection| is_held(connection, &device, &task));
        refused(match held.await? {
            true => {
                "None of this task's pull requests is open, so there's nothing to push to. What you committed waits for the person's Ship, which opens a new pull request for it, its review first. Where the person asked you to ship it, call ship_task."
            }
            false => {
                "None of this task's pull requests is open, so there's nothing to push to. What you committed goes in a new pull request, which Althar opens as a draft once you call finish_step: if you haven't, call it with your summary."
            }
        })
    }

    /// What came of a push the lead asks for, in words, and whether anything went up.
    async fn pushes_for_lead(
        &self,
        task_id: &str,
        named: Option<&str>,
    ) -> Result<(String, bool), Failed> {
        let seen = self.all_seen(task_id).await?;
        if seen.is_empty() {
            return Err(ActError::not_found("pull request", task_id).into());
        }
        // Stepped back into prototyping: nothing goes to its pull request until it is a change again.
        let task = task_id.to_owned();
        let kept_open = self.read(move |connection| kept_open(connection, &task));
        if kept_open.await? {
            let open = seen.iter().filter(|one| one.is_open()).map(Snapshot::name);
            let open: Vec<String> = open.collect();
            let words = format!(
                "Nothing pushed: this task ends on its branch now (stepped back from its pull request, as for prototyping), so {} stays as it is and your commits wait on the branch here. Once the person picks a direction, change_part with preset Change (or ending draft or ready) takes it back to its pull request, and Ship reviews and sends what waits.",
                open.join(" and ")
            );
            return Ok((words, false));
        }
        // On a worker, the branch goes up from there, where the lead committed it: where it can't, nothing goes, and why.
        if let Some(refused) = self.work_back.from_worker(task_id, None).await? {
            let words = format!(
                "Nothing pushed: {} Call push_to_pull_request again once that's fixed.",
                refused.words
            );
            return Ok((words, false));
        }
        // In a turn the person's words began, what it committed so far is held now, before its end would hold it.
        let mut unheld = self.hold_before_push(task_id).await?;
        let push = self.chosen_to_push(task_id, &seen, named).await?;
        unheld.of(&push.folder.id)?;
        let waits = || {
            format!(
                "What's committed on the branch waits for the person's Ship ({} for {}): Ship reviews it, then pushes it. Nothing goes up before. Where the person asked you to ship it, call ship_task.",
                push.commits(),
                push.to
            )
        };
        // Held for Ship, what the person's turns committed goes up only with Ship, which reviews it first.
        if push.folder.held_at.is_some() {
            return Ok((waits(), false));
        }
        let (link, url) = (&push.on.link, push.on.seen.url());
        let (task, project) = (task_id.to_owned(), link.project_id.clone());
        let read = self.read(move |connection| {
            let open = "SELECT 1 FROM tasks WHERE id = ?1 AND state = 'open'";
            let open: Option<i64> = first(connection, open, [&task], |row| row.get(0))?;
            Ok((open.is_some(), step_owes(connection, &task)?))
        });
        // While its run has yet to publish, what was committed past its step goes up on the person's word alone.
        let (is_open, owes) = read.await?;
        let pushes = is_open
            && self
                .policies
                .current(&project)
                .await?
                .rules
                .pushes_commits();
        // What holds them is the last word: the fix for failing checks doesn't go up past it.
        let mut held = match (owes, pushes) {
            (true, _) => Some("The task's own publishing isn't done yet".to_owned()),
            (false, true) => self.held_from(task_id, &push).await?,
            (false, false) => None,
        };
        if pushes && held.is_none() {
            // Where the project's rules push the lead's commits on their own, they go up now, as at the end of its turn (ADR-072).
            match self.push_own(task_id, &push.head, url).await {
                Ok(true) => {
                    let said = format!(
                        "Pushed {} to {}: this project pushes what you commit by itself. Its checks run again, and you'll be told if they fail.",
                        push.commits(),
                        push.to
                    );
                    return Ok((joined([said].into_iter().chain(push.unpushed())), true));
                }
                Ok(false) => return Ok((waits(), false)),
                Err(failed) => {
                    tracing::warn!(error = %failed, "Could not push the lead’s commits by itself: the person is asked instead");
                    held = Some(self.push_failed(failed));
                }
            }
        }
        if let Some(why) = held.as_ref().filter(|_| pushes) {
            self.hold_push(link, &push.head, why.clone()).await?;
        }
        let fixes = !owes && !pushes;
        let earlier = match fixes {
            true => self.is_past_a_fix(&push).await?,
            false => None,
        };
        if earlier == Some(false) {
            // The same as its own push: it isn't told that the person pushed, as the TypeScript tells it.
            match self.push_own(task_id, &push.head, url).await {
                Ok(true) => {
                    let said = format!(
                        "Pushed {} to {}: a fix for failing checks goes up as you make it. Its checks run again, and you'll be told if they fail.",
                        push.commits(),
                        push.to
                    );
                    return Ok((joined([said].into_iter().chain(push.unpushed())), true));
                }
                Ok(false) => return Ok((waits(), false)),
                Err(failed) => {
                    tracing::warn!(error = %failed, "Could not push the fix by itself: the person is asked instead");
                }
            }
        }
        if !self.ask_to_push(task_id, &push).await? {
            let already = format!(
                "Already asked the person to push {} to {}: it waits for them in the task's thread, and you'll be told when they've pushed.",
                push.commits(),
                push.to
            );
            return Ok((already, false));
        }
        let asked = format!(
            "Asked the person to push {} to {}. They see them in the task's thread with a Push button; nothing goes up until they press it, and you'll be told when they have.",
            push.commits(),
            push.to
        );
        let waits = (earlier == Some(true)).then(|| {
            "The branch had commits that weren't pushed yet when its checks failed, so the fix waits for the person with them.".to_owned()
        });
        let held = held.map(|why| format!("It doesn't go up by itself: {why}."));
        let all = [asked].into_iter().chain(waits).chain(held);
        Ok((joined(all.chain(push.unpushed())), false))
    }

    /// Why what the lead committed waits for the person's push, though the project's rules push it on its own.
    async fn held_from(&self, task_id: &str, push: &ToPush) -> Result<Option<String>, Failed> {
        let of = match self.pushing_to(task_id, Some(push.on.seen.url())).await {
            // Nowhere to push it says why.
            Err(failed @ Failed::Push(_)) => return Ok(Some(self.push_failed(failed))),
            of => of?,
        };
        let host = of.on.host.as_ref();
        let now = host
            .change(&of.on.repository, of.on.seen.number(), false)
            .await?;
        let tip = self
            .git
            .remote_tip(&of.folder.path, &of.to, of.onto())
            .await;
        let standing = Standing::Ahead {
            from: push.from.clone(),
            count: push.count,
            commits: Vec::new(),
        };
        self.why_held((&of, &now), &standing, tip.as_deref()).await
    }

    /// Where every push is the person's, checks that failed are still the lead's to see through, whether or not the person has
    /// looked: its fix goes up at once (ADR-040, ADR-070), unless the person said something on the task since those checks came,
    /// when what it committed may be for that. None where it isn't such a fix; else whether the branch had commits not pushed yet
    /// when the lead was told, which the fix would take up with it, and which are the person's to push.
    async fn is_past_a_fix(&self, push: &ToPush) -> Result<Option<bool>, Failed> {
        let seen = &push.on.seen;
        if seen.is("maintainerEdit") || seen.is("guarded") {
            return Ok(None);
        }
        let task = push.on.link.task_id.clone();
        let read = self
            .queries
            .read(Lane::Background, move |connection, reading| {
                checks_on(connection, reading, &task)
            });
        let (_, each) = read.await?;
        let its = |one: &FixingOn| {
            one.link_id == push.on.link.id && one.open && one.failing && !one.spoken
        };
        if !each.iter().any(its) {
            return Ok(None);
        }
        // Not known, they are taken to be there.
        let (link, head) = (push.on.link.id.clone(), seen.head_sha().map(str::to_owned));
        let told = self.read(move |connection| match head {
            Some(head) => branch_as_told(connection, &link, &head),
            None => Ok(None),
        });
        let Some(told) = told.await? else {
            return Ok(Some(true));
        };
        let before = self.git.count_between(&push.folder.path, &push.from, &told);
        Ok(Some(before.await.map_or(true, |count| count > 0)))
    }

    /// Shows the person the commits with a Push button, in place of what was asked before; false where the same is asked already.
    async fn ask_to_push(&self, task_id: &str, push: &ToPush) -> Result<bool, Failed> {
        let (task, url) = (task_id.to_owned(), push.on.seen.url().to_owned());
        let (project, head) = (push.on.link.project_id.clone(), push.head.clone());
        let shown = content!(PushRequest;
            "url" => url.as_str(),
            "where" => push.to.as_str(),
            "product" => push.on.link.product.as_str(),
            "head" => head.as_str(),
            "commits" => push.commits.clone(),
            "count" => push.count as i64,
            "moved" => false,
            "blocked" => Json::Null,
            "state" => "open",
            "settledAt" => Json::Null,
        );
        let asking = move |writing: &Writing<'_>| {
            let (waiting, thread) = writing.read(|connection| {
                let waiting = asked_of(connection, &task, &url)?;
                Ok::<_, ActError>((waiting, thread_of(connection, &task)?))
            })?;
            let same = |one: &&super::kept::Asked| one.content.text_of("head") == Some(&head);
            if waiting.iter().find(same).is_some() {
                return Ok(false);
            }
            let thread = thread.ok_or_else(|| ActError::not_found("task", &task))?;
            // Asked again, with more on the branch, what was asked before gives way to it.
            settle_asked(writing, &task, &url, "replaced")?;
            add_item(writing, &At::of(&project, &thread), &shown)?;
            Ok::<_, ActError>(true)
        };
        Ok(self.ledger.write(None, asking).await?)
    }
}
