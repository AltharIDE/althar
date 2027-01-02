//! A step of a press's taken (`step`, `actionOf`, `act`, `refusal`, packages/runtime/src/coordinator/mergeLine.ts): put in its
//! host's queue or train, auto-merge turned on, or merged, on the read just made of it.

use std::collections::HashMap;

use althar_connectors::errors::{ConnectorFailed, Reason};
use althar_connectors::model::{ChangeRequest, ChangeState, MergeHow};
use althar_kit::clock::iso_of_millis;
use althar_kit::js::patterns;
use althar_record::json::Json;
use althar_record::{Writing, fields};
use althar_rt_place::code_hosts::check_logs::host_name;
use althar_rt_store::ReadError;
use althar_tools::access::Access;
use futures_util::future::BoxFuture;

use super::Line;
use super::card::Stands;
use super::entries::Entry;
use super::look::{Look, Next, or_null};
use super::notes::note;
use super::press::stands;
use super::words::{HELD, PUSHED, UNSENT, astray, queue_words, short, unstopped};
use crate::changes::merging::{Lacks, LeftOut};
use crate::errands::seen_in;
use crate::errands::taking::{
    Answer, Asked, Fresh, MAY_LAND_FOR, MERGE, NotTaken, Now, Sending, Takes,
};
use crate::failed::{Failed, refusal, refused};

patterns! {
    A_QUEUE = any_case(r"queue|train");
}

/// A merge step, as the errands take it.
struct Merging<'a> {
    line: &'a Line,
    project_id: &'a str,
    entry: &'a Entry,
    seen: Option<Look>,
    /// Why it comes back to the person, where it can't go on.
    back: Option<String>,
}

impl Takes for Merging<'_> {
    fn read(&mut self) -> BoxFuture<'_, Result<Fresh, Failed>> {
        Box::pin(async {
            let line = self.line.entries(self.project_id).await?;
            let seen = self.line.look(self.project_id, self.entry, &line).await?;
            Ok(self.seen.insert(seen).fresh())
        })
    }

    fn act<'a>(
        &'a mut self,
        _: &'a Fresh,
        sending: Sending<'a>,
    ) -> BoxFuture<'a, Result<Answer, NotTaken>> {
        Box::pin(async {
            let Some(seen) = self.seen.clone() else {
                return Err(NotTaken::Unsent("Nothing was read to act on.".to_owned()));
            };
            let (line, entry) = (self.line, self.entry);
            let back = &mut self.back;
            let Some(task_id) = &entry.task_id else {
                return line
                    .merge_step((self.project_id, entry), &seen, sending, back)
                    .await;
            };
            let merging = async {
                // Its lead's work on its worker comes back first, so the pull request has all of it.
                line.changes.work_is_back(task_id).await?;
                if !entry.pressed {
                    let left = line.changes.left_out_now(task_id, &entry.target).await?;
                    if let Some(why) = left_out(left, &seen) {
                        return Err(NotTaken::Refused(why));
                    }
                    if let Some(lacks) = line.changes.lacks(task_id, &entry.target).await? {
                        return Err(NotTaken::Refused(lacking(lacks, &seen)));
                    }
                    return line
                        .merge_step((self.project_id, entry), &seen, sending, back)
                        .await;
                }
                // Its pull request has all its lead left, or it comes back; and its work goes where it is to go.
                *back = match line.changes.left_out_now(task_id, &entry.target).await? {
                    LeftOut::ForShip => Some(HELD.to_owned()),
                    LeftOut::Unsent => Some(UNSENT.to_owned()),
                    LeftOut::SentNow => Some(PUSHED.to_owned()),
                    LeftOut::Nothing => {
                        let of = (task_id.as_str(), entry.target.as_str());
                        let into = line.changes.strays(of, &entry.branch).await?;
                        into.map(|into| astray(&into, &entry.branch))
                    }
                };
                if let Some(why) = back {
                    return Err(NotTaken::Unsent(why.clone()));
                }
                line.merge_step((self.project_id, entry), &seen, sending, back)
                    .await
            };
            line.changes.alone(task_id, merging).await
        })
    }
}

/// Why a merge an agent takes doesn't go: the pull request hasn't all its lead left, or has more than was read of it.
fn left_out(left: LeftOut, seen: &Look) -> Option<String> {
    match left {
        LeftOut::Nothing => None,
        LeftOut::ForShip => Some("Commits wait for Ship: ship them before merging.".to_owned()),
        LeftOut::Unsent => Some(lacking(Lacks::Unsent, seen)),
        LeftOut::SentNow => Some(format!(
            "Commits on its task’s branch weren’t on {} yet: Althar pushed them now, so it wasn’t merged. Read it again before merging what nobody saw.",
            seen.name
        )),
    }
}

fn lacking(lacks: Lacks, seen: &Look) -> String {
    let on = format!("Commits on its task’s branch aren’t on {} yet", seen.name);
    match lacks {
        Lacks::Unsent => {
            format!("{on}: they go up before it merges, with its lead’s push_to_pull_request.")
        }
        Lacks::Persons => format!(
            "{on}, and this project leaves pushing to the person: they push them before it merges."
        ),
    }
}

fn moved_on(name: &str, host: &str) -> String {
    format!("{name} moved on while {host} merged it, so it wasn’t merged. Read it again.")
}

impl Line {
    /// Takes a merge errand's step in an agent's turn, under its project's lock: what it did, or, where it still waits, where it
    /// stands.
    pub(super) async fn step_for(&self, access: &Access, entry: &Entry) -> Result<String, Failed> {
        let project_id = access.project_id.as_str();
        let mut merging = Merging {
            line: self,
            project_id,
            entry,
            seen: None,
            back: None,
        };
        let request = Json::parse(&entry.raw);
        let request = request.map_err(|error| ReadError::unreadable("what a merge asks", error))?;
        let asked = Asked {
            tool: MERGE,
            message: None,
            errand: Some(entry.errand_id.clone()),
            step: Some(entry.step_key.clone()),
            target: entry.target.clone(),
            head: Some(entry.head.clone()),
            branch: Some(entry.branch.clone()),
            request,
            recurs: false,
            lands_within: Some(MAY_LAND_FOR),
        };
        let taken = self.errands.execute_by(access, asked, &mut merging).await;
        let failed = match taken {
            Ok(answer) => return Ok(answer),
            Err(failed) => failed,
        };
        if merging.back.is_some() {
            // Refused by its host, it gives the branch's slot up.
            let why = failed.says();
            if entry.pressed {
                self.send_back(project_id, entry, &merging.back.unwrap_or_default())
                    .await?;
                return Err(refused(why));
            }
            self.errands.pause(&entry.errand_id, &why).await?;
            return Err(refused(format!(
                "{why} It is out of Althar’s line for {}, so the next goes ahead: say so to the person, and resume_errand puts it back on their word.",
                entry.branch
            )));
        }
        match merging.seen {
            Some(seen) if seen.now == Now::Waiting => Ok(format!(
                "{} Althar wakes you for its next step.",
                seen.said()
            )),
            _ => Err(failed),
        }
    }

    /// Takes a press's step, under its project's lock: Althar does, in no turn, as the press is the person's word for it.
    pub(super) async fn step(&self, project_id: &str, entry: &Entry) -> Result<(), Failed> {
        let mut merging = Merging {
            line: self,
            project_id,
            entry,
            seen: None,
            back: None,
        };
        let taken = self
            .errands
            .take(&entry.errand_id, &entry.step_key, &mut merging)
            .await;
        let went = taken.is_ok();
        if let Err(why) = taken {
            // Ended or refused on the way, as a push or the host can: their next press puts it back.
            if let Some(back) = merging.back {
                self.errands.call_off(&entry.errand_id, &back).await?;
            }
            tracing::info!(number = %entry.request.number, why = %why.says(), "A pressed merge didn’t go ahead");
        }
        // Said where its card reads it.
        self.say_sent_back(project_id, entry).await?;
        // The line goes on at once where the step was taken, or the press ended. Refused and still waiting, it is the next turn's.
        let waits = |one: &Entry| one.errand_id == entry.errand_id && one.open;
        if went || !self.entries(project_id).await?.iter().any(waits) {
            self.poke.offer(());
        }
        Ok(())
    }

    /// The step itself, at the head just read.
    async fn merge_step(
        &self,
        (project_id, entry): (&str, &Entry),
        seen: &Look,
        sending: Sending<'_>,
        back: &mut Option<String>,
    ) -> Result<Answer, NotTaken> {
        let (host, repository, change) = (&seen.host, &seen.repository, &seen.change);
        let (name, branch) = (&seen.name, &entry.branch);
        let (its, at) = (host_name(host.as_ref()), short(seen.head()));
        let (queue, auto) = (seen.next == Next::Enqueue, seen.next == Next::Auto);
        if !queue && !auto && seen.next != Next::Merge {
            return Err(NotTaken::Unsent(seen.said().to_owned()));
        }
        let method = entry.request.method;
        let how = MergeHow {
            method: Some(method),
            auto: auto.then_some(true),
        };
        // In the same transaction as its intent: that the press still stands, as Don't merge may have come since it was read,
        // and that the merge is in flight, so its slot is held from before its host hears of it.
        let (project, of) = (project_id.to_owned(), entry.clone());
        let head = seen.head().map(str::to_owned);
        let merging = move |writing: &Writing<'_>| {
            if of.pressed && !seen_in(writing, |connection| stands(connection, &of))? {
                return Err(refusal("Don’t merge was pressed: it isn’t merged."));
            }
            let id = format!(
                "merging:{}:{}",
                head.as_deref().unwrap_or("null"),
                writing.timestamp()?
            );
            let said = fields! {
                "head" => or_null(head.as_deref()),
                "queue" if queue.then_some(true),
                "auto" if auto.then_some(true),
            };
            note(writing, (&project, &of.step()), "merging", &id, said)?;
            Ok(())
        };
        let landed = &mut false;
        let calling = async {
            let asked = match queue {
                true => host.enqueue(repository, change, how).await,
                false => host.merge(repository, change, how).await,
            };
            let after = match asked {
                Ok(after) => after,
                Err(failed) => {
                    return Err(self.refusal((project_id, entry), seen, failed, back).await);
                }
            };
            if after.state == ChangeState::Merged {
                *landed = true;
                let method = method.as_str();
                let answer = format!("Merged {name} at {at} into {branch}, by {method}.");
                return Ok(Answer::Done(answer));
            }
            let answer = if queue {
                let words = queue_words(&seen.ways);
                format!(
                    "{name} is in {branch}’s {words} at {at}: {its} merges it once the queue’s checks pass, and it is done once a read shows it."
                )
            } else if auto {
                let (method, server) =
                    (method.as_str(), seen.ways.server.as_deref().unwrap_or(its));
                format!(
                    "Auto-merge is on for {name} at {at}, by {method}: {server} merges it into {branch} once its checks pass. It holds {branch}’s line until a read shows it landed."
                )
            } else if after.queued == Some(true) {
                format!(
                    "{its} put {name} in {branch}’s merge queue at {at}: it merges once the queue’s checks pass."
                )
            } else {
                format!(
                    "{its} took the merge of {name} at {at} and lands it later: it is done once a read shows it."
                )
            };
            Ok(Answer::Pending {
                pending: true,
                answer,
            })
        };
        let taken = sending.send(Box::new(merging), calling).await;
        // Merged with this call: its step is done with it, so no sweep sees it waiting, and its card says it landed now.
        if *landed && let Err(error) = self.merged_now(project_id, entry, seen).await {
            tracing::warn!(%error, "Could not note that a merge landed");
        }
        taken
    }

    async fn merged_now(&self, project_id: &str, entry: &Entry, seen: &Look) -> Result<(), Failed> {
        self.note_landed(project_id, entry).await?;
        let mut line = self.entries(project_id).await?;
        line.retain(|one| one.line() == entry.line());
        let merged = Stands {
            state: "merged",
            reason: None,
            title: Some(seen.change.title.clone()),
        };
        let now = HashMap::from([(entry.errand_id.clone(), merged)]);
        let default_branch = Some(seen.repository.default_branch.clone());
        let key = entry.line();
        self.show_card((project_id, &key), line, now, default_branch)
            .await;
        self.settle_task(entry);
        Ok(())
    }

    /// A host's failure to merge one, as its record and its line have it. One that surely didn't merge it gives the slot up; and
    /// its refusal, unless its head moved on, sends a press back in the host's words. One that couldn't be asked now, as
    /// where it is busy or its sign-in is out, is only tried again.
    async fn refusal(
        &self,
        (project_id, entry): (&str, &Entry),
        seen: &Look,
        failed: ConnectorFailed,
        back: &mut Option<String>,
    ) -> ConnectorFailed {
        let (host, name, branch) = (&seen.host, &seen.name, &entry.branch);
        let its = host_name(host.as_ref());
        if crate::outward::lost(&failed) {
            let said = format!(
                "{its} didn’t answer: {}. It is read back before another try.",
                failed.message
            );
            return ConnectorFailed {
                message: said,
                ..failed
            };
        }
        let said = fields! { "message" => failed.message.as_str() };
        let id = format!("refused:{}", self.timestamp());
        if let Err(error) = self
            .note(project_id, entry.step(), "refused", id, said)
            .await
        {
            tracing::warn!(%error, "Could not note that a merge was refused");
        }
        self.forget_ways(host.as_ref(), &seen.repository, branch);
        let is_no = matches!(
            failed.reason,
            Reason::Rejected | Reason::Forbidden | Reason::NotFound
        );
        if failed.undone || !is_no {
            return ConnectorFailed {
                undone: true,
                ..failed
            };
        }
        // A stale head only where a read says it moved: a merge rule or validation refusal at the same head is the host's no.
        if matches!(failed.status, Some(409 | 422)) {
            let now = host
                .change(&seen.repository, seen.change.number, false)
                .await;
            let moved = |now: ChangeRequest| now.head_sha != seen.change.head_sha;
            if now.is_ok_and(moved) {
                let message = moved_on(name, its);
                return ConnectorFailed { message, ..failed };
            }
        }
        let ways = self.ways_of(host.as_ref(), &seen.repository, branch).await;
        let ways = ways.unwrap_or_else(|_| seen.ways.clone());
        let mut message = format!("{its} refused to merge {name}: {}.", failed.message);
        if ways.queue.is_some() || A_QUEUE.test(&failed.message) {
            let (queue, button) = (queue_words(&ways), host.hosting().says.queue_button);
            let on = &seen.change.url;
            message.push_str(&format!(" {branch} merges only through its {queue}: the person adds it with {button} on {on}"));
        }
        let said = match unstopped(&failed.message) {
            "" => String::new(),
            said => format!(": {said}"),
        };
        *back = Some(format!("Not merged: {its} refused it{said}."));
        ConnectorFailed { message, ..failed }
    }

    pub(super) fn timestamp(&self) -> String {
        iso_of_millis(self.now())
    }
}
