//! What a task's lead committed, sent to its open pull requests by Althar itself where the project's rules push it on its own
//! (ADR-072; `pushLeft`, `heldOf`, `holdPush`, `pushNow`, packages/runtime/src/workflow/changes/shipping.ts): never over what
//! someone else pushed, never where it would need forcing, never what waits for Ship; and where it can't go, why is kept for
//! its card beside the person's own Push. A stop between a push and its record leaves the branch past what Althar knows it
//! sent: nothing goes again, and the next look at the pull request hears where it is.

use std::collections::HashMap;
use std::path::Path;

use althar_connectors::model::{ChangeRequest, ChangeState};
use althar_kit::background::contained;
use althar_kit::errors::{ErrorCode, PushRefusal};
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields};
use althar_rt_place::workers::back::Brought;
use althar_rt_read::standing::Folder;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};

use super::ahead::{Ahead, Standing};
use super::hands::Looked;
use super::heard::{Heard, hear, line, show, thread_of};
use super::holding::kept_open;
use super::plan_ending::step_owes;
use super::publishing::After;
use super::pushed::sent_to;
use super::reaching::Pushing;
use super::records::{Link, links_of};
use super::shipping::commits_word;
use super::turns::Listening;
use crate::conflicts::rounds::{is_under_way, left_to_push};
use crate::failed::Failed;

/// Whether the task's plan, or its Ship, publishes: it pushes what its steps commit itself.
pub(super) fn is_publishing(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let last: Option<String> = first(
        connection,
        "SELECT state FROM runs WHERE task_id = ?1 AND (plan_id IS NOT NULL OR json_type(parameters, '$.ships') = 'object')
            ORDER BY created_at DESC, rowid DESC LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    Ok(last.as_deref() == Some("running"))
}

/// How the person ended the lead's last turn before anything went up, where they did: until anything goes up, or the lead is
/// spoken to again.
fn stopped_how(
    connection: &Connection,
    link_id: &str,
    task_id: &str,
) -> Result<Option<String>, ReadError> {
    first(
        connection,
        "SELECT json_extract(o.payload, '$.how') FROM observations o
            WHERE o.subject_type = 'external_link' AND o.subject_id = ?1 AND o.kind = 'taken'
              AND json_extract(o.payload, '$.how') IN ('stopped', 'interrupted')
              AND o.observed_at >= coalesce((SELECT max(p.observed_at) FROM observations p WHERE p.subject_type = 'external_link'
                AND p.subject_id = ?1 AND p.kind = 'pushed'), '')
              AND o.observed_at >= coalesce((SELECT max(i.accepted_at) FROM user_inputs i JOIN threads t ON t.id = i.thread_id
                WHERE t.task_id = ?2 AND t.kind = 'task'), '')
            ORDER BY o.observed_at DESC LIMIT 1",
        [link_id, task_id],
        |row| row.get(0),
    )
}

/// The open tasks with a pull request listened to, of a project or of all.
fn open_tasks(connection: &Connection, project_id: Option<&str>) -> Result<Vec<String>, ReadError> {
    rows(
        connection,
        "SELECT DISTINCT k.id FROM tasks k JOIN external_links l ON l.task_id = k.id AND l.kind = 'change' AND l.listening = 1
            WHERE k.state = 'open' AND (?1 IS NULL OR k.project_id = ?1)
              AND k.project_id IN (SELECT id FROM projects WHERE archived_at IS NULL)",
        [project_id],
        |row| row.get(0),
    )
}

/// The commit that is why, where what is on a pull request's branch here was held from it since anything last went up: the
/// person has it on its card, with their own Push.
pub(super) fn held_at(connection: &Connection, link_id: &str) -> Result<Option<String>, ReadError> {
    let held: Option<Option<String>> = first(
        connection,
        "SELECT json_extract(h.payload, '$.head') FROM observations h
            WHERE h.subject_type = 'external_link' AND h.subject_id = ?1 AND h.kind = 'push_held'
              AND h.observed_at >= coalesce((SELECT max(p.observed_at) FROM observations p WHERE p.subject_type = 'external_link'
                AND p.subject_id = ?1 AND p.kind = 'pushed'), '')
            ORDER BY h.observed_at DESC, h.rowid DESC LIMIT 1",
        [link_id],
        |row| row.get(0),
    )?;
    Ok(held.flatten())
}

/// Why what a lead left goes up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Goes {
    /// On Althar's own, as its turn ended or Althar starts.
    Itself,
    /// The same, its lead still at work long after its turn.
    Late,
    /// The person asked for it: they merge, or have their project's commits pushed from now.
    Asked,
}

impl Listening {
    /// Pushes what a task's lead committed to each of its open pull requests, where the project's rules push it on its own: not
    /// while it is in a turn, nor while its plan publishes or a conflict's round is under way, which push themselves. `late`:
    /// its lead was still at work long after its turn, so what it has waits for the person.
    pub(super) async fn push_left(&self, task_id: &str, why: Goes) -> Result<(), Failed> {
        let task = task_id.to_owned();
        let read = self.read(move |connection| {
            let sql = "SELECT project_id FROM tasks WHERE id = ?1 AND state = 'open'";
            let project: Option<String> = first(connection, sql, [&task], |row| row.get(0))?;
            // Stepped back into prototyping: its pull request stays as it is, whatever its lead commits.
            let waits = kept_open(connection, &task)?
                || is_publishing(connection, &task)?
                // A run stopped or stuck as it published sends what it was to itself, and what came since is held.
                || step_owes(connection, &task)?
                || is_under_way(connection, &task, None)?;
            let links = links_of(connection, &task)?.into_iter();
            let links = links.filter(|link| link.listening).collect::<Vec<_>>();
            Ok((project, waits, thread_of(connection, &task)?, links))
        });
        let (Some(project), false, Some(thread), links) = read.await? else {
            return Ok(());
        };
        if self.going.at_turn(&thread)
            || !self
                .policies
                .current(&project)
                .await?
                .rules
                .pushes_commits()
        {
            return Ok(());
        }
        // What the person committed by hand meanwhile is held first: Althar's own push would carry it up.
        let mut looked = self.hold_hands(task_id).await?;
        for link in links {
            let pushing = contained(Box::pin(self.push_left_on(
                &link,
                &thread,
                why,
                &mut looked,
            )))
            .await;
            if let Some(Err(error)) = pushing {
                tracing::warn!(%error, "Could not push what the lead committed");
            }
        }
        Ok(())
    }

    /// Pushes what the lead committed to one of its task's open pull requests, saying so in the thread; or keeps why it waits for
    /// the person. What the branch has here is looked at first, so a pull request with nothing new asks nothing of its host. Of
    /// a folder looked at for commits by hand, only the head that was looked at goes up, or the one its worker's work brought it to
    /// since: what is committed since, while a host is asked, waits for the next look.
    async fn push_left_on(
        &self,
        link: &Link,
        thread: &str,
        why: Goes,
        looked: &mut Looked,
    ) -> Result<(), Failed> {
        let (task_id, seen) = (link.task_id.as_str(), link.seen()?);
        if !seen.is_open() {
            return Ok(());
        }
        let Some(folder) = self.worktree_of(task_id, seen.url()).await? else {
            return Ok(());
        };
        // Its lead left it on another branch: what is there isn't this pull request's.
        if !folder.path.exists()
            || self.branch_in(&folder.path).await?.as_deref() != Some(folder.branch.as_str())
        {
            return Ok(());
        }
        // On a worker, what its lead did is read from there first, into the copy here, publishing nothing: what goes up is decided
        // below on its real head, as for a task here. Where it can't be read, nothing goes, and its card says why.
        if !self.looked_from_worker(task_id, looked).await? {
            return Ok(());
        }
        let at = match looked.get(&folder.id) {
            Some(Some(head)) => head.as_str(),
            Some(None) => return Ok(()),
            None => "HEAD",
        };
        let (project, url) = (link.project_id.clone(), seen.url().to_owned());
        let sent = self.read(move |connection| sent_to(connection, &project, &url));
        let sent = sent.await?;
        let known = [sent.as_deref(), seen.head_sha()];
        let Ahead { head, standing } = self.ahead_at(&folder.path, at, None, &known).await?;
        let nothing = matches!(standing, Standing::Ahead { count: 0, .. });
        // Held for Ship, what the person's turns committed goes up with Ship alone, after its review. Held with nothing left to
        // send, as where the person pushed it themselves, which its host said since, nothing waits: its hold goes, and no other folder's,
        // which may have what waits.
        if folder.held_at.is_some() {
            let has = [seen.head_sha()];
            let there = self.ahead_of(&folder.path, None, &has).await?.standing;
            let nothing = nothing || matches!(there, Standing::Ahead { count: 0, .. });
            let waits = |after: &After| after.folder_id == folder.id;
            if nothing && !self.unshipped_of(task_id).await?.iter().any(waits) {
                self.leave_hold(task_id, &folder.id).await?;
            }
            return Ok(());
        }
        if nothing {
            return Ok(());
        }
        // Its host gone from the project, nothing can ask it; where asking it fails, as when offline, the person's Push waits
        // with why, not a card that says they're on their way.
        if link.connection_id.is_none() {
            let why = format!("{}'s host isn't connected", seen.name());
            return self.hold_push(link, &head, why).await;
        }
        // Still at work long after its turn ended, as on tests it left running, it may yet commit.
        if why == Goes::Late {
            let why = "The lead was still at work after its turn".to_owned();
            return self.hold_push(link, &head, why).await;
        }
        let Err(failed) = self.push_left_to(link, (&folder, at), (thread, why)).await else {
            return Ok(());
        };
        tracing::warn!(error = %failed, "Could not push what the lead committed: it waits for the person");
        let why = match failed {
            // Nowhere to push it says why; anything else, that it couldn't get there.
            Failed::Push(_) => self.push_failed(failed),
            _ => format!("Althar couldn't reach {}", seen.name()),
        };
        self.hold_push(link, &head, why).await
    }

    /// The task's work brought back from its worker, with what it brought to each folder's copy taken as looked at, for this pull
    /// request and those after it: it is its lead's. Not where it went on top of a commit made here since they were looked at: nobody
    /// has said whose that is, so both wait for the next look. Whether it came.
    async fn looked_from_worker(&self, task_id: &str, looked: &mut Looked) -> Result<bool, Failed> {
        let mut brought = HashMap::new();
        let refused = self
            .work_back
            .from_worker(task_id, Some(&mut brought))
            .await?;
        for (folder_id, Brought { from, to }) in brought {
            let Some(at) = looked.get(&folder_id) else {
                continue;
            };
            if let Some(from) = from.filter(|from| Some(from) != at.as_ref()) {
                let of = folder_id.clone();
                let path = "SELECT path FROM folders WHERE id = ?1";
                let read =
                    self.read(move |connection| first(connection, path, [of], |row| row.get(0)));
                let path: Option<String> = read.await?;
                let Some(path) = path else {
                    continue;
                };
                let on = ["merge-base", "--is-ancestor", &from, &to];
                if self.git.outcome(Path::new(&path), on).await.is_ok() {
                    continue;
                }
            }
            looked.insert(folder_id, Some(to));
        }
        Ok(refused.is_none())
    }

    /// Once there is something to push: asks the host, then pushes or holds.
    async fn push_left_to(
        &self,
        link: &Link,
        (folder, at): (&Folder, &str),
        (thread, why): (&str, Goes),
    ) -> Result<(), Failed> {
        let task_id = link.task_id.as_str();
        let seen = link.seen()?;
        let of = self.pushing_to(task_id, Some(seen.url())).await?;
        // As its host has it now: one merged since Althar last asked takes nothing more (ADR-034).
        let (host, seen) = (of.on.host.as_ref(), &of.on.seen);
        let now = host.change(&of.on.repository, seen.number(), false).await?;
        if now.state != ChangeState::Open {
            return Ok(());
        }
        let tip = self.git.remote_tip(&folder.path, &of.to, of.onto()).await;
        let known = of.known();
        let ahead = self
            .ahead_at(&folder.path, at, tip.as_deref(), &known)
            .await?;
        let Ahead { head, standing } = ahead;
        if let Some(why) = self
            .why_held((&of, &now), &standing, tip.as_deref())
            .await?
        {
            return self.hold_push(link, &head, why).await;
        }
        let Standing::Ahead { count, .. } = standing else {
            return Ok(());
        };
        // A turn of its lead's begun since its last ended is that turn's to push, with its tool or as it ends: what the branch
        // holds may be what the lead is committing in it. Asked once its head was read, so one that begins after has nothing in
        // the head that goes up.
        if count == 0 || self.going.at_turn(thread) {
            return Ok(());
        }
        // What a conflict round just over said it leaves to the person: the round's end and this wait for the same turn, and
        // either may come first.
        let (task, url, at) = (task_id.to_owned(), seen.url().to_owned(), head.clone());
        let left = self.read(move |connection| left_to_push(connection, (&task, &url), &at));
        if why != Goes::Asked && left.await? {
            return Ok(());
        }
        let name = seen.name();
        match self.push_own(task_id, &head, seen.url()).await {
            Ok(true) => {
                let said = format!(
                    "Pushed {} to {name} as the lead's turn ended.",
                    commits_word(count)
                );
                let link = link.clone();
                let saying = move |writing: &Writing<'_>| show(writing, &link, &line(said));
                Ok(self.ledger.write(None, saying).await?)
            }
            // Held for Ship meanwhile, its card says so.
            Ok(false) => Ok(()),
            Err(failed) => {
                tracing::warn!(error = %failed, "Could not push what the lead committed: it waits for the person");
                self.hold_push(link, &head, self.push_failed(failed)).await
            }
        }
    }

    /// Why what the lead committed waits for the person's push, in a few words for its card; none where it can go up. Never over
    /// commits someone else pushed: the pull request's branch anywhere but where Althar last pushed it, or its own update of it
    /// left it, they are on it, and the person sees the lead's go on top of them. Never where it would need forcing, nor onto the
    /// default branch. Nor once the person stopped or interrupted the lead, until anything goes up or the lead is spoken to again.
    pub(super) async fn why_held(
        &self,
        (of, now): (&Pushing, &ChangeRequest),
        standing: &Standing,
        tip: Option<&str>,
    ) -> Result<Option<String>, Failed> {
        let (link, seen) = (&of.on.link, &of.on.seen);
        let name = seen.name();
        let why = match standing {
            Standing::Ahead { count: 0, .. } => return Ok(None),
            Standing::Behind => Some(format!("Someone else pushed to {name}")),
            Standing::Rewritten => Some(format!("Pushing to {name} would need forcing")),
            Standing::Unknown => Some(format!("Althar can't tell what {name} has")),
            Standing::Ahead { .. } if of.is_contributors() => {
                Some("Changes to a contributor’s fork wait for your push".to_owned())
            }
            Standing::Ahead { .. } => None,
        };
        if why.is_some() {
            return Ok(why);
        }
        let onto = of.onto();
        if seen.is("guarded")
            || onto == of.on.repository.default_branch
            || Some(onto) == seen.target()
        {
            return Ok(Some(format!("{name} is from {onto}")));
        }
        let there = tip.or(seen.head_sha());
        let ours = match there {
            Some(there) => self.left_by_althar(of, now, there).await?,
            None => false,
        };
        if !ours {
            return Ok(Some(format!("Someone else pushed to {name}")));
        }
        let (link, task) = (link.id.clone(), link.task_id.clone());
        let how = self.read(move |connection| stopped_how(connection, &link, &task));
        let how = how.await?;
        Ok(how.map(|how| format!("You {how} the lead before it pushed")))
    }

    /// Keeps why what the lead committed waits for the person, for its card, until anything next goes up.
    pub(super) async fn hold_push(
        &self,
        link: &Link,
        head: &str,
        why: String,
    ) -> Result<(), Failed> {
        let (link, head) = (link.clone(), head.to_owned());
        let system = self.instance.system_id.clone();
        let holding = move |writing: &Writing<'_>| {
            let id = format!("held:{head}:{}", writing.timestamp()?);
            let held = fields! { "head" => head, "why" => why };
            let held = Heard::new("push_held", id, held);
            hear(writing, &system, &link, &held, None)?;
            touch_card(writing, &link.task_id)
        };
        Ok(self.ledger.write(None, holding).await?)
    }

    /// Why a push Althar made on its own didn't go through, for the card beside the person's Push.
    pub(super) fn push_failed(&self, failed: Failed) -> String {
        let why = match &failed {
            Failed::Act(ActError::Refused(code))
                if matches!(**code, ErrorCode::ChangedSinceSeen { .. }) =>
            {
                return "The branch moved as Althar pushed".to_owned();
            }
            // One only the person pushes to.
            Failed::Refused(why) => {
                let why = why.strip_prefix("Nothing went up: ").unwrap_or(why);
                return why.strip_suffix('.').unwrap_or(why).to_owned();
            }
            // One Althar can't name is said by git's first line, as the card has no Details.
            Failed::Push(refused) if refused.why == PushRefusal::Failed => {
                let said = refused.detail.trim().split('\n').next().unwrap_or_default();
                Some(said.to_owned())
            }
            _ => None,
        };
        let named = matches!(failed, Failed::Push(_)) && why.is_none();
        let why = why.unwrap_or_else(|| (self.says)(failed));
        let why = why.strip_suffix('.').unwrap_or(&why);
        match named {
            // A push git refused says why in its own sentence.
            true => why.to_owned(),
            false => format!("Althar couldn't push: {why}"),
        }
    }

    /// What each open task's lead left waiting, of a project or of all, goes up where their rules push it on its own.
    pub(super) async fn push_now(&self, project_id: Option<&str>) {
        let why = match project_id {
            Some(_) => Goes::Asked,
            None => Goes::Itself,
        };
        let project = project_id.map(str::to_owned);
        let open = self.read(move |connection| open_tasks(connection, project.as_deref()));
        let open = open.await.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not read whose commits wait to go up");
            Vec::new()
        });
        for task_id in open {
            if self.scope.is_closed() {
                return;
            }
            let pushing = self
                .locks
                .with_lock(&task_id, Box::pin(self.push_left(&task_id, why)));
            if let Some(Err(error)) = contained(pushing).await {
                tracing::warn!(%error, "Could not push what a lead left waiting");
            }
        }
    }
}
