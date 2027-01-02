//! What becomes of a request that waits on the person: answered by them, or by the rules once they changed; set aside for
//! its agent to go on without; and everything allowed on its task.

use std::sync::Arc;

use althar_agents::connection::{Decided, PermissionDecision};
use althar_domain::AggregateType;
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::{Cause, Envelope, Fact, Writing, fields, set};
use althar_rt_store::ActError;
use althar_rt_store::cards::touch_card;
use althar_rt_store::decided_from::DecidedFrom;
use althar_rt_store::follow_ups::{CallClosed, Decision, End, Outcome, SetAside};
use althar_rt_store::live::{CallOpened, LiveEvent};
use althar_rt_store::reads::first;
use althar_rules::always::{AlwaysDecision, AlwaysRule, holds, remembered_of};
use althar_rules::context::RuleContext;
use althar_rules::tools::plain_title;

use super::asked::{Settled, settled};
use super::kept::{self, By, Deciding as Recorded, said_of_call};
use super::sessions::{Release, release_session};
use super::waiting::Waiting;
use super::{Answer, Permissions, SET_ASIDE, Shared};
use crate::policy::revisions::Reviser;

/// The rule an "always" answer keeps, and what it is read in: checked again with the answer, against the rules as they are
/// then.
struct Keep {
    rule: AlwaysRule,
    context: RuleContext,
}

impl Permissions {
    /// The person's answer to an attention request; with `always`, the rule it keeps. A retry of one already given is
    /// answered from its receipt; anything else for a call nothing waits by is too late.
    pub async fn answer(&self, answer: Answer) -> Result<(), ActError> {
        let shared = &self.shared;
        let Some(waiting) = shared.state.waiting(&answer.attention_id) else {
            return shared.too_late(answer).await;
        };
        let context = &waiting.asked.context;
        let keep = match answer.always {
            None => None,
            // An "always" keeps the very rule the call offered by that scope, and only while it would hold.
            Some(scope) => {
                let decision = match answer.decision {
                    Decided::Allow => AlwaysDecision::Allow,
                    Decided::Reject => AlwaysDecision::Never,
                };
                let rule = remembered_of(&waiting.always, decision, scope)
                    .ok_or(ErrorCode::AlwaysNotOffered)?;
                // Where a push without a destination goes is read now, from git, before the answer's transaction.
                let ruled = shared
                    .by_rules(&waiting.asked, &waiting.rules, waiting.inside)
                    .await?;
                Some(Keep {
                    rule,
                    context: ruled.context,
                })
            }
        };
        let decision = PermissionDecision {
            decision: answer.decision,
            reason: answer.reason.clone(),
            decided_by: None,
        };
        let pass = shared
            .pass_for(&waiting.asked, &waiting.rules, &decision)
            .await;
        let kept_a_rule = keep.is_some();
        let project_id = context.project_id.clone();
        let (of, waiting) = (shared.clone(), waiting.clone());
        let cause = kept::cause_of(&answer.envelope);
        (shared.parts.ledger)
            .write(Some(cause.clone()), move |writing| {
                let envelope = answer.envelope.clone();
                let project_id = Some(waiting.asked.context.project_id.as_str());
                writing.once(&envelope, project_id, || {
                    of.answered(writing, &answer, &waiting, &decision, keep, pass)
                })
            })
            .await?;
        // A rule kept answers every other request it now covers, or refuses.
        if kept_a_rule {
            self.reconsider(&project_id, Some(&cause)).await;
        }
        Ok(())
    }

    /// Decides again every request of a project still waiting on the person, by its rules as they now are: what they now
    /// settle is answered. One they would leave to the coordinator stays with the person, who has it. What it writes is caused by the command that
    /// changed them, where one did.
    pub async fn reconsider(&self, project_id: &str, cause: Option<&Cause>) {
        for (attention_id, waiting) in self.shared.state.waiting_in(project_id) {
            if let Err(error) = self.shared.reconsider(&attention_id, &waiting, cause).await {
                // It still waits for the person, who can answer it.
                tracing::warn!(error = %error, "Could not decide a request again by the rules as they are now");
            }
        }
    }

    /// Lets the agent go on without the answer, for a request that waits while the person is away: its call is refused with
    /// a word saying so, and it stays open for the person. When they allow it, the call goes through once the agent makes
    /// it again, and its lead is told. False where it isn't waiting.
    pub async fn set_aside(&self, attention_id: &str) -> Result<bool, ActError> {
        let state = &self.shared.state;
        let Some(waiting) = state.waiting(attention_id) else {
            return Ok(false);
        };
        if state.is_aside(attention_id) {
            return Ok(false);
        }
        let (shared, id) = (self.shared.clone(), attention_id.to_owned());
        (self.shared.parts.ledger)
            .write(None, move |writing| {
                // Read where it is written: one answered meanwhile is closed, not set aside.
                let Some((stands, mut payload)) = kept::call(writing, &id)? else {
                    return Ok(false);
                };
                if stands != "open" || shared.state.is_aside(&id) {
                    return Ok(false);
                }
                payload.set_before("setAside", true, &[]);
                let context = &waiting.asked.context;
                let set = set!("attention_requests"; "payload" => payload.text());
                let revision = writing.change(&id, &set)?;
                said_of_call(
                    writing,
                    &context.project_id,
                    &id,
                    (revision, "attention_request.set_aside"),
                    None,
                    By {
                        actor_id: &shared.parts.instance.system_id,
                        command_id: None,
                    },
                )?;
                // The session goes back to work: the request no longer holds its turn.
                release_session(writing, &context.session_id, Release::Everything)?;
                let (shared, waiting) = (shared.clone(), waiting.clone());
                writing.once_kept(move || {
                    shared.state.set_aside(&id);
                    waiting.tell(PermissionDecision {
                        decision: Decided::Reject,
                        reason: Some(SET_ASIDE.to_owned()),
                        decided_by: None,
                    });
                });
                Ok(true)
            })
            .await
    }

    /// Forgets what the person allowed on a task while its agent went on without it, as its conversation is undone: the
    /// call they answered is no longer in it, so one made afresh is asked about again.
    pub fn forget_allowed(&self, task_id: &str, thread_id: &str) {
        self.shared.state.forget_allowed(task_id, thread_id);
    }

    /// Notes that a request waiting on the person reached a paired device, and when, so its card says where else it reached
    /// them: only the first device, and only while it waits. The turn isn't held by it.
    pub async fn reached(
        &self,
        attention_id: &str,
        device: &str,
        at: &str,
    ) -> Result<(), ActError> {
        let system_id = self.shared.parts.instance.system_id.clone();
        let (id, device, at) = (attention_id.to_owned(), device.to_owned(), at.to_owned());
        let noted = (self.shared.parts.ledger)
            .write(None, move |writing| {
                let project_id: Option<String> = writing.read(|connection| {
                    first(
                        connection,
                        "SELECT project_id FROM attention_requests WHERE id = ?1",
                        [&id],
                        |row| row.get(0),
                    )
                    .map_err(ActError::from)
                })?;
                let (Some(project_id), Some((state, mut payload))) =
                    (project_id, kept::call(writing, &id)?)
                else {
                    return Err(ActError::not_found("attention_request", id));
                };
                if state != "open" || payload.get("reached").is_some() {
                    return Ok(false);
                }
                let reached = fields! { "device" => device, "at" => at };
                payload.set_before("reached", reached.clone(), &[]);
                let set = set!("attention_requests"; "payload" => payload.text());
                let revision = writing.change(&id, &set)?;
                said_of_call(
                    writing,
                    &project_id,
                    &id,
                    (revision, "attention_request.reached"),
                    Some(reached),
                    By {
                        actor_id: &system_id,
                        command_id: None,
                    },
                )?;
                Ok(true)
            })
            .await?;
        if let Some(waiting) = self.shared.state.waiting(attention_id).filter(|_| noted) {
            let asked = &waiting.asked;
            (self.shared.parts.live).tell(LiveEvent::AttentionNeeded(CallOpened {
                thread_id: asked.context.thread_id.clone(),
                attention_id: attention_id.to_owned(),
                title: plain_title(&asked.request.title),
                reason: String::new(),
            }));
        }
        Ok(())
    }

    /// Allows everything on one task, or takes it back (ADR-043), recorded as the person's: turned on, what its agents wait
    /// on is decided again, and goes ahead, short of what its project never allows.
    pub async fn allow_everything(
        &self,
        envelope: Envelope,
        task_id: &str,
        on: bool,
    ) -> Result<(), ActError> {
        let (of, cause) = (task_id.to_owned(), kept::cause_of(&envelope));
        let changed = (self.shared.parts.ledger)
            .write(Some(cause.clone()), move |writing| {
                allow_all_on(writing, &envelope, &of, on)
            })
            .await?;
        if let Some(project_id) = changed.filter(|_| on) {
            self.reconsider(&project_id, Some(&cause)).await;
        }
        Ok(())
    }
}

/// Turns allowing everything on a task on or off: its project, where that changed it.
fn allow_all_on(
    writing: &Writing<'_>,
    envelope: &Envelope,
    task_id: &str,
    on: bool,
) -> Result<Option<String>, ActError> {
    let task: Option<(String, i64)> = writing.read(|connection| {
        first(
            connection,
            "SELECT project_id, allow_everything FROM tasks WHERE id = ?1",
            [task_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(ActError::from)
    })?;
    let (project_id, was) = task.ok_or_else(|| ActError::not_found("task", task_id))?;
    let own = i64::from(on);
    if own == was {
        return Ok(None);
    }
    let revision = writing.change(task_id, &set!("tasks"; "allow_everything" => own))?;
    writing.record(&Fact {
        project_id: Some(&project_id),
        aggregate_type: AggregateType::Task,
        aggregate_id: task_id,
        revision,
        kind: "task.allow_everything_set",
        payload: fields! { "allowEverything" => on },
        actor_id: &envelope.actor_id,
        command_id: Some(&envelope.command_id),
    })?;
    touch_card(writing, task_id)?;
    Ok(Some(project_id))
}

impl Shared {
    /// An answer to a call nothing waits by.
    async fn too_late(&self, answer: Answer) -> Result<(), ActError> {
        (self.parts.ledger)
            .write(Some(kept::cause_of(&answer.envelope)), move |writing| {
                writing.once(&answer.envelope, None, || {
                    match kept::call(writing, &answer.attention_id)? {
                        Some(_) => Err(ErrorCode::AttentionClosed.into()),
                        None => {
                            let id = &answer.attention_id;
                            Err(ActError::not_found("attention_request", id))
                        }
                    }
                })
            })
            .await
    }

    /// The person's answer, kept: its call closed, the decision theirs, the session back at work and the rule it keeps a
    /// revision of the project's; then its agent told, and what follows from it given.
    fn answered(
        self: &Arc<Self>,
        writing: &Writing<'_>,
        answer: &Answer,
        waiting: &Arc<Waiting>,
        decision: &PermissionDecision,
        keep: Option<Keep>,
        pass: Option<String>,
    ) -> Result<(), ActError> {
        let (asked, attention_id) = (&waiting.asked, &answer.attention_id);
        let (context, envelope) = (&asked.context, &answer.envelope);
        // Answered meanwhile by the rules, as when another answer kept a rule that covers it.
        let payload = kept::open_call(writing, attention_id)?;
        // A rule the rules as they now are would override, as when the person has since kept it for themselves, isn't kept.
        if let Some(keep) = &keep {
            let now =
                self.rules_within(writing, &context.project_id, context.task_id.as_deref())?;
            let read = RuleContext {
                project: Some(now.project),
                ..keep.context.clone()
            };
            if !holds(&asked.read, &read, &keep.rule, &self.parts.machine) {
                return Err(ErrorCode::AlwaysNotOffered.into());
            }
        }
        let at = writing.timestamp()?;
        let by = By {
            actor_id: &envelope.actor_id,
            command_id: Some(&envelope.command_id),
        };
        kept::answered(
            writing,
            &context.project_id,
            attention_id,
            "Permissions.answer",
            (set!("attention_requests"; "answered_at" => at), None),
            by,
        )?;
        let recorded = Recorded {
            command_id: by.command_id,
            saved: keep.as_ref().map(|keep| &keep.rule),
            kind: Some(waiting.kind),
            asked: true,
            from: DecidedFrom::of(answer.sender, envelope),
            pass,
            ..Recorded::by(&envelope.actor_id, decision)
        };
        self.record(writing, asked, recorded)?;
        release_session(writing, &context.session_id, Release::Everything)?;
        // The rule goes in with the answer, as a revision of the project's rules recorded as the person's.
        if let Some(keep) = &keep {
            let reviser = Reviser {
                instance: &self.parts.instance,
                actor_id: &envelope.actor_id,
            };
            reviser.remember(writing, &context.project_id, &keep.rule)?;
        }
        // Set aside by now, as the store says where the answer is kept: what follows, its lead told it, is owed with it.
        let aside = payload.get("setAside") == Some(&Json::Bool(true));
        let closed = CallClosed {
            thread_id: context.thread_id.clone(),
            attention_id: attention_id.clone(),
            outcome: Outcome::Answered,
            set_aside: aside.then(|| SetAside {
                title: plain_title(&asked.request.title),
                decision: match decision.decision {
                    Decided::Allow => Decision::Allow,
                    Decided::Reject => Decision::Reject,
                },
            }),
        };
        let owed = if aside {
            let end = End::AttentionClosed(closed.clone());
            Some((self.parts.follow_ups).owe(writing, &context.project_id, end)?)
        } else {
            None
        };
        let (shared, waiting, decision) = (self.clone(), waiting.clone(), decision.clone());
        writing.once_kept(move || {
            shared.state.over(&closed.attention_id);
            if aside && decision.decision == Decided::Allow {
                shared.state.grant(waiting.action());
            }
            waiting.tell(decision);
            // Given as it is said, in one step.
            if let Some(owed) = owed {
                shared.parts.follow_ups.release(owed);
            }
            shared.parts.live.tell(LiveEvent::AttentionClosed(closed));
        });
        Ok(())
    }

    async fn reconsider(
        self: &Arc<Self>,
        attention_id: &str,
        waiting: &Arc<Waiting>,
        cause: Option<&Cause>,
    ) -> Result<(), ActError> {
        let ruled = self
            .by_rules(&waiting.asked, &waiting.rules, waiting.inside)
            .await?;
        match settled(&ruled.verdict, &ruled.policy_id) {
            Some(settled) => self.settle(attention_id, waiting, settled, cause).await,
            None => Ok(()),
        }
    }

    /// Answers a request still waiting as the rules now say, as the person would have: its call answered, the decision
    /// recorded as the rules', the session back at work, and the agent told. Only the first answer to a call does anything.
    pub(super) async fn settle(
        self: &Arc<Self>,
        attention_id: &str,
        waiting: &Arc<Waiting>,
        settled: Settled,
        cause: Option<&Cause>,
    ) -> Result<(), ActError> {
        let pass = (self.pass_for(&waiting.asked, &waiting.rules, &settled.decision)).await;
        let (shared, id, waiting) = (self.clone(), attention_id.to_owned(), waiting.clone());
        (self.parts.ledger)
            .write(cause.cloned(), move |writing| {
                if !kept::is_open(writing, &id)? {
                    return Ok(());
                }
                let (asked, system_id) = (&waiting.asked, &shared.parts.instance.system_id);
                let context = &asked.context;
                let at = writing.timestamp()?;
                let by = By {
                    actor_id: system_id,
                    command_id: None,
                };
                kept::answered(
                    writing,
                    &context.project_id,
                    &id,
                    "Permissions.settle",
                    (set!("attention_requests"; "answered_at" => at), None),
                    by,
                )?;
                let recorded = Recorded {
                    kind: Some(waiting.kind),
                    cited: settled.cited.as_ref(),
                    asked: true,
                    pass,
                    ..Recorded::by(system_id, &settled.decision)
                };
                shared.record(writing, asked, recorded)?;
                release_session(writing, &context.session_id, Release::Everything)?;
                let thread_id = context.thread_id.clone();
                let (shared, waiting) = (shared.clone(), waiting.clone());
                writing.once_kept(move || {
                    shared.state.over(&id);
                    waiting.tell(settled.decision);
                    shared
                        .parts
                        .live
                        .tell(LiveEvent::AttentionClosed(CallClosed {
                            thread_id,
                            attention_id: id,
                            outcome: Outcome::Answered,
                            set_aside: None,
                        }));
                });
                Ok(())
            })
            .await
    }
}
