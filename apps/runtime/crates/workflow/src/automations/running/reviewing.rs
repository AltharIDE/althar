//! A run whose work is reviews: each pull request it is on gets a review task of its own, an occurrence each, whose lead drafts
//! the review; the slot's says only what they don't.

use std::collections::HashSet;

use althar_kit::errors::ErrorCode;
use althar_record::{Envelope, Writing, fields};
use althar_rt_read::automations::Automation;
use althar_rt_store::ActError;

use super::super::Definition;
use super::super::events::reviewable::{Reviewable, Wanted, reviewable};
use super::super::events::{Around, Sighting, Unsighted};
use super::hearing::{A_RUN, Found, look_of};
use super::occurrences::{self, Begins, Cause, Kept, Occurrence, Slot, Went};
use super::starting::{Run, command_of};
use super::watching::REVIEW_STOPPED;
use super::{Inner, seen};
use crate::reviews::of_others::{Asked, Lead, Leading};

const NOT_STARTED: &str = "Its review couldn’t start.";

/// What a run says of the repositories it couldn't read to their end: their oldest open pull requests weren't looked at.
fn short_words(short: &[(String, usize)]) -> String {
    let words = short.iter().map(|(name, read)| {
        format!(" Only the {read} latest open pull requests of {name} were looked at; older ones weren’t.")
    });
    words.collect()
}

/// What the slot of a run says where its reviews don't: how many wait for its next, and what it couldn't read.
fn found_words(found: &Found) -> Option<String> {
    if found.left == 0 && found.short.is_empty() {
        return None;
    }
    let count = found.subjects.len();
    let plural = if count == 1 { "" } else { "s" };
    let left = match found.left {
        0 => String::new(),
        left => format!("; {left} more wait for its next run"),
    };
    let short = short_words(&found.short);
    Some(format!(
        "Found {count} new pull request{plural}{left}.{short}"
    ))
}

/// Whether a review was refused for a reason the person can put right, which its run says.
fn is_refused(error: &ActError) -> bool {
    matches!(error, ActError::Refused(code) if matches!(**code, ErrorCode::ReviewRefused { .. }))
}

impl From<Reviewable> for Found {
    fn from(listed: Reviewable) -> Self {
        Self {
            has_any: listed.has_any,
            short: listed.short,
            ..Self::of(listed.subjects, A_RUN)
        }
    }
}

impl Inner {
    /// The pull requests one reviews now, but those `before` it started listening.
    pub(super) async fn lists(
        &self,
        row: &Automation,
        definition: &Definition,
        before: &HashSet<String>,
    ) -> Result<Result<Reviewable, Unsighted>, ActError> {
        let around = Around {
            reads: &self.reads,
            connections: &self.connections,
        };
        let event = definition.event();
        let wanted = Wanted {
            automation_id: &row.id,
            project_id: &row.project_id,
            is_requested: definition.is_review_requested(),
            reviews_pushes: definition.reviews_pushes(),
            event: event.as_ref(),
            before,
        };
        Ok(Box::pin(reviewable(around, wanted)).await?)
    }

    /// A look of one that reviews pull requests as they open: its first since it was turned on keeps what is open, and each
    /// after reviews what came since, as a slot of its own.
    pub(super) async fn looks_for_reviews(
        &self,
        (row, definition, since): (&Automation, &Definition, &str),
        at: i64,
        before: Option<HashSet<String>>,
    ) -> Result<(), ActError> {
        let none = HashSet::new();
        let listed = self
            .lists(row, definition, before.as_ref().unwrap_or(&none))
            .await?;
        let (failed, is_passing) = match &listed {
            Ok(listed) => (listed.failed.join(" "), listed.is_passing),
            Err(unsighted) => (unsighted.why.clone(), unsighted.is_passing),
        };
        if !is_passing && !failed.is_empty() {
            self.could_not_read(row, at, &failed).await?;
        }
        let Ok(listed) = listed else {
            return Ok(());
        };
        // What is open at its first look was there already: taken only once every repository listed.
        if before.is_none() {
            if !listed.failed.is_empty() {
                return Ok(());
            }
            let (row, since) = (row.clone(), since.to_owned());
            let keeping = self.ledger.write(None, move |writing| {
                seen::starts_with(writing, &row, &since, &listed.keys)
            });
            return keeping.await;
        }
        // Its last run still going, what came waits for the next look, which finds it again.
        if listed.subjects.is_empty() || self.is_going(&row.id).await? {
            return Ok(());
        }
        let slot = look_of(at, &self.zone());
        let of = (Cause::Schedule, Some(slot.as_str()));
        self.fire(row, definition, of, at, Some(Ok(listed.into())))
            .await
    }

    /// Starts a review of each pull request a run found, a run each; the slot's says what they don't.
    pub(super) async fn start_reviews(
        &self,
        row: &Automation,
        definition: &Definition,
        run: Run<'_>,
        found: Found,
    ) -> Result<(), ActError> {
        if found.subjects.is_empty() {
            let why = if !found.short.is_empty() {
                let short = short_words(&found.short);
                format!("No new pull requests among those looked at.{short}")
            } else if definition.is_review_requested() && !found.has_any {
                "No open pull request asks for your review".to_owned()
            } else {
                "No new pull requests to review.".to_owned()
            };
            return self.end(run.id, Went::Nothing, Some(&why)).await;
        }
        let words = found_words(&found);
        self.end(run.id, Went::Made, words.as_deref()).await?;
        for subject in found.subjects {
            let Kept::As(id) = self.keeps_one(row, run, &subject).await? else {
                continue;
            };
            let starting = Box::pin(self.start_review(row, definition, &id, &subject));
            if self.went("Automations.start", starting).await.is_none() {
                self.end(&id, Went::Failed, Some(NOT_STARTED)).await?;
            }
        }
        Ok(())
    }

    /// Keeps a run of one thing a slot found.
    pub(super) async fn keeps_one(
        &self,
        row: &Automation,
        run: Run<'_>,
        subject: &Sighting,
    ) -> Result<Kept, ActError> {
        let (system, slot) = (self.instance.system_id.clone(), run.slot.to_owned());
        let (row, one, due, cause) = (row.clone(), subject.clone(), run.due, run.cause);
        let keeping = self.ledger.write(None, move |writing| {
            let its = Occurrence {
                row: &row,
                cause,
                slot: Slot::At(&slot),
                subject: Some(&one),
                due,
                begins: Begins::Starting,
                reason: None,
            };
            occurrences::record(writing, &system, &its)
        });
        keeping.await
    }

    /// Starts the review of one pull request for its occurrence; why it couldn't be is that run's.
    async fn start_review(
        &self,
        row: &Automation,
        definition: &Definition,
        occurrence_id: &str,
        subject: &Sighting,
    ) -> Result<(), ActError> {
        let system = self.instance.system_id.clone();
        let lead = definition.lead();
        let asked = Asked {
            envelope: Envelope {
                command_id: command_of(occurrence_id),
                command_type: "task.review",
                actor_id: system.clone(),
                on_behalf_of: None,
                device_id: self.instance.device_id.clone(),
                aggregate_id: None,
                payload: fields! { "occurrence" => occurrence_id },
            },
            project_id: row.project_id.clone(),
            pull_request: subject.named.clone(),
            lead: Lead {
                agent_id: lead.agent_id,
                model: lead.model,
                effort: lead.effort,
            },
            request: Some(definition.prompt().to_owned()),
            since: subject.since.clone(),
            planned: false,
            after_merge: false,
            posts: Some(row.posts_reviews),
        };
        let id = occurrence_id.to_owned();
        let links = move |writing: &Writing<'_>, task_id: &str| {
            occurrences::link_task(writing, &id, task_id, &system)
        };
        let started = Box::pin(self.reviews.start(asked, links, |_, _| Ok(())));
        let (went, why) = match started.await {
            Err(error) if is_refused(&error) => {
                (Went::Failed, (self.says)(error.into()))
            }
            Err(error) => return Err(error),
            Ok(started) if started.already => {
                (Went::Skipped, "A task reviews it already.".to_owned())
            }
            Ok(started) => match started.leading {
                Leading::Yes => return Ok(()),
                Leading::Stopped => (Went::Failed, REVIEW_STOPPED.to_owned()),
                Leading::No => (Went::Failed, "Its lead couldn’t start.".to_owned()),
            },
        };
        self.end(occurrence_id, went, Some(&why)).await
    }
}
