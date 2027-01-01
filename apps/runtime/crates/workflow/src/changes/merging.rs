//! The person merges a task's pull request at the head they saw (`merge`, `landing`, packages/runtime/src/workflow/changes/
//! changeHost.ts; `merge`, `waitsForShip`, changes.ts and shipping.ts): asked of its host once, by a key of the pull request and
//! that head. What the host's answer says is kept before anything is read back, as a read can still say open for a moment. A
//! stop between the two leaves the merge uncertain, and the next look at the pull request hears whether it merged.

use std::time::Duration;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{ChangeRequest, ChangeState, LeftQueue};
use althar_kit::errors::{ChangedSinceSeenWhat, ErrorCode, ShipRefusal};
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields};
use althar_rt_place::code_hosts::queue_words::queued_note;
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;

use super::ahead::Standing;
use super::heard::{line, show};
use super::holding::kept_open;
use super::lead::led;
use super::push_left::{Goes, held_at, is_publishing};
use super::pushed::sent_to;
use super::reaching::Reached;
use super::records::{Link, links_of};
use super::shipping::{Heads, head_of};
use super::turns::Listening;
use crate::conflicts::rounds::is_under_way;
use crate::failed::Failed;
use crate::outward::{Again, Stands};

/// How often a merge its host took but hasn't landed is asked about, and how many times.
pub const LANDING_EVERY: Duration = Duration::from_secs(2);
const LANDING_TURNS: u32 = 30;

/// What is done once a merge is let go of the task, so what was said on it last is heard after it is settled, not before.
pub(super) enum After {
    /// Merged: its last words are listened to.
    Merged(Link),
    /// Taken by its host, but not landed yet.
    Taken(Link),
}

/// Asked for each merge: whether what it was wanted for still stands.
pub(super) type StandsStill<'a> = dyn Fn() -> Option<Stands> + Sync + 'a;

/// The commits here that a merge of a pull request as it stands would leave out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftOut {
    Nothing,
    /// They wait for Ship.
    ForShip,
    /// Althar was to send them, and hasn't.
    Unsent,
    /// Althar sent them only now: the pull request is past what was seen of it.
    SentNow,
}

/// What a pull request lacks that an agent's merge of it never leaves out, though the person's own Merge is their word for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lacks {
    /// Althar or its lead is to send it.
    Unsent,
    /// The project's rules leave pushing it to the person.
    Persons,
}

fn moved() -> Failed {
    ErrorCode::ChangedSinceSeen { what: None }.into()
}

/// The pull request beneath one in its stack, where that is open: the one from the branch its change goes into.
fn beneath(connection: &Connection, task_id: &str, url: &str) -> Result<Option<String>, ReadError> {
    first(
        connection,
        "SELECT l.url FROM repository_changes c JOIN folders w ON w.id = c.folder_id
            JOIN folders a ON a.task_id = w.task_id AND a.binding_id = w.binding_id AND a.toward = w.branch AND a.id <> w.id
            JOIN repository_changes ac ON ac.folder_id = a.id AND ac.pull_request_url = ?2
            JOIN external_links l ON l.url = c.pull_request_url AND l.kind = 'change' AND l.task_id = ?1
            WHERE w.task_id = ?1 AND l.state = 'open'
            ORDER BY l.created_at DESC LIMIT 1",
        [task_id, url],
        |row| row.get(0),
    )
}

impl Listening {
    /// Merges the task's pull request at the head the person saw. Stacked on others of the task's, those merge first, from the
    /// bottom, each at the head Althar showed them last, and this goes into what they went into. What follows is added to
    /// `after`, for each that merged, though a later one didn't.
    pub(super) async fn merge(
        &self,
        (task_id, head): (&str, &str),
        url: Option<&str>,
        without_queue: bool,
        after: &mut Vec<After>,
    ) -> Result<(), Failed> {
        let on = self.current(task_id, url).await?;
        if !on.seen.is_open() {
            return Ok(());
        }
        self.back_first(task_id).await?;
        let stack = self.stack_of(task_id, on.seen.url()).await?;
        let mut heads = vec![(on.seen.url().to_owned(), head.to_owned())];
        for url in &stack[1..] {
            let below = self.current(task_id, Some(url)).await?;
            let seen = below.seen.head_sha().ok_or_else(moved)?;
            heads.push((url.clone(), seen.to_owned()));
        }
        // Merged as it stands, any of them would leave out what waits for Ship, unreviewed; or what its lead left, which goes up
        // now as its turn's end would send it: its head is past what the person saw then, or its card says why it waits.
        match self.sent_first(task_id, &stack).await? {
            LeftOut::SentNow => return Err(moved()),
            LeftOut::Unsent => {
                let what = Some(ChangedSinceSeenWhat::Branch);
                return Err(ErrorCode::ChangedSinceSeen { what }.into());
            }
            LeftOut::Nothing | LeftOut::ForShip => {}
        }
        for url in &stack {
            let on = self.current(task_id, Some(url)).await?;
            if self.left_out(&on).await? == LeftOut::ForShip {
                let why = ShipRefusal::Held;
                return Err(ErrorCode::ShipRefused { why }.into());
            }
        }
        let stands = || None;
        self.merge_stack((task_id, &heads), stack, without_queue, (&stands, after))
            .await
    }

    /// Merges the task's pull request at its commit in `heads`, by address, whatever waits here past it: what the person's Ship,
    /// or Merge now, sent, or saw. Those beneath it in its stack merge first, each at its own there. `stands` is asked as each merge's intent is kept.
    pub(super) async fn merge_as_it_stands(
        &self,
        (task_id, url, heads): (&str, &str, &Heads),
        (stands, after): (&StandsStill<'_>, &mut Vec<After>),
    ) -> Result<(), Failed> {
        let on = self.current(task_id, Some(url)).await?;
        if !on.seen.is_open() {
            return Ok(());
        }
        self.back_first(task_id).await?;
        let stack = self.stack_of(task_id, on.seen.url()).await?;
        self.merge_stack((task_id, heads), stack, false, (stands, after))
            .await
    }

    /// The pull requests of the task's at `urls` and those open beneath each in its stack, from each down, once each; and the
    /// folders their commits come from.
    pub(super) async fn stacks_of(
        &self,
        task_id: &str,
        urls: &[String],
    ) -> Result<(Vec<String>, Vec<String>), Failed> {
        let (mut all, mut folders) = (Vec::new(), Vec::new());
        for url in urls {
            for url in self.stack_of(task_id, url).await? {
                if all.contains(&url) {
                    continue;
                }
                if let Some(folder) = self.worktree_of(task_id, &url).await?
                    && !folders.contains(&folder.id)
                {
                    folders.push(folder.id);
                }
                all.push(url);
            }
        }
        Ok((all, folders))
    }

    /// One and those beneath it in its stack that are open, from it down: two that go into each other are read once.
    pub(super) async fn stack_of(&self, task_id: &str, url: &str) -> Result<Vec<String>, Failed> {
        let mut stack = vec![url.to_owned()];
        loop {
            let (task, above) = (task_id.to_owned(), stack[stack.len() - 1].clone());
            let below = self.read(move |connection| beneath(connection, &task, &above));
            match below.await? {
                Some(below) if !stack.contains(&below) => stack.push(below),
                _ => return Ok(stack),
            }
        }
    }

    /// Merges a stack from the bottom, each at its commit in `heads`: the one Althar showed the person, or that its Ship kept.
    async fn merge_stack(
        &self,
        (task_id, heads): (&str, &Heads),
        mut stack: Vec<String>,
        without_queue: bool,
        (stands, after): (&StandsStill<'_>, &mut Vec<After>),
    ) -> Result<(), Failed> {
        while stack.len() > 1 {
            let Some(url) = stack.pop() else { break };
            let below = self.current(task_id, Some(&url)).await?;
            let head = head_of(heads, &url).ok_or_else(moved)?;
            self.merge_one(&below, head, false, (stands(), after))
                .await?;
            let below = self.current(task_id, Some(&url)).await?;
            if below.seen.state() != ChangeState::Merged {
                return self
                    .say_waits(task_id, &below.seen.name(), stack.into_iter().rev())
                    .await;
            }
        }
        let on = self.current(task_id, Some(&stack[0])).await?;
        if !on.seen.is_open() {
            return Ok(());
        }
        let head = head_of(heads, on.seen.url()).unwrap_or_default();
        self.merge_one(&on, head, without_queue, (stands(), after))
            .await
    }

    /// Sends what the task's lead left, where the project's rules have Althar send it, once what the person's turns committed is
    /// held for Ship. Where one of the pull requests at `urls` lacked something Althar was to send, a merge pressed before that
    /// is pressed again: it went up now (`SentNow`), or waits for the person from now, as its card says (`Unsent`).
    pub(super) async fn sent_first(
        &self,
        task_id: &str,
        urls: &[String],
    ) -> Result<LeftOut, Failed> {
        let mut unheld = self.hold_before_push(task_id).await?;
        let mut lacked = Vec::new();
        for url in urls {
            if let Some(folder) = self.worktree_of(task_id, url).await? {
                unheld.of(&folder.id)?;
            }
            let on = self.current(task_id, Some(url)).await?;
            if on.seen.is_open() && self.left_out(&on).await? == LeftOut::Unsent {
                lacked.push((url, on.seen.head_sha().map(str::to_owned)));
            }
        }
        if lacked.is_empty() {
            return Ok(LeftOut::Nothing);
        }
        self.push_left(task_id, Goes::Asked).await?;
        let mut left = LeftOut::Unsent;
        for (url, before) in lacked {
            let on = self.current(task_id, Some(url)).await?;
            // The person's own work, held for Ship as it was looked at.
            if self.left_out(&on).await? == LeftOut::ForShip {
                return Ok(LeftOut::ForShip);
            }
            if on.seen.head_sha() != before.as_deref() {
                left = LeftOut::SentNow;
            }
        }
        Ok(left)
    }

    /// The commits here that merging one as it stands would leave out: those that wait for Ship, which Ship alone sends, and
    /// those the project's rules have Althar send, which its lead's turn left. Where the rules leave a push to the person,
    /// their Merge is their word for it without them; as it is once their card said why what is there now waits for their push.
    pub(super) async fn left_out(&self, on: &Reached) -> Result<LeftOut, Failed> {
        let (task_id, url) = (on.link.task_id.as_str(), on.seen.url());
        let Some(folder) = self.worktree_of(task_id, url).await? else {
            return Ok(LeftOut::Nothing);
        };
        if !folder.path.exists() {
            return Ok(LeftOut::Nothing);
        }
        let (project, at) = (on.link.project_id.clone(), url.to_owned());
        let sent = self
            .read(move |connection| sent_to(connection, &project, &at))
            .await?;
        let known = [sent.as_deref(), on.seen.head_sha()];
        let ahead = self.ahead_of(&folder.path, None, &known).await?;
        let count = match ahead.standing {
            Standing::Ahead { count, .. } => Some(count),
            _ => None,
        };
        if folder.held_at.is_some() {
            return Ok(match count {
                Some(0) => LeftOut::Nothing,
                _ => LeftOut::ForShip,
            });
        }
        // One Althar can't send as it is waits for the person, as does what is on another branch in its folder.
        if count.unwrap_or_default() == 0
            || !on.link.listening
            || self.branch_in(&folder.path).await?.as_deref() != Some(folder.branch.as_str())
            || !self.sends(task_id, &on.link.project_id).await?
        {
            return Ok(LeftOut::Nothing);
        }
        let link = on.link.id.clone();
        let told = self
            .read(move |connection| held_at(connection, &link))
            .await?;
        Ok(match told.as_ref() == Some(&ahead.head) {
            true => LeftOut::Nothing,
            false => LeftOut::Unsent,
        })
    }

    /// What the pull request lacks of its task's branch, where merging it as it stands isn't the person's own word: each time,
    /// whoever is to push it and whatever its card said already. What waits for Ship is `left_out`'s, and one the task stepped
    /// back from stays as it is.
    pub(super) async fn lacks(&self, on: &Reached) -> Result<Option<Lacks>, Failed> {
        let (task_id, url) = (on.link.task_id.as_str(), on.seen.url());
        let Some(folder) = self.worktree_of(task_id, url).await? else {
            return Ok(None);
        };
        if !on.link.listening || !folder.path.exists() {
            return Ok(None);
        }
        let (project, at, task) = (
            on.link.project_id.clone(),
            url.to_owned(),
            task_id.to_owned(),
        );
        let read = self.read(move |connection| {
            let sent = sent_to(connection, &project, &at)?;
            Ok((sent, kept_open(connection, &task)?))
        });
        let (sent, stays) = read.await?;
        let known = [sent.as_deref(), on.seen.head_sha()];
        let ahead = self.ahead_of(&folder.path, None, &known).await?;
        if stays
            || !matches!(ahead.standing, Standing::Ahead { count, .. } if count > 0)
            || self.branch_in(&folder.path).await?.as_deref() != Some(folder.branch.as_str())
        {
            return Ok(None);
        }
        let rules = self.policies.current(&on.link.project_id).await?.rules;
        Ok(Some(match rules.pushes_commits() {
            true => Lacks::Unsent,
            false => Lacks::Persons,
        }))
    }

    /// Whether Althar would send what the task's lead left on its branch: its project's rules say so, and neither its lead, at a
    /// turn, nor its plan or its Ship, publishing, nor a conflict's round is to.
    async fn sends(&self, task_id: &str, project_id: &str) -> Result<bool, Failed> {
        let task = task_id.to_owned();
        let read = self.read(move |connection| {
            let waits = kept_open(connection, &task)?
                || is_publishing(connection, &task)?
                || is_under_way(connection, &task, None)?;
            Ok((led(connection, &task)?, waits))
        });
        let (Some((thread_id, state)), false) = read.await? else {
            return Ok(false);
        };
        if state != "open" || self.going.at_turn(&thread_id) {
            return Ok(false);
        }
        let rules = self.policies.current(project_id).await?.rules;
        Ok(rules.pushes_commits())
    }

    /// Each above one that didn't merge yet waits for the one below it, from the bottom, a line each.
    async fn say_waits(
        &self,
        task_id: &str,
        below: &str,
        above: impl Iterator<Item = String>,
    ) -> Result<(), Failed> {
        let mut below = below.to_owned();
        for url in above {
            let on = self.current(task_id, Some(&url)).await?;
            let name = on.seen.name();
            let said = format!("{name} merges once {below} below it has: press Merge again then.");
            self.ledger
                .write(None, move |writing: &Writing<'_>| {
                    show(writing, &on.link, &line(said))
                })
                .await?;
            below = name;
        }
        Ok(())
    }

    /// Merges one at the head the person saw, a draft marked ready first. One that moved on since, by a push now or while its host
    /// merges, isn't merged, and the person looks again. In its target's merge queue, it is kept so, and merges once the queue's
    /// checks pass.
    async fn merge_one(
        &self,
        on: &Reached,
        head: &str,
        without_queue: bool,
        (stands, after): (Option<Stands>, &mut Vec<After>),
    ) -> Result<(), Failed> {
        let (host, repository) = (on.host.as_ref(), &on.repository);
        let read = host.change(repository, on.seen.number(), true).await?;
        if read.state != ChangeState::Open || read.left_queue == Some(Some(LeftQueue::Merged)) {
            return self.look(&on.link).await.map(|_| ());
        }
        // Put in its merge queue from outside Althar before a turn heard it, it isn't merged again.
        if read.queued == Some(true) && !without_queue {
            return self.queued(on, &read).await;
        }
        if read.head_sha.as_deref() != Some(head) {
            return Err(moved());
        }
        self.goes_home(on, &read).await?;
        let ready = match read.draft {
            true => self.ready(on, read).await?,
            false => read,
        };
        let seen = ChangeRequest {
            head_sha: Some(head.to_owned()),
            ..ready
        };
        // A merge at another head is another merge, as is one after the merge queue took it out.
        let mut key = format!("merge:{}:{head}", on.link.id);
        let left = on.seen.times("leftQueue");
        if left > 0 {
            key.push_str(&format!(":{left}"));
        }
        if without_queue {
            key.push_str(":without_queue");
        }
        let number = on.seen.number().0;
        let request = match without_queue {
            true => fields! { "number" => number, "head" => head, "bypassQueue" => true },
            false => fields! { "number" => number, "head" => head },
        };
        let mut merging = on.action("merge", key, request);
        merging.retryable = false;
        // Read open just now, and in no queue: a merge asked for before this long, whatever became of the answer, didn't land.
        merging.again = Some(Again {
            after: Some(LANDING_EVERY * LANDING_TURNS),
            done: |kept| kept.text_of("state") == Some("merged"),
        });
        let asking = async {
            if without_queue {
                match host.merge_without_queue(repository, &seen) {
                    Some(asked) => asked.await,
                    None => Err(ConnectorFailed::new(
                        host.product(),
                        Reason::Rejected,
                        "This host does not support merging without its queue.",
                    )),
                }
            } else {
                host.merge(repository, &seen, Default::default()).await
            }
        };
        let merged = match self.outside.act(merging, stands, |_| true, asking).await {
            // Its head moved while its host merged.
            Err(Failed::Host(failed)) if failed.status == Some(409) => return Err(moved()),
            merged => merged?,
        };
        if merged.state == ChangeState::Merged {
            self.seen_now(on, &merged, None).await?;
            after.push(After::Merged(on.link.clone()));
            return Ok(());
        }
        if merged.queued == Some(true) {
            return self.queued(on, &merged).await;
        }
        if merged.state == ChangeState::Open {
            after.push(After::Taken(on.link.clone()));
        }
        // Its host has taken the merge: a look that fails now is made again by the next turn, and says nothing against it.
        if let Err(error) = self.look(&on.link).await {
            tracing::warn!(%error, "Could not look at a pull request after its merge was asked for");
        }
        Ok(())
    }

    /// One in its merge queue, kept so and said once, in one piece.
    async fn queued(&self, on: &Reached, read: &ChangeRequest) -> Result<(), Failed> {
        let said = (!on.seen.is("queued")).then(|| queued_note(&on.seen.name(), on.seen.target()));
        self.seen_now(on, read, said).await?;
        if let Err(error) = self.look(&on.link).await {
            tracing::warn!(%error, "Could not look at a pull request in its merge queue");
        }
        Ok(())
    }

    /// What follows a merge once the task is let go of.
    pub(super) async fn after_merge(&self, after: After) {
        match after {
            After::Merged(link) => {
                let looked = self.locks.with_lock(&link.task_id, self.look(&link)).await;
                if let Err(error) = looked {
                    tracing::warn!(%error, "Could not listen to a merged pull request");
                }
            }
            After::Taken(link) => self.landing(&link).await,
        }
    }

    /// Asked about every few seconds for a while, so its task settles once it has landed. A look that fails is made again next
    /// time; past the minute, listening as ever hears it land.
    async fn landing(&self, link: &Link) {
        let how = self.begins();
        for _ in 0..LANDING_TURNS {
            self.clock.sleep(LANDING_EVERY).await;
            // What it goes into is fetched once for all of these.
            let looking = async {
                let (task, id) = (link.task_id.clone(), link.id.clone());
                let links = self
                    .read(move |connection| links_of(connection, &task))
                    .await?;
                let now = links.into_iter().find(|one| one.id == id);
                match now {
                    Some(now) if now.seen()?.is_open() => {
                        self.listen(&now, how).await.map(|_| true)
                    }
                    _ => Ok::<_, Failed>(false),
                }
            };
            match Box::pin(looking).await {
                Ok(true) => {}
                Ok(false) => return,
                Err(error) => tracing::warn!(%error, "Could not hear whether a merge landed"),
            }
        }
    }
}
