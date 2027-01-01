//! What waits for a usage limit to reset, for an agent's service to answer, or for a cause on this computer to go, goes on once
//! it does (`holds`, `backOnline`, `afterCause` and `lookAtCause`, packages/runtime/src/workflow/runs/recovery.ts), the soonest
//! first, or sooner where something new waits; after a restart too. Each is its own: one whose hold can't be read is left out,
//! and one that can't go on waits a while, as the rest go on. A step that waits on something outside is looked at as `outside`
//! says.

use std::collections::HashMap;

use althar_domain::kinds;
use althar_kit::background::Loop;
use althar_kit::clock::iso_of_millis;
use althar_kit::js::date_parse;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, fields, set};
use althar_rt_place::agents::installs::start_cause::{cause_known, has_gone};
use althar_rt_place::connections::services::EVERY;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_store::backoff::Backoff;
use althar_rt_store::decided_from::DecidedFrom;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};

use super::answering::{Answering, StuckSaid};
use super::carrying::{Picked, StepAnswer};
use super::connection::tries_of;
use super::outside::{self, Outside, outside};
use super::resuming::{Failing, Resuming};
use super::service::Runs;
use super::stuck_info::StepKind;

/// How long it waits to look again where it couldn't read what waits, in milliseconds.
const NOT_READ: i64 = 30_000;

const EVERY_MILLIS: i64 = EVERY.as_millis() as i64;

/// What a step is held for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum For {
    /// Its account's reset.
    Reset,
    /// Its agent's service to answer again.
    Service,
    /// A cause on this computer that another task's card asks about, by its key, and the path in the way.
    Cause(String, Option<String>),
}

/// A step held.
#[derive(Clone, Debug)]
struct Held {
    task_id: String,
    project_id: String,
    resuming: Resuming,
    /// What it keeps of its wait, whole, and when it is due by it.
    hold: Json,
    until: i64,
    held_for: For,
}

/// The steps held so, of runs that go on.
fn held(connection: &Connection) -> Result<Vec<Held>, ReadError> {
    let held = "SELECT r.task_id, r.project_id, a.id, n.node_key, n.iteration, a.output, a.hold_reason
        FROM runs r JOIN workflow_executions e ON e.run_id = r.id JOIN nodes n ON n.execution_id = e.id
        JOIN node_attempts a ON a.node_id = n.id
        JOIN tasks k ON k.id = r.task_id JOIN projects p ON p.id = r.project_id
        WHERE r.state = 'running' AND a.state = 'held' AND a.hold_reason IN ('usage_limit', 'agent_unavailable')
          AND k.state IN ('draft', 'open') AND p.archived_at IS NULL";
    type Row = (String, String, String, String, i64, Option<String>, String);
    let kept: Vec<Row> = rows(connection, held, [], |row| {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
            row.get(5)?,
            row.get(6)?,
        ))
    })?;
    let read = |(task_id, project_id, attempt_id, key, round, output, reason): Row| {
        let hold = Json::parse(&output?).ok()?;
        let text = |name: &str| hold.text_of(name).map(str::to_owned);
        let held_for = match hold.get("local") {
            _ if reason == "usage_limit" => For::Reset,
            None => For::Service,
            Some(local) => {
                let path = local.text_of("path").map(str::to_owned);
                For::Cause(local.text_of("key")?.to_owned(), path)
            }
        };
        Some(Held {
            task_id,
            project_id,
            resuming: Resuming {
                attempt_id,
                step: StepKind::of(&key)?,
                round,
                agent_id: text("heldFor")?,
                account_id: text("account"),
                model: text("model"),
            },
            until: date_parse(hold.text_of("until")?)?,
            held_for,
            hold,
        })
    };
    let each = kept.into_iter().filter_map(|row| {
        let held = read(row);
        if held.is_none() {
            tracing::warn!(place = "Runs.held", "Could not read why a step is held");
        }
        held
    });
    Ok(each.collect())
}

/// A card about a cause on this computer whose path the disk can show.
#[derive(Clone, Debug)]
struct Card {
    id: String,
    agent_id: String,
    key: String,
    path: String,
    /// When it was asked, which is when its path was first looked at.
    asked_at: Option<i64>,
}

fn cards(connection: &Connection) -> Result<Vec<Card>, ReadError> {
    let cards = "SELECT id, created_at, json_extract(payload, '$.agentId'), json_extract(payload, '$.cause.key'), json_extract(payload, '$.cause.path')
        FROM attention_requests WHERE kind = 'stuck' AND state = 'open' AND json_extract(payload, '$.why') = 'local_cause'
          AND json_extract(payload, '$.agentId') IS NOT NULL AND json_extract(payload, '$.cause.key') IS NOT NULL
          AND json_extract(payload, '$.cause.path') IS NOT NULL";
    let cards = rows(connection, cards, [], |row| {
        let asked_at: String = row.get(1)?;
        Ok(Card {
            id: row.get(0)?,
            agent_id: row.get(2)?,
            key: row.get(3)?,
            path: row.get(4)?,
            asked_at: date_parse(&asked_at),
        })
    })?;
    Ok(cards
        .into_iter()
        .filter(|card| cause_known(&card.key))
        .collect())
}

/// Whether a card of the project asks about a cause still.
fn is_asked(connection: &Connection, project_id: &str, key: &str) -> Result<bool, ReadError> {
    let asked = "SELECT 1 FROM attention_requests WHERE project_id = ?1 AND kind = 'stuck' AND state = 'open'
        AND json_extract(payload, '$.cause.key') = ?2 LIMIT 1";
    Ok(first(connection, asked, [project_id, key], |_| Ok(()))?.is_some())
}

/// What can go on, or is looked at again, once its time comes.
#[derive(Clone, Debug)]
enum Due {
    Step(Held),
    Outside(Box<Outside>),
    Card(Card),
}

impl Due {
    fn key(&self) -> &str {
        match self {
            Self::Step(held) => &held.resuming.attempt_id,
            Self::Outside(held) => &held.attempt_id,
            Self::Card(card) => &card.id,
        }
    }
}

/// What the loop knows from one look to the next.
#[derive(Default)]
struct Known {
    /// When each card's path was last looked at, so the disk is looked at as often as a lost connection is.
    looked: HashMap<String, i64>,
    tried: Backoff,
}

impl Runs {
    /// Carries on what waits for a reset or for a cause to go, an earlier launch's too, for as long as its scope lasts.
    pub(super) fn carries_on_held(&self) {
        let inner = &self.0;
        inner.services.wakes(inner.holds_changed.clone());
        let (runs, told) = (self.clone(), inner.agents.plan_usage.told());
        let hears = move |looping: Loop| async move {
            let each = |_| async {
                runs.0.holds_changed.offer(());
            };
            looping.stream::<_, _, _, ()>(&told, each).await;
        };
        (inner.background).run::<_, _, ()>("Runs.usageHeard", &inner.scope, hears);
        let runs = self.clone();
        let carries = move |looping: Loop| async move { runs.holds(&looping).await };
        (inner.background).run::<_, _, ()>("Runs.held", &inner.scope, carries);
    }

    async fn holds(&self, looping: &Loop) {
        let mut known = Known::default();
        loop {
            // When it looks again: at once where something was done.
            let mut next = None;
            let looks = async {
                let due = self.next_due(&mut known).await;
                let now = self.0.now_millis();
                next = match due {
                    Ok(Some((at, due))) if at <= now => {
                        self.does(&due, &mut known).await;
                        Some(now)
                    }
                    Ok(next) => next.map(|(at, _)| at),
                    Err(error) => {
                        tracing::warn!(place = "Runs.holds", %error, "Could not read what is held");
                        Some(now + NOT_READ)
                    }
                };
            };
            looping.round(looks).await;
            let changed = &self.0.holds_changed;
            let woken = match next {
                Some(at) if at <= self.0.now_millis() => continue,
                None => looping.take(changed).await,
                Some(at) => looping.take_until(changed, at).await.map(drop),
            };
            if woken.is_err() {
                return;
            }
        }
    }

    /// What goes on first, and when.
    async fn next_due(&self, known: &mut Known) -> Result<Option<(i64, Due)>, ActError> {
        let read = |connection: &Connection| {
            Ok((held(connection)?, outside(connection)?, cards(connection)?))
        };
        let (held, outside, cards) = self.0.reads.run(Lane::Background, read).await?;
        let mut due = Vec::new();
        // Offline, nothing waiting for the connection is due: the computer coming back says so.
        let online = self.0.services.is_online();
        for held in held {
            if held.held_for == For::Service && !online {
                continue;
            }
            let at = match held.held_for == For::Reset && self.is_back(&held).await {
                true => 0,
                false => held.until,
            };
            due.push((at, Due::Step(held)));
        }
        due.extend((outside.into_iter()).map(|held| (held.due(), Due::Outside(Box::new(held)))));
        (known.looked).retain(|id, _| cards.iter().any(|card| &card.id == id));
        for card in cards {
            // One just asked about was in the way as it was asked: first looked at a while later.
            let looked = (known.looked.get(&card.id).copied()).or(card.asked_at);
            due.push((looked.unwrap_or(0) + EVERY_MILLIS, Due::Card(card)));
        }
        let waits = |key: &str| due.iter().any(|(_, due)| due.key() == key);
        known.tried.keeps(waits);
        let after = due.into_iter().map(|(at, due)| {
            let at = at.max(known.tried.not_before(due.key()));
            (at, due)
        });
        Ok(after.min_by_key(|(at, _)| *at))
    }

    /// Whether a step held for a limit needn't wait for its time: its account isn't out any more, as the person reset it or a
    /// fresh reading shows room, or they turned its agent off since, and it goes where its work goes now. A new step held for
    /// being nearly out waits for its time. One held only while another agent takes it over, its hold saying no why, waits for
    /// its time whatever comes: that one has it. What can't be read waits too.
    async fn is_back(&self, held: &Held) -> bool {
        if held.hold.get("why").is_none() {
            return false;
        }
        let limits = self.0.limits();
        let agent_id = &held.resuming.agent_id;
        if limits.agent_off(agent_id).await.unwrap_or(false) {
            return true;
        }
        if held.hold.get("left").is_some() {
            return false;
        }
        let out = match &held.resuming.account_id {
            Some(account) => limits.out_account(account).await,
            None => limits.out(agent_id, Some(&held.project_id)).await,
        };
        matches!(out, Ok(None))
    }

    async fn does(&self, due: &Due, known: &mut Known) {
        let done = match due {
            Due::Step(held) => match &held.held_for {
                For::Reset => Box::pin(self.resumes(held, None)).await,
                For::Service => Box::pin(self.back_online(held)).await,
                For::Cause(key, path) => {
                    Box::pin(self.after_cause(held, (key, path.as_deref()))).await
                }
            },
            Due::Outside(held) => Box::pin(self.0.looks_at_outside(held)).await,
            Due::Card(card) => {
                (known.looked).insert(card.id.clone(), self.0.now_millis());
                Box::pin(self.looks_at_cause(card)).await
            }
        };
        match done {
            Ok(()) => {
                known.tried.passed(due.key());
                if let Due::Outside(held) = due {
                    self.rests_unkept(held, &mut known.tried).await;
                }
            }
            Err(error) if error.is_quit() => {}
            Err(error) => {
                tracing::warn!(place = "Runs.resume", %error, "What was held couldn't go on");
                known.tried.failed(due.key(), self.0.now_millis());
            }
        }
    }

    /// A look that kept nothing of its step's wait, the person's words being on their way to releasing it, say, left it due as
    /// it was: it is looked at again a while later, never at once, so the loop goes on with the rest.
    async fn rests_unkept(&self, held: &Outside, tried: &mut Backoff) {
        let of = held.clone();
        let same = self.0.read(move |connection| of.is_as_read(connection));
        if same.await.unwrap_or(true) {
            let again = self.0.now_millis() + outside::EVERY;
            tried.rests(&held.attempt_id, again);
        }
    }

    async fn resumes(&self, held: &Held, failing: Option<Failing>) -> Result<(), SessionError> {
        let Some(run) = self.0.current(&held.task_id).await? else {
            return Ok(());
        };
        let resuming = &held.resuming;
        self.0.resumes(&run, resuming, (failing, false)).await
    }

    /// A step held for its service: where that answers, it carries on; where it doesn't yet, though the computer says it is
    /// online, it waits for the connection, and asks again a while later.
    async fn back_online(&self, held: &Held) -> Result<(), SessionError> {
        if self.0.service_answers(&held.resuming.agent_id).await {
            let failing = Failing {
                tries: tries_of(Some(&held.hold)),
                local: false,
            };
            return self.resumes(held, Some(failing)).await;
        }
        let step = (held.task_id.as_str(), held.resuming.attempt_id.as_str());
        let waits = self.0.waits_for_service(step, held.hold.clone());
        Ok(waits.await?)
    }

    /// A step that waits on the cause another task's card asks about (DEV-285): it goes on once the cause is gone, as the disk
    /// shows, or once that card is answered, by the person or the coordinator; else it looks again a while later.
    async fn after_cause(
        &self,
        held: &Held,
        (key, path): (&str, Option<&str>),
    ) -> Result<(), SessionError> {
        let gone = has_gone(&self.0.agents.base, key, path).await;
        let (project, about) = (held.project_id.clone(), key.to_owned());
        let asked = self
            .0
            .read(move |connection| is_asked(connection, &project, &about));
        if gone || !asked.await? {
            let failing = Failing {
                tries: 0,
                local: true,
            };
            return self.resumes(held, Some(failing)).await;
        }
        let (attempt, mut hold) = (held.resuming.attempt_id.clone(), held.hold.clone());
        let waits_on = self.0.write(move |writing| {
            let still = writing.read(|connection| {
                let still = "SELECT 1 FROM node_attempts WHERE id = ?1 AND state = 'held' AND hold_reason = 'agent_unavailable'";
                first(connection, still, [&attempt], |_| Ok(())).map_err(ActError::from)
            })?;
            if still.is_some() {
                hold.set_before("until", iso_of_millis(writing.millis() + EVERY_MILLIS), &[]);
                writing.change(&attempt, &set!("node_attempts"; "output" => hold.text()))?;
            }
            Ok(())
        });
        Ok(waits_on.await?)
    }

    /// A card about a cause on this computer whose path is no longer in the way, such as the stray file someone removed: the
    /// step is tried again on its agent, as its card's "Try again" would (DEV-285).
    async fn looks_at_cause(&self, card: &Card) -> Result<(), SessionError> {
        if !has_gone(&self.0.agents.base, &card.key, Some(&card.path)).await {
            return Ok(());
        }
        let instance = &self.0.instance;
        let (system, device) = (instance.system_id.clone(), instance.device_id.clone());
        let payload = fields! { "attentionId" => &card.id, "causeGone" => true };
        let envelope = self.0.write(move |writing| {
            Ok(Envelope {
                command_id: writing.id::<kinds::Command>()?,
                command_type: "attention.answer_stuck",
                actor_id: system,
                on_behalf_of: None,
                device_id: device,
                aggregate_id: None,
                payload,
            })
        });
        let again = StepAnswer::Retry(Picked {
            agent_id: card.agent_id.clone(),
            ..Picked::default()
        });
        let answering = Answering {
            envelope: envelope.await?,
            attention_id: card.id.clone(),
            said: StuckSaid::Goes(again),
            sender: None,
            from: DecidedFrom::althar(),
            again: false,
        };
        Box::pin(self.answer_stuck(answering)).await
    }
}
