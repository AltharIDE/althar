//! The coordinator's judgment of what no rule answers (ADR-019), applied only where the rules, read again with the answer,
//! still leave the request to it.

use std::sync::Arc;

use althar_agents::connection::{Decided, DecidedBy, PermissionDecision};
use althar_kit::js;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::{ActError, content};
use althar_rules::always::TallyKind;
use althar_rules::context::{RuleContext, Verdict};
use althar_rules::decide::decide;
use althar_rules::tools::plain_title;

use super::Shared;
use super::asked::Asked;
use super::judge::{JudgeInput, Judgment, Ruling};
use super::kept::{self, Deciding as Recorded};
use super::now::{Ruled, read_in};
use super::waiting::Deciding;

/// What became of a request the coordinator judged.
pub(super) enum Judged {
    /// It decided it.
    Decided(PermissionDecision),
    /// What the rules now say of it, which is never that the coordinator judges it.
    Left(Box<Ruled>),
}

/// A quiet receipt is bounded; the decision and the judgment in the record keep the full text.
fn receipt_line(text: &str, limit: usize) -> String {
    let words: Vec<&str> = (text.split(js::is_space))
        .filter(|word| !word.is_empty())
        .collect();
    let line = words.join(" ");
    if js::length(&line) > limit {
        format!("{}…", js::slice_to(&line, limit - 1))
    } else {
        line
    }
}

impl Shared {
    /// Has the coordinator judge a request. If the rules changed meanwhile, what they now say decides, an allow rule kept
    /// meanwhile included, or the person.
    pub(super) async fn judged(
        self: &Arc<Self>,
        deciding: &Arc<Deciding>,
        asked: &Arc<Asked>,
        rules: &RuleContext,
        ruled: Ruled,
        kind: TallyKind,
    ) -> Result<Judged, ActError> {
        let context = &asked.context;
        let judgment = (self.parts.judges)
            .judge(JudgeInput {
                project_id: context.project_id.clone(),
                thread_id: context.thread_id.clone(),
                task_id: context.task_id.clone(),
                request: asked.request.clone(),
                rules: ruled.project.clone(),
                folder: ruled.context.clone(),
            })
            .await;
        // A destination such as HEAD can change while the coordinator thinks. Git stays outside the transaction.
        let branch = self.branch_for(asked, rules).await;
        let decision = decision_of(&judgment);
        let pass = match &decision {
            Some(decision) => self.pass_for(asked, rules, decision).await,
            None => None,
        };
        let (shared, asked, rules) = (self.clone(), asked.clone(), rules.clone());
        // The rules read again and the answer kept together: a change meanwhile cannot slip past this.
        self.write(deciding, move |writing| {
            let context = &asked.context;
            let coordinator_id = &shared.parts.instance.coordinator_id;
            let latest =
                shared.rules_within(writing, &context.project_id, context.task_id.as_deref())?;
            let changed =
                latest.policy_id != ruled.policy_id || latest.project.mode != ruled.project.mode;
            let read = read_in(&rules, &latest.project, branch);
            let next = decide(&asked.read, &read, &shared.parts.machine);
            let still = !changed && matches!(next, Verdict::Judge { .. });
            let applied = decision.filter(|_| still);
            kept::move_request(
                writing,
                &context.project_id,
                &asked.request_id,
                ("open", "permission_request.judged"),
                Some(judgment.kept(&ruled.policy_id, applied.is_some())),
                coordinator_id,
            )?;
            if let Some(decision) = applied {
                let recorded = Recorded {
                    kind: Some(kind),
                    pass,
                    ..Recorded::by(coordinator_id, &decision)
                };
                shared.record(writing, &asked, recorded)?;
                // A denial is read on the refused call's own row, so it gets no receipt of its own.
                if decision.decision == Decided::Allow {
                    let title = receipt_line(&plain_title(&asked.request.title), 120);
                    let why = format!("By the coordinator: {}", judgment.reason);
                    let at = At {
                        project_id: context.project_id.clone(),
                        thread_id: context.thread_id.clone(),
                        session_id: Some(context.session_id.clone()),
                        delivery_id: None,
                    };
                    let notice = content!(Notice;
                        "source" => "runtime",
                        "severity" => "info",
                        "about" => "permission",
                        "requestId" => asked.request_id.as_str(),
                        "title" => format!("Allowed {title}"),
                        "description" => receipt_line(&why, 200),
                    );
                    add_item(writing, &at, &notice)?;
                }
                return Ok(Judged::Decided(decision));
            }
            // Left to the person: not held, so their card offers the always answers, and an allow rule they keep answers
            // next time first.
            let verdict = match next {
                Verdict::Judge { .. } => Verdict::Ask {
                    reason: if changed {
                        CHANGED.to_owned()
                    } else {
                        judgment.reason
                    },
                    held: false,
                },
                next => next,
            };
            Ok(Judged::Left(Box::new(Ruled {
                policy_id: latest.policy_id,
                project: latest.project,
                context: read,
                verdict,
            })))
        })
        .await
    }
}

/// Why the person is asked where the rules changed under the coordinator.
const CHANGED: &str =
    "The project rules changed while the coordinator was deciding. Please decide this request.";

/// What a judgment decides; none for one that asks the person.
fn decision_of(judgment: &Judgment) -> Option<PermissionDecision> {
    let (decision, decided_by) = match judgment.decision {
        Ruling::Ask => return None,
        Ruling::Allow => (Decided::Allow, None),
        Ruling::Deny => (Decided::Reject, Some(DecidedBy::Coordinator)),
    };
    Some(PermissionDecision {
        decision,
        reason: Some(judgment.reason.clone()),
        decided_by,
    })
}
