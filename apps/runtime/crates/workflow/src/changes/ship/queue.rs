//! The changes of a task that ship after one of them, each in a Ship of its own (`shipNext`, `nextGivenUp`, `shipLeft`,
//! packages/runtime/src/workflow/runs/runShipping.ts): begun once the Ship before is over, taken up again at a launch where a
//! stop came between the two, and said in the task's thread where they are given up. And a review put on a task once its work
//! went up (`reviewHead`, planChanges.ts there), which is one more that follows what is under way.

use std::sync::Arc;

use althar_kit::background::Loop;
use althar_kit::errors::ErrorCode;
use althar_record::ledger::Cause;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, sql};
use althar_rt_read::thread::ship::Route;
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, ReadError, content};

use super::is_working;
use super::kept::AFTER_TURN_WAIT;
use super::parameters::{Ship, plan_of};
use super::pressing::{Asked, NEXT_SHIP_EVERY, NEXT_SHIP_TRIES};
use crate::changes::Inner;
use crate::changes::heard::thread_of;
use crate::failed::Failed;

/// A Ship that is over, with what is still to ship after it.
#[derive(Clone)]
pub(super) struct Before {
    pub run: String,
    pub project: String,
    pub task: String,
    pub ship: Ship,
}

/// The Ships over as Althar stopped with changes still to ship after them, and none begun since. One kept by a version that
/// didn't keep what each was at has none: what they were pressed at isn't known.
pub(super) fn unshipped_since(connection: &Connection) -> Result<Vec<Before>, ReadError> {
    let last: Vec<(String, String, String, String)> = rows(
        connection,
        "SELECT r.id, r.project_id, r.task_id, r.parameters FROM tasks k JOIN runs r ON r.id = (
            SELECT id FROM runs WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1)
            WHERE k.state = 'open' AND k.project_id IN (SELECT id FROM projects WHERE archived_at IS NULL)
              AND r.state = 'succeeded' AND instr(r.parameters, '\"nextHeads\"') > 0",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    let mut all = Vec::new();
    for (run, project, task, parameters) in last {
        // One whose plan can't be read keeps none of the others back.
        let plan = match plan_of(&parameters) {
            Ok(plan) => plan,
            Err(error) => {
                tracing::warn!(%error, "Could not read what was still to ship");
                continue;
            }
        };
        let ship = Ship::of(&plan);
        let ship = ship.filter(|ship| ship.next_heads.is_some() && !ship.next.is_empty());
        all.extend(ship.map(|ship| Before {
            run,
            project,
            task,
            ship,
        }));
    }
    Ok(all)
}

impl Inner {
    /// Ships the task's next change, once the Ship before it is over and nothing of the task is at work. Where it can't, what
    /// is left of them is given up, and said.
    pub(super) fn ships_next(self: &Arc<Self>, before: Before) {
        let (inner, system) = (self.clone(), self.listening.instance.system_id.clone());
        let listening = &self.listening;
        let ship = &before.ship;
        let route = ship.route.clone().or_else(|| {
            ship.merges.then(|| Route {
                review: true,
                far: "merge".to_owned(),
            })
        });
        let asked = Asked {
            route,
            queued: Some(ship.next.clone()),
            queued_heads: ship.next_heads.clone().unwrap_or_default(),
            seen: ship.seen.clone(),
            open_draft: ship.open_draft,
            ..Asked::default()
        };
        listening
            .background
            .run("Ship.next", &listening.scope, move |turns| async move {
                for tries in 0.. {
                    let cause = Cause {
                        actor_id: system.clone(),
                        command_id: None,
                    };
                    let shipping = inner.presses(cause, before.task.clone(), asked.clone());
                    let Err(failed) = turns.round(shipping).await else {
                        return;
                    };
                    if inner.cut().is_err() {
                        return;
                    }
                    let working = is_working(&failed);
                    if working && tries < NEXT_SHIP_TRIES {
                        turns.sleep(NEXT_SHIP_EVERY).await;
                        continue;
                    }
                    tracing::warn!(error = %failed, "Could not ship the next change");
                    let why = match working {
                        true => "The task was still at work. Ship it once that is done.".to_owned(),
                        false => format!("{} Ship it again.", inner.said(failed)),
                    };
                    if let Err(error) = turns.round(inner.gives_up(&before, why)).await {
                        tracing::warn!(%error, "Could not say which changes didn’t ship");
                    }
                    return;
                }
            });
    }

    /// A review put on a task whose work is up in an open pull request: once its lead's turn is over, and the run that was ending
    /// is, a round of the review's own reads the task's branch, from the last review or, with none, all of it, with whatever
    /// waits for Ship there too, which stays held. Where it can't start, or there is nothing to read, Ship reviews it as the plan
    /// says.
    pub(super) fn reviews_head(self: &Arc<Self>, (task, actor): (String, String)) {
        let inner = self.clone();
        let listening = &self.listening;
        let asked = Asked {
            review_only: true,
            ..Asked::default()
        };
        let reviewing = move |turns: Loop| async move {
            let its = task.clone();
            let thread = inner
                .listening
                .read(move |connection| thread_of(connection, &its));
            if let Ok(Some(thread)) = turns.round(thread).await {
                let over = async {
                    let idle = inner.listening.lead.until_idle(thread, AFTER_TURN_WAIT);
                    idle.await;
                };
                turns.round(turns.outside(over)).await;
            }
            for tries in 0.. {
                let cause = Cause {
                    actor_id: actor.clone(),
                    command_id: None,
                };
                let shipping = inner.presses(cause, task.clone(), asked.clone());
                let Err(failed) = turns.round(shipping).await else {
                    return;
                };
                if inner.cut().is_err() {
                    return;
                }
                if is_working(&failed) && tries < NEXT_SHIP_TRIES {
                    turns.sleep(NEXT_SHIP_EVERY).await;
                    continue;
                }
                let refused = matches!(&failed, Failed::Act(ActError::Refused(code))
                    if matches!(**code, ErrorCode::ShipRefused { .. }));
                if !refused {
                    tracing::warn!(error = %failed, "Could not start the review added to the task");
                }
                return;
            }
        };
        (listening.background).run("Ship.reviewHead", &listening.scope, reviewing);
    }

    /// The changes still to ship aren't: their task's thread says which still wait, once, and no launch takes them up again.
    async fn gives_up(&self, before: &Before, why: String) -> Result<(), Failed> {
        let listening = &self.listening;
        let theirs: Vec<String> = before
            .ship
            .next
            .iter()
            .flat_map(|group| group.split(',').map(str::to_owned))
            .collect();
        let (mut waiting, _) = listening.waiting_changes(&before.task, None).await?;
        waiting.retain(|(folder, _)| theirs.contains(folder));
        let before = before.clone();
        let giving_up = move |writing: &Writing<'_>| {
            writing.run(
                sql!(
                    "UPDATE runs SET parameters = json_remove(parameters, '$.ships.nextHeads'), revision = revision + 1 WHERE id = ?1"
                ),
                [&before.run],
            )?;
            let read = writing.read(|connection| {
                let thread = thread_of(connection, &before.task)?;
                let folders: Vec<(String, String)> = rows(
                    connection,
                    "SELECT id, coalesce(name, branch) FROM folders WHERE task_id = ?1 ORDER BY created_at, rowid",
                    [&before.task],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                Ok::<_, ActError>((thread, folders))
            })?;
            let (Some(thread), folders) = read else {
                return Ok(());
            };
            let mut names: Vec<String> = Vec::new();
            for (folder, name) in folders {
                if waiting.iter().any(|(one, _)| *one == folder) && !names.contains(&name) {
                    names.push(name);
                }
            }
            if !names.is_empty() {
                let said = content!(Notice;
                    "source" => "runtime",
                    "severity" => "warning",
                    "title" => format!("Not shipped: {}. {why}", names.join(", ")),
                    "description" => None::<String>,
                );
                add_item(writing, &At::of(&before.project, &thread), &said)?;
            }
            touch_card(writing, &before.task)
        };
        Ok(listening.ledger.write(None, giving_up).await?)
    }
}
