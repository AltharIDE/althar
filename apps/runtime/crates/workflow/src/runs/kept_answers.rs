//! What the person answered a step's call with, while the step waits for its place
//! (packages/runtime/src/workflow/runs/keptAnswers.ts): kept with the step until its agent has started with it, so a start that
//! fails, or Althar stopping, loses neither their words nor who they picked.

use std::collections::HashSet;
use std::sync::Arc;

use althar_record::json::{Json, sha256_hex};
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, fields};
use althar_rt_read::standing::line::queue::Order;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::Sender;
use althar_rt_store::ActError;
use althar_rt_store::reads::{ReadError, rows};

use super::carrying::{Carrying, Picked, StepAnswer};
use super::record::{Planned, Run};
use super::service::Inner;
use super::stuck_info::StuckInfo;
use super::waiting::Waiting;

/// The answer a step waits for its place with, or was let into it with and hasn't started on yet.
pub(super) struct KeptAnswer {
    info: StuckInfo,
    answer: StepAnswer,
    sender: Option<Sender>,
    /// Whose doing it is that the step carries on: the person's answer, or a step under way they handed on.
    by: Order,
}

impl KeptAnswer {
    pub(super) fn read(place: &Json) -> Option<Self> {
        Some(Self {
            info: StuckInfo::read(place.get("info")?.clone()),
            answer: StepAnswer::read(place.get("answer")?)?,
            sender: place.get("sender").and_then(Sender::read),
            by: match place.text_of("how") {
                Some("answered") => Order::Person,
                _ => Order::Underway,
            },
        })
    }
}

/// How a step let into its place with the person's answer started, and since when it had waited; none where it had none.
pub(super) fn kept_in(output: Option<&str>) -> Option<(Json, String)> {
    let waited = Waiting::read(output, "");
    let answered = waited.is_answered() && KeptAnswer::read(&waited.place).is_some();
    answered.then_some((waited.place, waited.since))
}

/// The answer on what was picked before it, where the agent picked then couldn't start and is tried again with nothing else
/// said.
pub(super) fn as_picked(info: &StuckInfo, answer: StepAnswer) -> StepAnswer {
    let StepAnswer::Retry(picked) = answer else {
        return answer;
    };
    let Some(before) = info
        .picked()
        .filter(|before| before.agent_id == picked.agent_id)
    else {
        return StepAnswer::Retry(picked);
    };
    StepAnswer::Retry(Picked {
        agent_id: picked.agent_id,
        account_id: picked.account_id.or(before.account_id),
        // How hard it thinks was picked for that model.
        effort: picked
            .effort
            .or(before.effort.filter(|_| picked.model.is_none())),
        model: picked.model.or(before.model),
    })
}

/// An answer and the call it answers, without an account picked that is gone: removed since, it leads nothing any more, and its
/// agent goes on another of its own. `there` has those that aren't.
pub(super) fn on_accounts_there(
    info: StuckInfo,
    answer: StepAnswer,
    there: &HashSet<String>,
) -> (StuckInfo, StepAnswer) {
    let still = |account: &String| there.contains(account);
    let gone = |picked: &Picked| picked.account_id.as_ref().is_some_and(|id| !still(id));
    let info = if info.picked().is_some_and(|picked| gone(&picked)) {
        info.without_account()
    } else {
        info
    };
    let answer = match answer {
        StepAnswer::Retry(picked) => StepAnswer::Retry(Picked {
            account_id: picked.account_id.filter(still),
            ..picked
        }),
        other => other,
    };
    (info, answer)
}

/// The accounts Althar has, those removed left out.
pub(super) fn accounts_there(connection: &Connection) -> Result<HashSet<String>, ReadError> {
    let there = "SELECT id FROM agent_accounts WHERE removed_at IS NULL";
    let there = rows(connection, there, [], |row| row.get(0))?;
    Ok(there.into_iter().collect())
}

/// What the person is asked where the step they answered for didn't start: of the agent that was to, and what they picked for
/// it, rather than of the one the last call was about.
pub(super) fn asked_again(
    info: &StuckInfo,
    answer: &StepAnswer,
    (why, detail): (&str, Option<String>),
) -> StuckInfo {
    let detail = detail.map_or(Json::Null, Json::from);
    let picked = match as_picked(info, answer.clone()) {
        StepAnswer::Retry(picked) => Some(picked),
        _ => info.picked(),
    };
    let Some(picked) = picked else {
        return info.clone().with("why", why).with("detail", detail);
    };
    let same = info.agent_id() == Some(&picked.agent_id);
    let said = picked.model.is_some() || picked.effort.is_some() || picked.account_id.is_some();
    let asked = if same {
        info.clone()
    } else {
        info.without_who()
    };
    let lead = fields! {
        "agentId" => &picked.agent_id,
        "model" => picked.model.clone(),
        "effort" => picked.effort.clone(),
        "accountId" if picked.account_id,
    };
    asked
        .with("why", why)
        .with("detail", detail)
        .with("agentId", picked.agent_id)
        .with_some("model", picked.model)
        .with_some("effort", picked.effort)
        .with_some("picked", (!same || said).then_some(lead))
}

impl Inner {
    /// The command such an answer is told by, the person's: the same each time, so words told as Althar stopped, or as a start
    /// failed, are said once.
    fn answered_by(&self, attempt_id: &str, since: &str) -> Envelope {
        let once = sha256_hex(&format!("answered\0{attempt_id}\0{since}"));
        Envelope {
            command_id: format!("cmd_{}", &once[..32]),
            command_type: "thread.send",
            actor_id: self.instance.person_id.clone(),
            on_behalf_of: None,
            device_id: self.instance.device_id.clone(),
            aggregate_id: None,
            payload: fields! { "placed" => attempt_id },
        }
    }

    /// What the person told a step that isn't started with it after all (`keepWords`): theirs in the task's thread, where
    /// whichever agent leads it next reads it first. Who their answer picked for it, or left picked.
    pub(super) async fn keeps_words(
        &self,
        run: &Run,
        attempt_id: &str,
        output: Option<&str>,
    ) -> Option<Planned> {
        let waited = Waiting::read(output, "");
        let KeptAnswer {
            info,
            answer,
            sender,
            ..
        } = KeptAnswer::read(&waited.place).filter(|_| waited.is_answered())?;
        if matches!(answer, StepAnswer::Tell { .. }) {
            let envelope = self.answered_by(attempt_id, &waited.since);
            let told = self.tells(run, Carrying::of(answer.clone(), envelope, sender));
            if let Err(error) = told.await {
                tracing::warn!(%error, "Could not keep what a step was told");
            }
        }
        let picked = match as_picked(&info, answer) {
            StepAnswer::Retry(picked) => Some(picked),
            _ => info.picked(),
        };
        picked.map(|picked| Planned {
            agent_id: picked.agent_id,
            model: picked.model,
            effort: picked.effort,
        })
    }

    /// Asks the person again about a step they answered for that Althar crashed on twice, before its agent had started: what
    /// they told it is kept in its thread, and the call is of who they picked.
    pub(super) async fn asks_what_was_answered(
        &self,
        run: &Run,
        attempt_id: &str,
        output: Option<&str>,
    ) -> Result<(), ActError> {
        self.keeps_words(run, attempt_id, output).await;
        let Some(KeptAnswer { info, answer, .. }) =
            KeptAnswer::read(&Waiting::read(output, "").place)
        else {
            return Ok(());
        };
        let asks = asked_again(&info, &answer, ("restarted", None));
        self.stuck(run, Some(attempt_id), asks).await.map(drop)
    }

    /// Carries on a step the person answered for, now it has the place it waited for.
    pub(super) async fn carries_on_answered(
        self: &Arc<Self>,
        run: &Run,
        attempt_id: &str,
        (kept, since): (KeptAnswer, &str),
    ) -> Result<(), ActError> {
        let KeptAnswer {
            info,
            answer,
            sender,
            by,
        } = kept;
        let envelope = self.answered_by(attempt_id, since);
        let carrying = Carrying {
            by,
            itself: by != Order::Person,
            ..Carrying::of(answer.clone(), envelope, sender)
        };
        let carried = self.carries_on(run, Some(attempt_id), &info, carrying.clone());
        let Err(error) = carried.await else {
            return Ok(());
        };
        self.answered_not_started(run, attempt_id, (&info, carrying), error)
            .await
    }

    /// As one carried on at once: an agent that can't start leaves the step needing the person, not admitted with nothing at
    /// work. What they told it is theirs in the task's thread, where whichever agent leads it next reads it first.
    pub(super) async fn answered_not_started(
        &self,
        run: &Run,
        attempt_id: &str,
        (info, carrying): (&StuckInfo, Carrying),
        error: SessionError,
    ) -> Result<(), ActError> {
        // Only Althar closing called it off: the step keeps its answer for the next launch.
        if error.is_quit() {
            return Ok(());
        }
        let asks = asked_again(
            info,
            &carrying.answer,
            ("failed_to_start", self.summarized(error)),
        );
        if matches!(carrying.answer, StepAnswer::Tell { .. })
            && let Err(error) = self.tells(run, carrying).await
        {
            tracing::warn!(%error, "Could not keep what a step was told");
        }
        self.stuck(run, Some(attempt_id), asks).await.map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(kept: &str) -> StuckInfo {
        StuckInfo::read(Json::parse(kept).unwrap())
    }

    fn retry(agent: &str, model: Option<&str>, effort: Option<&str>) -> StepAnswer {
        StepAnswer::Retry(Picked {
            agent_id: agent.to_owned(),
            account_id: None,
            model: model.map(str::to_owned),
            effort: effort.map(str::to_owned),
        })
    }

    #[test]
    fn a_start_that_failed_is_asked_about_as_of_the_agent_that_failed() {
        let about = info(
            r#"{"step":"implement","why":"usage_limit","detail":null,"agentId":"claude-code","round":1,"open":0,"provider":"them","model":"large"}"#,
        );
        let failed = |answer: &StepAnswer| {
            let asked = ("failed_to_start", Some("No session".to_owned()));
            asked_again(&about, answer, asked).json().text()
        };
        assert_eq!(
            failed(&retry("codex", Some("small"), Some("high"))),
            r#"{"step":"implement","round":1,"open":0,"why":"failed_to_start","detail":"No session","agentId":"codex","model":"small","effort":"high","picked":{"agentId":"codex","model":"small","effort":"high"}}"#,
        );
        // The same agent, on nothing else, keeps its call as it was.
        assert_eq!(
            failed(&retry("claude-code", None, None)),
            r#"{"step":"implement","why":"failed_to_start","detail":"No session","agentId":"claude-code","round":1,"open":0,"provider":"them","model":"large"}"#,
        );
        let told = StepAnswer::Tell {
            note: "Use the second API".to_owned(),
            quiet: false,
        };
        assert_eq!(failed(&told), failed(&retry("claude-code", None, None)));
    }

    #[test]
    fn an_agent_tried_again_goes_on_what_was_picked_for_it() {
        let about = info(
            r#"{"step":"implement","agentId":"codex","picked":{"agentId":"codex","model":"small","effort":"high"}}"#,
        );
        let again = |answer| as_picked(&about, answer);
        assert_eq!(
            again(retry("codex", None, None)),
            retry("codex", Some("small"), Some("high"))
        );
        // Another model isn't thought on as hard as that one was to be.
        assert_eq!(
            again(retry("codex", Some("large"), None)),
            retry("codex", Some("large"), None)
        );
        assert_eq!(
            again(retry("opencode", None, None)),
            retry("opencode", None, None)
        );
    }

    #[test]
    fn an_account_picked_and_removed_since_is_picked_no_more() {
        let there = HashSet::from(["acc_usual".to_owned()]);
        let picked = |account: &str| {
            info(&format!(
                r#"{{"step":"implement","agentId":"codex","picked":{{"agentId":"codex","model":"small","effort":"high","accountId":"{account}"}},"open":0}}"#
            ))
        };
        let again = |about: StuckInfo| {
            let answer = as_picked(&about, retry("codex", None, None));
            on_accounts_there(about, answer, &there)
        };
        let (about, answer) = again(picked("acc_work"));
        assert_eq!(answer, retry("codex", Some("small"), Some("high")));
        assert_eq!(
            about.json().text(),
            r#"{"step":"implement","agentId":"codex","picked":{"agentId":"codex","model":"small","effort":"high"},"open":0}"#
        );
        let (about, answer) = again(picked("acc_usual"));
        assert_eq!(about.json().text(), picked("acc_usual").json().text());
        let picked = answer
            .picked()
            .and_then(|picked| picked.account_id.as_deref());
        assert_eq!(picked, Some("acc_usual"));
    }
}
