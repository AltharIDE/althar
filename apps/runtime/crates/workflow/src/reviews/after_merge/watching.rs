//! How a reviewer after a merge ends. One whose turn ended without its report is told once more to make it; ending again without
//! one, its review stops, said in the task's thread. One whose turn failed, or whose agent went by itself, is owed again. A fix
//! ships once the turn that makes it is over.

use std::collections::{HashMap, HashSet};
use std::sync::{MutexGuard, PoisonError};

use althar_domain::kinds;
use althar_kit::background::Scope;
use althar_record::Envelope;
use althar_record::json::Json;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::cards::touch_task;
use althar_rt_store::follow_ups::{End, EndKind, FollowUps, SessionEnd, TurnEnd};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, content};

use super::record::{Row, owed_again, say, set_state};
use super::reporting::running_on;
use super::{Inner, MergeReviews, Ships};

const REPORT: &str = "Your review isn't done until you call Althar's report_review tool. Call it now with your verdict, a summary and your findings.";

impl MergeReviews {
    /// Hears how its reviewers' turns and sessions end, for as long as `scope` lasts. After a restart a review cut short starts
    /// again (`retries`), so of an end an earlier launch didn't follow nothing is done twice.
    pub fn follow(&self, follow_ups: &FollowUps, scope: &Scope) {
        let reviews = self.clone();
        let of = [EndKind::TurnEnded, EndKind::SessionEnded];
        follow_ups.after("MergeReviews.watched", &of, scope, move |end, given| {
            let reviews = reviews.clone();
            async move {
                if given.after_restart {
                    return Ok(());
                }
                match end {
                    End::TurnEnded(turn) => {
                        reviews.ships_fixes(&turn).await?;
                        reviews.turn_ended(&turn).await
                    }
                    End::SessionEnded(session) => reviews.session_ended(&session).await,
                    _ => Ok(()),
                }
            }
        });
    }

    /// Its agent gone by itself: what follows is its session's end's to say, its turn's with it. Started again already, it is that
    /// session that counts; and one stopped was stopped by who knows what comes next.
    async fn session_ended(&self, session: &SessionEnd) -> Result<(), ActError> {
        let inner = &self.0;
        if session.state != "lost" || inner.sessions.on(&session.thread_id).is_some() {
            return Ok(());
        }
        let Some(row) = inner.running_on(&session.thread_id).await? else {
            return Ok(());
        };
        inner.reminds_anew(&row.url);
        inner.failed(&row, "agent_exited").await
    }

    async fn turn_ended(&self, turn: &TurnEnd) -> Result<(), ActError> {
        let inner = &self.0;
        let Some(row) = inner.running_on(&turn.thread_id).await? else {
            return Ok(());
        };
        // One that failed, out of usage or out of reach, is tried again from the start, after a longer wait each time.
        if let Some(class) = &turn.error_class {
            return match class.as_str() {
                "turn_in_progress" => Ok(()),
                class => inner.failed(&row, class).await,
            };
        }
        if turn.state != "completed" {
            return Ok(());
        }
        let first_time = inner.reminded().insert(row.url.clone());
        if first_time {
            let reminded = inner.reminds(&row, &turn.thread_id).await;
            // Never reminded, it would be waited on with nobody at it: owed again, it is tried from the start.
            if reminded.is_err() {
                inner.reminds_anew(&row.url);
                inner.failed(&row, "not_reminded").await?;
            }
            return reminded;
        }
        inner.reminds_anew(&row.url);
        let (of, id) = (row.clone(), turn.turn_id.clone());
        let session = inner.write(move |writing| {
            let why = "Its reviewer ended without saying what it found.";
            set_state(writing, &of.url, ("stopped", Some(why)))?;
            let words = of.words();
            let said = content!(Notice;
                "source" => "runtime",
                "severity" => "warning",
                "title" => format!("The review after {words} merged stopped: its reviewer ended without saying what it found."),
                "description" => Json::Null,
            );
            say(writing, &of, &said)?;
            touch_task(writing, &of.task_id)?;
            // The session whose turn this was, which goes: not one started on the thread since.
            writing.read(|connection| {
                let session = "SELECT provider_session_id FROM turn_deliveries WHERE id = ?1";
                first(connection, session, [&id], |row| row.get::<_, String>(0)).map_err(ActError::from)
            })
        });
        let session = session.await?;
        inner.done(self.clone(), row, (turn.thread_id.clone(), session));
        Ok(())
    }

    /// A fix whose turn is over ships as the task's next pull request.
    async fn ships_fixes(&self, turn: &TurnEnd) -> Result<(), ActError> {
        let inner = &self.0;
        if inner.fixing().is_empty() {
            return Ok(());
        }
        let id = turn.turn_id.clone();
        let given = inner.read(move |connection| {
            let given = "SELECT user_input_id FROM turn_delivery_inputs WHERE delivery_id = ?1";
            rows(connection, given, [id], |row| row.get::<_, String>(0))
        });
        let given = given.await?;
        let over: Vec<Ships> = {
            let mut fixing = inner.fixing();
            let over = given.iter().filter_map(|input| fixing.remove(input));
            over.collect()
        };
        for ships in over {
            drop((inner.background).fork("MergeReviews.ships", &inner.scope, ships));
        }
        Ok(())
    }
}

impl Inner {
    pub(super) fn reminded(&self) -> MutexGuard<'_, HashSet<String>> {
        self.reminded.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn fixing(&self) -> MutexGuard<'_, HashMap<String, Ships>> {
        self.fixing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A review tried again, or over: its next reviewer is reminded as this one was.
    fn reminds_anew(&self, url: &str) {
        self.reminded().remove(url);
    }

    async fn running_on(&self, thread_id: &str) -> Result<Option<Row>, ActError> {
        let thread = thread_id.to_owned();
        self.read(move |connection| running_on(connection, &thread))
            .await
    }

    async fn failed(&self, row: &Row, why: &str) -> Result<(), ActError> {
        let (url, why) = (
            row.url.clone(),
            format!("Its reviewer’s turn failed ({why})."),
        );
        self.write(move |writing| owed_again(writing, &url, &why))
            .await
    }

    async fn reminds(&self, row: &Row, thread_id: &str) -> Result<(), ActError> {
        let payload = Self::threads_payload(thread_id, "remind", &row.url);
        let envelope = self.sends(payload, self.instance.system_id.clone()).await?;
        let message = Message {
            quiet: true,
            ..Message::of(envelope, thread_id, REPORT)
        };
        self.sessions.send(message).await.map(drop)
    }

    /// The command a thread is told something by, as `actor_id`'s.
    pub(super) async fn sends(
        &self,
        payload: Json,
        actor_id: String,
    ) -> Result<Envelope, ActError> {
        let device = self.instance.device_id.clone();
        self.write(move |writing| {
            Ok(Envelope {
                command_id: writing.id::<kinds::Command>()?,
                command_type: "thread.send",
                actor_id,
                on_behalf_of: None,
                device_id: device,
                aggregate_id: None,
                payload,
            })
        })
        .await
    }
}
