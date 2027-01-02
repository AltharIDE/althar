//! What follows from a helper's turns and its session's end, its hour, and a restart (`heard`, `overTime` and `carryOn`,
//! packages/runtime/src/coordinator/helpers.ts).

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use althar_domain::Timestamp;
use althar_kit::background::{First, Scope};
use althar_record::sql;
use althar_rt_store::ActError;
use althar_rt_store::follow_ups::{End, EndKind, Given};
use althar_rt_store::reads::{first, rows};

use super::{AGENT_WENT, HELPER, HOUR, Helper, Helpers, KEPT_IDLE, TASK_SETTLED, helper_of};

/// How often the helpers' hours are looked at.
const HOUR_EVERY: Duration = Duration::from_secs(30);
/// How long after a launch those left at work are carried on.
const CARRIED_ON_AFTER: Duration = Duration::from_secs(2);
/// How long an end of its session waits for its turn's, which may have made it done.
const TURN_FIRST: Duration = Duration::from_millis(200);
/// How long what a helper left at work may keep its result.
const IDLE_WITHIN: Duration = Duration::from_secs(2 * 60);

impl Helpers {
    /// Hears the ends of helpers' turns and sessions, in the order they came: made to before what an earlier launch owed is
    /// given again.
    pub fn follow(&self, scope: &Scope) {
        let helpers = self.clone();
        let of = [EndKind::TurnEnded, EndKind::SessionEnded];
        let heard = move |end, given| {
            let helpers = helpers.clone();
            async move { Box::pin(helpers.heard(end, given)).await }
        };
        (self.parts().follow_ups).after("Helpers.afterEnd", &of, scope, heard);
    }

    /// Looks at their hours from now on, and carries on those an earlier launch left at work.
    pub fn begin(&self, scope: &Scope) {
        let background = &self.parts().background;
        let helpers = self.clone();
        background.every("Helpers.hours", scope, HOUR_EVERY, First::Now, move || {
            let helpers = helpers.clone();
            async move {
                if let Err(error) = Box::pin(helpers.look_at_hours()).await {
                    tracing::warn!(%error, "Could not look at helpers’ hours");
                }
            }
        });
        let helpers = self.clone();
        background.run("Helpers.carryOn", scope, move |looping| async move {
            looping.sleep(CARRIED_ON_AFTER).await;
            if let Err(error) = Box::pin(helpers.carry_on()).await {
                tracing::warn!(%error, "Could not carry helpers on after a restart");
            }
        });
    }

    async fn helper_where(
        &self,
        which: &'static str,
        value: &str,
    ) -> Result<Option<Helper>, ActError> {
        let value = value.to_owned();
        let read = self.read(move |connection| {
            first(
                connection,
                &format!("SELECT {HELPER} WHERE {which}"),
                [value],
                helper_of,
            )
        });
        Ok(read.await?)
    }

    /// Hands a part of what follows on to a fiber of its own, so it holds back none of what other helpers' ends wait for.
    fn hands_on(
        &self,
        given: &Given,
        name: &str,
        work: impl Future<Output = Result<(), ActError>> + Send + 'static,
    ) {
        let parts = self.parts();
        let scope: &Arc<Scope> = &parts.scope;
        if let Err(late) = parts.follow_ups.later(given, name, scope, work) {
            tracing::warn!(error = %late, "What follows from a helper's end was over already");
        }
    }

    /// A helper's turn ended, or its session went. After a restart, one at work is carried on as Althar starts, so of a turn's
    /// end an earlier launch didn't follow only its result goes to its lead, once; and of a session's end, nothing. One no
    /// longer at work may have ended in the earlier launch, which stopped before its lead was told: told now, once. One done
    /// whose session ends once its task settled, as settling stops every agent of it, is let go with it.
    async fn heard(&self, end: End, given: Given) -> Result<(), ActError> {
        let thread_id = match &end {
            End::TurnEnded(turn) => &turn.thread_id,
            End::SessionEnded(session) => &session.thread_id,
            _ => return Ok(()),
        };
        let Some(helper) = self.helper_where("thread_id = ?1", thread_id).await? else {
            return Ok(());
        };
        let after_restart = given.after_restart;
        if !helper.is_working() {
            if after_restart {
                let (helpers, id) = (self.clone(), helper.id.clone());
                self.hands_on(&given, "Helpers.tell", async move {
                    let telling = Box::pin(helpers.tell(&id, None));
                    let told = helpers.0.delivering.with_lock(&id, telling).await?;
                    helpers.hear(told).await
                });
            }
            if matches!(end, End::SessionEnded(_))
                && helper.state == "done"
                && self.is_settled(&helper.task_id).await?
            {
                self.let_go(&helper.id, &helper.thread_id).await?;
            }
            return Ok(());
        }
        let turn = match end {
            End::TurnEnded(turn) => turn,
            _ if after_restart => return Ok(()),
            _ => return self.session_went(&helper).await,
        };
        match turn.state.as_str() {
            // One that failed on its service is tried again, then its lead hears; one stopped is the stopper's to say.
            "failed" if !after_restart => {
                let (class, failure) = (turn.error_class.as_deref(), turn.failure.as_deref());
                self.turn_failed(helper, class, failure).await?;
            }
            "failed" | "interrupted" => {}
            _ => {
                self.tries().remove(&helper.id);
                let helpers = self.clone();
                // Done once nothing of its own is still at work.
                self.hands_on(&given, "Helpers.deliver", async move {
                    let sessions = helpers.sessions();
                    sessions.until_idle(&helper.thread_id, IDLE_WITHIN).await;
                    if let Err(error) = Box::pin(helpers.deliver(&helper)).await {
                        tracing::warn!(%error, "Could not bring a helper’s result to its lead");
                    }
                    Ok(())
                });
            }
        }
        Ok(())
    }

    /// Gone before it was done: the lead hears, and starts it again as it judges, or, where it was asked more, asks again.
    async fn session_went(&self, helper: &Helper) -> Result<(), ActError> {
        self.parts().background.clock().sleep(TURN_FIRST).await;
        if self.state_of(&helper.id).await?.as_deref() != Some("working") {
            return Ok(());
        }
        // Its task settled, which stops everything of it: it stops with it, and its lead isn't woken (ADR-068).
        if self.is_settled(&helper.task_id).await? {
            self.ended(&helper.id, "stopped", Some(TASK_SETTLED))
                .await?;
            return Ok(());
        }
        if !self.went_wrong(&helper.id, AGENT_WENT).await? {
            return Ok(());
        }
        let telling = Box::pin(self.tell(&helper.id, None));
        let told = self.0.delivering.with_lock(&helper.id, telling).await?;
        self.hear(told).await
    }

    fn before(&self, long: Duration) -> Result<String, ActError> {
        let now = self.parts().background.clock().now_millis();
        let long = i64::try_from(long.as_millis()).unwrap_or(i64::MAX);
        let at = Timestamp::from_millis(now.saturating_sub(long));
        Ok(at.map_err(althar_record::WriteError::from)?.to_string())
    }

    /// A helper past its hour, from its start or from when it was last asked, is stopped, and its lead told. One done whose
    /// task settled, or whose project was removed, is let go, where settling didn't let it go already; one done whose agent has
    /// been idle past its while has its session end, and is kept.
    pub async fn look_at_hours(&self) -> Result<(), ActError> {
        let finished = self.read(|connection| {
            let finished = "SELECT h.id, h.thread_id FROM helpers h JOIN tasks k ON k.id = h.task_id JOIN projects p ON p.id = h.project_id
                WHERE h.state = 'done' AND h.let_go_at IS NULL AND (k.settled_at IS NOT NULL OR p.archived_at IS NOT NULL)";
            rows(connection, finished, [], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
        });
        for (id, thread_id) in finished.await? {
            self.let_go(&id, &thread_id).await?;
        }
        let since = self.before(KEPT_IDLE)?;
        let idle = self.read(move |connection| {
            let idle = "SELECT thread_id FROM helpers WHERE state = 'done' AND let_go_at IS NULL AND ended_at <= ?1";
            rows(connection, idle, [since], |row| row.get::<_, String>(0))
        });
        for thread_id in idle.await? {
            let running = self.sessions().summary(&thread_id);
            if let Some(running) = running.filter(|running| running.turn_started_at.is_none()) {
                (self.sessions())
                    .retire_idle(&thread_id, &running.session_id)
                    .await;
            }
        }
        self.kept_commits_go().await?;
        let since = self.before(HOUR)?;
        let late = self.read(move |connection| {
            let late = format!(
                "SELECT {HELPER} WHERE state = 'working' AND coalesce(asked_at, started_at) <= ?1"
            );
            rows(connection, &late, [since], helper_of)
        });
        for helper in late.await? {
            let why =
                "it worked for its hour, its most, and was stopped. What it said is on its thread.";
            Box::pin(self.failed_for_good(&helper, why)).await?;
        }
        Box::pin(self.tell_untold(self.before(HOUR)?)).await
    }

    /// A writing helper's kept commit goes once its task settles: nothing is left to bring it into.
    async fn kept_commits_go(&self) -> Result<(), ActError> {
        let kept = self.read(|connection| {
            let kept = "SELECT h.id, h.kept_ref, coalesce(
                  (SELECT l.path FROM folders w JOIN repository_locations l ON l.binding_id = w.binding_id WHERE w.id = h.folder_id LIMIT 1),
                  (SELECT w.path FROM folders w WHERE w.id = h.folder_id)) AS path
                FROM helpers h JOIN tasks k ON k.id = h.task_id WHERE h.kept_ref IS NOT NULL AND k.settled_at IS NOT NULL";
            rows(connection, kept, [], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            })
        });
        for (id, kept, path) in kept.await? {
            if let Some(path) = path {
                // A repository that is gone has nothing kept.
                let delete = ["update-ref", "-d", kept.as_str()];
                let _ = self.parts().git.git(Path::new(&path), delete).await;
            }
            self.write(move |writing| {
                let gone = sql!("UPDATE helpers SET kept_ref = NULL WHERE id = ?1");
                writing.run(gone, [&id])?;
                Ok(())
            })
            .await?;
        }
        Ok(())
    }

    /// After a restart, a helper that was at work carries on: its agent started again on its thread, told to go on from where
    /// it stands. One that can't start is its lead's to hear of, as a failure.
    async fn carry_on(&self) -> Result<(), ActError> {
        for id in &self.0.left_over {
            let helper = self
                .helper_where("id = ?1 AND state = 'working'", id)
                .await?;
            if let Some(helper) = helper {
                self.carries_on(&helper).await?;
            }
        }
        Ok(())
    }

    async fn carries_on(&self, helper: &Helper) -> Result<(), ActError> {
        let (sessions, thread) = (self.sessions(), helper.thread_id.as_str());
        if self.is_settled(&helper.task_id).await? {
            self.ended(&helper.id, "stopped", Some(TASK_SETTLED))
                .await?;
            return Ok(());
        }
        if sessions.on(thread).is_some() {
            return Ok(());
        }
        let started = sessions.start_last(thread).await.unwrap_or_else(|error| {
            tracing::warn!(%error, "A helper's agent couldn't start again");
            false
        });
        // The person may have stopped it while its agent was starting: no continuation or failure revives it.
        let working = self.state_of(&helper.id).await?.as_deref() == Some("working");
        if !working || self.is_settled(&helper.task_id).await? {
            if started {
                self.stops(thread).await;
            }
            if working {
                self.ended(&helper.id, "stopped", Some(TASK_SETTLED))
                    .await?;
            }
            return Ok(());
        }
        if !started {
            let why = "Althar restarted, and its agent couldn’t start again.";
            return Box::pin(self.failed_for_good(helper, why)).await;
        }
        let body = "Althar restarted while you worked. Carry on with what you were asked, from where it stands.";
        sessions.send(self.message(thread, body, None)?).await?;
        Ok(())
    }
}
