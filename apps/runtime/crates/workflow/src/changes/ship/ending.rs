//! A Ship's ending (`conclude`, `shipEnding`, `shipOver`, packages/runtime/src/workflow/runs/runs.ts and runShipping.ts): each
//! open pull request takes what waits for it; where the last merged or closed with commits after it, the next opens, and where
//! there was none, the first. The holds go once it is up. Then as far as its route goes, and the next of the task's changes
//! ships. One that can't go needs the person.
//!
//! All of it goes by what the run kept as it was admitted, never by the branch as it is by then: a retry, or the next launch,
//! sends exactly what the person shipped, and nothing that went already.

use std::sync::Arc;

use althar_domain::RunState;
use althar_kit::errors::{ErrorCode, PushRefusal};
use althar_record::json::Json;
use althar_record::{Cause, Writing, fields, sql};
use althar_rt_place::worktrees::first_write::unbranched;
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::Content;
use althar_rt_store::plan_parameters::TaskEnd;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, content};

use super::parameters::Ship;
use super::pressing::reopened_to_ship;
use super::queue::Before;
use super::records::{Attempt, PUBLISH, Run, attempt_state};
use crate::changes::guarded::{Theirs, nothing_went_up};
use crate::changes::holding::kept_open;
use crate::changes::open_change::{opened_of, summary_of};
use crate::changes::plan_ending::published_json;
use crate::changes::publishing::{Of, Published};
use crate::changes::records::{Snapshot, seen_of};
use crate::changes::shipping::{Went, commits_word};
use crate::changes::{Inner, cut_short};
use crate::failed::Failed;

/// What a Ship did, for its record and its thread, until it is over.
#[derive(Clone)]
pub(super) struct Over {
    said: Content,
    output: Json,
    /// Whether what went up is still to be said.
    say: bool,
}

/// What a Ship sent.
#[derive(Default)]
struct Sent {
    /// What it leaves to the person, as they read it.
    left: Vec<String>,
    went: Vec<Went>,
    published: Option<Vec<Published>>,
}

fn end_of(text: Option<&str>) -> Option<TaskEnd> {
    match text? {
        "draft" => Some(TaskEnd::Draft),
        "ready" => Some(TaskEnd::Ready),
        "none" => Some(TaskEnd::None),
        _ => None,
    }
}

/// Several, as they are said: one and another.
fn both(names: impl Iterator<Item = String>) -> String {
    names.collect::<Vec<_>>().join(" and ")
}

impl Inner {
    /// Whether Althar is stopping: what is still to be sent waits for the next launch, which carries on from what went.
    pub(super) fn cut(&self) -> Result<(), Failed> {
        match self.listening.scope.is_closed() {
            true => Err(cut_short()),
            false => Ok(()),
        }
    }

    /// What went wrong, in words for the task's thread, as a sentence.
    pub(super) fn said(&self, failed: Failed) -> String {
        (self.listening.says)(failed)
    }

    pub(super) async fn ship_of(&self, run: &Run) -> Result<Ship, Failed> {
        let run = run.clone();
        let ship = self.listening.read(move |connection| run.ship(connection));
        let none = || Failed::Refused("Ship has no accepted code boundary.".into());
        ship.await?.ok_or_else(none)
    }

    /// Carries a Ship to its end, with its task's lock held: what stops it leaves it to the person, or, as Althar stops, to the
    /// next launch. `cause`: the command that has it begin again.
    pub(super) async fn concludes(self: &Arc<Self>, run: &Run, cause: Option<Cause>) {
        if let Err(error) = self.conclude(run, cause).await
            && self.cut().is_ok()
        {
            tracing::warn!(%error, "Could not end a Ship");
        }
    }

    async fn conclude(self: &Arc<Self>, run: &Run, cause: Option<Cause>) -> Result<(), Failed> {
        self.cut()?;
        let (its, device) = (run.clone(), self.listening.instance.device_id.clone());
        let read = self.listening.read(move |connection| {
            let none = unbranched(connection, &device, &its.task)?;
            Ok((none, its.plan(connection)?))
        });
        let (unbranched, plan) = read.await?;
        // A quick task whose lead changed nothing in the repository has no branch, and nothing to send anywhere: it is done.
        if unbranched {
            return self.finish(run).await;
        }
        // It ends as its plan does, or as the project's, where it says none. Work kept here goes up as a draft once the person
        // ships it.
        let mut end = plan.text_of("end").map(str::to_owned);
        if end.is_none() {
            end = match super::parameters::is(&plan, "here") {
                true => Some("draft".to_owned()),
                false => {
                    let of = (run.project.as_str(), run.task.as_str());
                    self.listening.end_for(of, true).await?
                }
            };
        }
        let end = end.map(|end| {
            if end == "here" {
                "draft".to_owned()
            } else {
                end
            }
        });
        let (its, system) = (run.clone(), self.listening.instance.system_id.clone());
        let ends = end.clone();
        let beginning = move |writing: &Writing<'_>| {
            let begun = its.publishes(writing, &system, ends.as_deref())?;
            touch_card(writing, &its.task)?;
            Ok::<_, ActError>(begun)
        };
        let Some(attempt) = self.listening.ledger.write(cause, beginning).await? else {
            return Ok(());
        };
        let Err(failed) = self.ending(run, &attempt, end_of(end.as_deref())).await else {
            return Ok(());
        };
        self.cut()?;
        self.stuck(run, &attempt, failed).await
    }

    /// Its publishing went no further: its task needs the person, with why.
    async fn stuck(&self, run: &Run, attempt: &Attempt, failed: Failed) -> Result<(), Failed> {
        let not_connected = matches!(&failed, Failed::Act(ActError::Refused(code)) if matches!(**code, ErrorCode::NotConnected { .. }));
        // A push refused on its way to a pull request open already: named, as nothing was being opened; one its merge queue held is
        // tried again by taking it out first.
        let refused = match &failed {
            Failed::Push(refused) => Some(refused.why),
            _ => None,
        };
        let into = match refused {
            None => None,
            Some(_) => {
                let open = self.open_of(run).await.unwrap_or_default();
                Some(both(open.iter().map(Snapshot::name))).filter(|names| !names.is_empty())
            }
        };
        tracing::warn!(error = %failed, "A Ship’s work didn’t go up");
        let detail = Some(self.said(failed)).filter(|said| !said.is_empty());
        let why = fields! {
            "step" => PUBLISH,
            "why" => if not_connected { "not_connected" } else { "failed_to_start" },
            "detail" => detail,
            "agentId" => Json::Null,
            "round" => 0,
            "open" => 0,
            "into" if into,
            "queued" if (refused == Some(PushRefusal::Queued)).then_some(true),
        };
        self.asks_person(run, attempt, why).await
    }

    pub(super) async fn asks_person(
        &self,
        run: &Run,
        attempt: &Attempt,
        why: Json,
    ) -> Result<(), Failed> {
        let (run, attempt) = (run.clone(), attempt.clone());
        let instance = &self.listening.instance;
        let (system, person) = (instance.system_id.clone(), instance.person_id.clone());
        let asking =
            move |writing: &Writing<'_>| run.asks(writing, (&system, &person), &attempt, &why);
        Ok(self.listening.ledger.write(None, asking).await?)
    }

    /// The task's open pull requests, as they were heard last.
    async fn open_of(&self, run: &Run) -> Result<Vec<Snapshot>, Failed> {
        let task = run.task.clone();
        let mut seen = self
            .listening
            .read(move |connection| seen_of(connection, &task))
            .await?;
        seen.retain(Snapshot::is_open);
        Ok(seen)
    }

    /// Whether a pull request of the task's stands open, whether or not what was heard of it last reads.
    async fn stands_open(&self, run: &Run) -> Result<bool, Failed> {
        let task = run.task.clone();
        let read = self.listening.read(move |connection| {
            let open = "SELECT 1 FROM external_links WHERE task_id = ?1 AND kind = 'change' AND state = 'open' LIMIT 1";
            first(connection, open, [task], |_| Ok(()))
        });
        Ok(read.await?.is_some())
    }

    /// Whether a review of it was read to its end: taken off as it waited, or stopped, it wasn't.
    async fn is_read(&self, run: &Run) -> Result<bool, Failed> {
        let execution = run.execution.clone();
        let read = self.listening.read(move |connection| {
            let read = "SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id
                WHERE n.execution_id = ?1 AND n.node_key = 'review' AND a.state = 'succeeded' LIMIT 1";
            first(connection, read, [execution], |_| Ok(()))
        });
        Ok(read.await?.is_some())
    }

    async fn ending(
        self: &Arc<Self>,
        run: &Run,
        attempt: &Attempt,
        end: Option<TaskEnd>,
    ) -> Result<(), Failed> {
        let mut ship = self.ship_of(run).await?;
        // Already waiting to merge before Althar stopped: it carries on waiting, with nothing said again.
        let resumed = ship.at.as_deref() == Some("merge");
        let task = run.task.clone();
        let left_open = self
            .listening
            .read(move |connection| kept_open(connection, &task));
        // One that ends with its branch while its pull request stands open (a change stepped back to prototyping) waits on the
        // branch: pushing it would send its work there.
        let keeps_open = end == Some(TaskEnd::None) && left_open.await?;
        let kept = match keeps_open {
            true => self.open_of(run).await?,
            false => Vec::new(),
        };
        // One that stands open and can't be read, as a newer Althar kept it, can't be named, but is no reason to push to it.
        if keeps_open && self.stands_open(run).await? {
            ship.stays = true;
        }
        // Nor does one send whose task came to stay here as it shipped, or that only reads.
        let sends = !ship.review_only && !ship.stays && kept.is_empty();
        // A new pull request opens as far as its route goes: a draft for a push, ready for review beyond.
        let opens = match (end, ship.far()) {
            (Some(TaskEnd::Draft | TaskEnd::Ready), Some("push")) => Some(TaskEnd::Draft),
            (Some(TaskEnd::Draft | TaskEnd::Ready), Some(_)) => Some(TaskEnd::Ready),
            _ => end,
        };
        let sent = match sends {
            true => self.sends(run, attempt, ship.clone(), opens).await?,
            false => Sent::default(),
        };
        let ship = match sends {
            true => {
                let mut now = self.ship_of(run).await?;
                now.leaves_out();
                self.listening
                    .release_holds(&run.task, now.sending())
                    .await?;
                now
            }
            false => ship,
        };
        self.say_shipped(run, &ship, &sent.went).await?;
        let is_read = ship.review_only && self.is_read(run).await?;
        let said = said_of(&ship, &kept, &sent, is_read);
        let output = fields! {
            "shipped" => Json::List(sent.went.iter().map(Went::json).collect()),
            "published" if sent.published.as_deref().map(published_json),
        };
        let mut over = Over {
            said,
            output,
            say: !resumed,
        };
        if sends {
            let urls = self.scope_of(run, &ship).await?;
            if self.goes_as_far(run, &["ready", "merge"]).await? {
                self.ready_stop(run, &urls).await?;
            }
            if self.goes_as_far(run, &["merge"]).await? {
                let waiting = self.merge_stop(run, &urls, resumed).await?;
                if !waiting.is_empty() {
                    // What went up is said now; the run stays under way at its merge stop, and ends once each has merged or can't.
                    if over.say {
                        let (its, said) = (run.clone(), over.said.clone());
                        let saying = move |writing: &Writing<'_>| its.say(writing, &said);
                        self.listening.ledger.write(None, saying).await?;
                    }
                    over.say = false;
                    self.awaits_merge(run.clone(), attempt.clone(), over, waiting);
                    return Ok(());
                }
            }
        }
        self.ship_over(run, attempt, &over).await
    }

    /// Each commit it is to send, by the copies its review read where it had one, kept on its run once each is found.
    async fn accepted_heads(&self, run: &Run, ship: &mut Ship) -> Result<(), Failed> {
        if ship.heads.is_none() && ship.snapshots.is_none() {
            // An older Ship cut short kept no commits: a copy its review read can say them; nothing else can.
            let execution = run.execution.clone();
            let saved = self.listening.read(move |connection| {
                rows(
                    connection,
                    "SELECT s.folder_id, s.commit_sha FROM folder_snapshots s JOIN node_attempts a ON a.id = s.node_attempt_id
                      JOIN nodes n ON n.id = a.node_id WHERE n.execution_id = ?1 AND n.node_key = 'review'
                        AND a.state = 'succeeded' AND s.commit_sha IS NOT NULL ORDER BY s.taken_at, s.rowid",
                    [execution],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
            });
            let mut kept: Vec<(String, String)> = Vec::new();
            for (folder, commit) in saved.await? {
                kept.retain(|(one, _)| *one != folder);
                kept.push((folder, commit));
            }
            if kept.is_empty() {
                let why = "This interrupted Ship saved no accepted code boundary. Its work stays held; start a fresh Ship to review it.";
                return Err(Failed::Refused(why.into()));
            }
            ship.snapshots = Some(kept);
        }
        let Some(snapshots) = ship.snapshots.take() else {
            return Ok(());
        };
        let heads = ship.heads.take().unwrap_or_default();
        let heads = self
            .listening
            .reviewed_heads(&run.task, (heads, &snapshots))
            .await?;
        let kept = heads
            .iter()
            .map(|(folder, head)| (folder.clone(), head.as_str().into()));
        let (id, kept) = (run.id.clone(), Json::Fields(kept.collect()).text());
        let keeping = move |writing: &Writing<'_>| {
            writing.run(
                sql!(
                    "UPDATE runs SET parameters = json_remove(json_set(parameters, '$.ships.heads', json(?1)), '$.ships.snapshots'), revision = revision + 1 WHERE id = ?2"
                ),
                (kept, id),
            )?;
            Ok::<_, ActError>(())
        };
        self.listening.ledger.write(None, keeping).await?;
        ship.heads = Some(heads);
        Ok(())
    }

    /// Sends what waits to the open pull requests, and opens the others.
    async fn sends(
        &self,
        run: &Run,
        attempt: &Attempt,
        mut ship: Ship,
        opens: Option<TaskEnd>,
    ) -> Result<Sent, Failed> {
        let listening = &self.listening;
        let task = run.task.as_str();
        if ship.rebranching {
            let why = "An earlier version of Althar stopped while this Ship moved a branch. Its work stays held; start a fresh Ship to send it.";
            return Err(Failed::Refused(why.into()));
        }
        // What its lead did on its worker since, fixing what the review found, comes back before anything goes up.
        listening.back_first(task).await?;
        self.accepted_heads(run, &mut ship).await?;
        self.cut()?;
        let known = ship.left.clone();
        let theirs = self.leaves_theirs(run, &mut ship).await?;
        let went = listening.ship_to_open(task, ship.sending()).await?;
        let is_left = |folder: &String| theirs.iter().any(|one| one.folder == *folder);
        let is_its = |folder: &String| {
            ship.only.as_ref().is_none_or(|only| only.contains(folder)) && !is_left(folder)
        };
        let after = listening.unshipped_of(task).await?;
        let after = after.iter().any(|one| is_its(&one.folder_id));
        // A change of several with no pull request yet opens its first; one whose last merged or closed, its next.
        let of = task.to_owned();
        let read = listening.read(move |connection| {
            let fresh: Vec<String> = rows(
                connection,
                "SELECT w.id FROM folders w WHERE w.task_id = ?1 AND w.access = 'write' AND w.state = 'ready'
                        AND NOT EXISTS (SELECT 1 FROM repository_changes c WHERE c.folder_id = w.id AND c.pull_request_url IS NOT NULL)",
                [&of],
                |row| row.get(0),
            )?;
            Ok((fresh, seen_of(connection, &of)?.len()))
        });
        let (fresh, opened) = read.await?;
        let fresh = ship.only.is_some() && fresh.iter().any(is_its);
        let unknown = theirs.iter().any(|one| !known.contains(&one.folder));
        let left: Vec<String> = theirs.iter().map(|one| one.said.clone()).collect();
        let Some(end) = opens.filter(|_| after || fresh) else {
            // Refused whole only where nothing else is left to go, nor went by an earlier try.
            if went.is_empty() && ship.next.is_empty() && unknown {
                self.keeps_left(run, &known, None).await?;
                return Err(nothing_went_up(&left));
            }
            return Ok(Sent {
                left,
                went,
                published: None,
            });
        };
        self.cut()?;
        // Its new work going out, a merged task is open again, until that merges too: were it settled since its Ship began.
        let (its, id, system) = (
            run.clone(),
            attempt.id.clone(),
            listening.instance.system_id.clone(),
        );
        let opening = move |writing: &Writing<'_>| {
            let goes = writing.read(|connection| {
                let state = attempt_state(connection, &id)?;
                Ok::<_, ActError>(state.as_deref() == Some("running") && its.is_going(connection)?)
            })?;
            if goes {
                let of = (its.project.as_str(), its.task.as_str());
                reopened_to_ship(writing, of, &system, "runShipping.shipEnding")?;
            }
            Ok::<_, ActError>(goes)
        };
        if !listening.ledger.write(None, opening).await? {
            return Err(cut_short());
        }
        let publishing = listening.publish(Of {
            project_id: &run.project,
            task_id: task,
            run_id: &run.id,
            again: opened > 0 && !fresh && end != TaskEnd::None,
            end,
            shipping: Some(ship.sending()),
            up_to: None,
            only: None,
        });
        let published = Some(publishing.await?);
        Ok(Sent {
            left,
            went,
            published,
        })
    }

    /// Takes out of a Ship what of it is the person's to push, as its hosts say now, and says which: kept on its run before
    /// anything goes up, so what it leaves is none of its later stops', nor of the Ships after it.
    async fn leaves_theirs(&self, run: &Run, ship: &mut Ship) -> Result<Vec<Theirs>, Failed> {
        let (listening, task) = (&self.listening, run.task.as_str());
        let its = ship.heads.iter().flatten().map(|(folder, _)| folder);
        let its = its.filter(|folder| ship.sending().head_of(folder).is_some());
        let its: Vec<String> = its.chain(&ship.left).cloned().collect();
        let mut theirs = listening.theirs_of(task, Some(&its)).await?;
        // Of what ships after it only what its host answers for: the rest is asked about as it ships.
        let after: Vec<String> = (ship.next.iter())
            .flat_map(|group| group.split(',').map(str::to_owned))
            .collect();
        if !after.is_empty() {
            theirs.extend(
                listening
                    .theirs_of(task, Some(&after))
                    .await
                    .unwrap_or_default(),
            );
        }
        if theirs.is_empty() {
            return Ok(theirs);
        }
        for one in &theirs {
            if !ship.left.contains(&one.folder) {
                ship.left.push(one.folder.clone());
            }
        }
        let goes = |folder: &&str| theirs.iter().all(|one| one.folder != **folder);
        let had_next = !ship.next.is_empty();
        let rest = ship.next.iter().map(|group| {
            let rest: Vec<&str> = group.split(',').filter(goes).collect();
            rest.join(",")
        });
        ship.next = rest.filter(|group| !group.is_empty()).collect();
        self.keeps_left(run, &ship.left, had_next.then_some(&ship.next))
            .await?;
        let gone: Vec<String> = theirs.iter().map(|one| one.folder.clone()).collect();
        ship.without(&gone);
        Ok(theirs)
    }

    async fn keeps_left(
        &self,
        run: &Run,
        left: &[String],
        next: Option<&Vec<String>>,
    ) -> Result<(), Failed> {
        let kept =
            fields! { "ships" => fields! { "left" => left.to_vec(), "next" if next.cloned() } };
        let (id, kept) = (run.id.clone(), kept.text());
        let keeping = move |writing: &Writing<'_>| {
            writing.run(
                sql!(
                    "UPDATE runs SET parameters = json_patch(parameters, ?1), revision = revision + 1 WHERE id = ?2"
                ),
                (kept, id),
            )?;
            Ok::<_, ActError>(())
        };
        Ok(self.listening.ledger.write(None, keeping).await?)
    }

    /// Each change of several that shipped, a stamped row of the thread's: its name, and the pull request it went to. With one
    /// change, the thread's line on its pull request says it.
    async fn say_shipped(&self, run: &Run, ship: &Ship, went: &[Went]) -> Result<(), Failed> {
        let ones = ship.only.iter().flatten();
        for id in ones.filter(|id| !ship.left.contains(id)) {
            let id = id.clone();
            let read = self.listening.read(move |connection| {
                first::<(Option<String>, String, Option<i64>, Option<String>, Option<String>)>(
                    connection,
                    "SELECT w.name, w.branch, json_extract(l.snapshot, '$.number') AS number, json_extract(l.snapshot, '$.words.short') AS short,
                  json_extract(l.snapshot, '$.words.prefix') AS prefix
                FROM folders w
                LEFT JOIN repository_changes c ON c.rowid = (
                  SELECT max(x.rowid) FROM repository_changes x WHERE x.folder_id = w.id AND x.pull_request_url IS NOT NULL)
                LEFT JOIN external_links l ON l.url = c.pull_request_url AND l.kind = 'change' AND l.task_id = w.task_id
                WHERE w.id = ?1",
                    [id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
                )
            });
            let Some((change, branch, Some(number), short, prefix)) = read.await? else {
                continue;
            };
            let (short, prefix) = (
                short.as_deref().unwrap_or("PR"),
                prefix.as_deref().unwrap_or("#"),
            );
            let place = format!("{short} {prefix}{number}");
            let count = went.iter().find(|sent| sent.change == change);
            let count = count
                .map(|sent| format!(", {}", commits_word(sent.count)))
                .unwrap_or_default();
            let name = change.unwrap_or(branch);
            let said = content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => format!("Shipped · {name}{count} to {place}."),
                "description" => Json::Null,
                "step" => fields! {
                    "kind" => "shipped",
                    "name" => name.as_str(),
                    "branch" => place.as_str(),
                    "toward" => Json::Null,
                },
            );
            let its = run.clone();
            let saying = move |writing: &Writing<'_>| its.say(writing, &said);
            self.listening.ledger.write(None, saying).await?;
        }
        Ok(())
    }

    /// The task's open pull requests a Ship sends to, by address: those of the change it ships, or all of them, but those it
    /// leaves to the person.
    async fn scope_of(&self, run: &Run, ship: &Ship) -> Result<Vec<String>, Failed> {
        let open = self.open_of(run).await?;
        let mut open: Vec<String> = open.iter().map(|one| one.url().to_owned()).collect();
        if ship.only.is_some() || !ship.left.is_empty() {
            let task = run.task.clone();
            let ours = self.listening.read(move |connection| {
                rows::<(String, String)>(
                    connection,
                    "SELECT c.folder_id, c.pull_request_url AS url FROM repository_changes c JOIN folders w ON w.id = c.folder_id
            WHERE w.task_id = ?1 AND c.pull_request_url IS NOT NULL",
                    [task],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
            });
            let ours = ours.await?;
            let any = |url: &String, among: &[String]| {
                (ours.iter()).any(|(folder, its)| its == url && among.contains(folder))
            };
            open.retain(|url| {
                ship.only.as_ref().is_none_or(|only| any(url, only)) && !any(url, &ship.left)
            });
        }
        Ok(open)
    }

    /// A run that sends nothing is over.
    pub(super) async fn finish(&self, run: &Run) -> Result<(), Failed> {
        let (its, system) = (run.clone(), self.listening.instance.system_id.clone());
        let ending = move |writing: &Writing<'_>| its.ends(writing, &system, RunState::Succeeded);
        self.listening.ledger.write(None, ending).await?;
        self.listening.rest(&run.task).await;
        let task = run.task.clone();
        let touching = move |writing: &Writing<'_>| touch_card(writing, &task);
        Ok(self.listening.ledger.write(None, touching).await?)
    }

    /// A Ship is over: its publish step and its run end, what went up said where it wasn't yet, its task back where its card
    /// reads it; and the next change waiting ships now, in a Ship of its own, on the same route. Where its end can't be kept it
    /// isn't over, and what it sent is up.
    pub(super) async fn ship_over(
        self: &Arc<Self>,
        run: &Run,
        attempt: &Attempt,
        over: &Over,
    ) -> Result<(), Failed> {
        let listening = &self.listening;
        let (its, attempt, over) = (run.clone(), attempt.clone(), over.clone());
        let system = listening.instance.system_id.clone();
        let ending = move |writing: &Writing<'_>| {
            let said = over.say.then_some(&over.said);
            its.succeeds(writing, &system, &attempt, &over.output, said)
        };
        listening.ledger.write(None, ending).await?;
        listening.rest(&run.task).await;
        if let Err(error) = listening.settle_if_done(&run.task).await {
            tracing::warn!(%error, "Could not settle a task after its Ship");
        }
        let task = run.task.clone();
        let touching = move |writing: &Writing<'_>| touch_card(writing, &task);
        if let Err(error) = listening.ledger.write(None, touching).await {
            tracing::warn!(%error, "Could not show a Ship is over");
        }
        self.wake.offer(Some(run.task.clone()));
        match self.ship_of(run).await {
            Ok(ship) if !ship.next.is_empty() => self.ships_next(Before {
                run: run.id.clone(),
                project: run.project.clone(),
                task: run.task.clone(),
                ship,
            }),
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "Could not read what ships next"),
        }
        Ok(())
    }
}

/// What a Ship says it did.
fn said_of(ship: &Ship, kept: &[Snapshot], sent: &Sent, is_read: bool) -> Content {
    let went = sent.went.iter();
    let went: Vec<String> = went
        .map(|one| format!("{} to {}", commits_word(one.count), one.to))
        .collect();
    let mut summary = match went.is_empty() {
        true => String::new(),
        false => format!("Shipped {}.", went.join(", ")),
    };
    let opened = sent.published.as_deref().map(summary_of);
    for said in opened.iter().chain(&sent.left) {
        if !summary.is_empty() {
            summary.push(' ');
        }
        summary.push_str(said);
    }
    if summary.is_empty() {
        summary = if !kept.is_empty() {
            let stay = if kept.len() == 1 { "stays" } else { "stay" };
            let names = both(kept.iter().map(Snapshot::name));
            format!(
                "Kept on its branch here: {names} {stay} as it is, and nothing more goes to it until it ends in a pull request again."
            )
        } else if ship.stays {
            "Kept here: nothing went up.".to_owned()
        } else if ship.review_only && is_read {
            "Reviewed.".to_owned()
        } else if ship.review_only {
            "Not reviewed.".to_owned()
        } else {
            "Shipped.".to_owned()
        };
    }
    content!(StepResult;
        "step" => PUBLISH,
        "round" => 0,
        "summary" => summary,
        "change" if sent.published.as_deref().and_then(opened_of),
    )
}
