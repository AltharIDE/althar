//! The person's answer to the coordinator's card asking to stop, hold, restart, settle or accept a task (`answer`,
//! packages/runtime/src/coordinator/taskActions.ts): their yes makes the move, as the task's own button does.

use althar_domain::{AggregateType, ThreadItemKind};
use althar_record::json::Json;
use althar_record::ledger::Cause;
use althar_record::{Fact, Writing, fields};
use althar_rt_store::items::{At, Content, add_item, update_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};
use althar_rt_workflow::runs::answering::StuckSaid;
use althar_rt_workflow::runs::carrying::StepAnswer;

use super::{Given, Moves, Named, NotMoved, Outcome, TaskMove, task_of};

/// A card not answered yet.
struct Card {
    project_id: String,
    item_id: String,
    content: Content,
    made_at: String,
    task_id: String,
    asked: String,
    /// The task it asks about, where its project still has it.
    task: Option<Named>,
}

/// What a card was answered with.
struct Came {
    state: &'static str,
    said: Option<String>,
    /// What its task's own thread says, where the move was made.
    line: Option<(At, String)>,
}

fn unread(item_id: &str) -> ReadError {
    ReadError::unreadable("the card", format!("asking of a task ({item_id})"))
}

/// What the card asked the move with: the heads the coordinator read, or the stuck step and the answer to it.
fn given(card: &Content, made_at: &str) -> Given {
    let head = |head: &Json| {
        let of = |name: &str| head.text_of(name).map(str::to_owned);
        Some((of("repository")?, of("head")?))
    };
    let heads = match card.get("heads") {
        Some(Json::List(heads)) => heads.iter().filter_map(head).collect(),
        _ => Vec::new(),
    };
    let answer = card
        .get("answer")
        .and_then(|answer| match answer.text_of("kind") {
            Some("wait") => Some(StuckSaid::Waits),
            _ => StepAnswer::read(answer).map(StuckSaid::Goes),
        });
    Given {
        // One that names no commit says none it may merge or push.
        heads: Some(heads),
        shown_at: Some(made_at.to_owned()),
        attention_id: card.text_of("attentionId").map(str::to_owned),
        answer,
        stands: None,
    }
}

/// Settles the card, and keeps the answer for the coordinator to hear at its next turn.
fn settles(writing: &Writing<'_>, card: Card, came: Came, actor_id: &str) -> Result<(), ActError> {
    let Card {
        project_id,
        item_id,
        mut content,
        task_id,
        asked,
        ..
    } = card;
    // Answered meanwhile, by a client this one didn't wait for.
    let now: Option<String> = writing.read(|connection| {
        let now = "SELECT content FROM thread_items WHERE id = ?1";
        first(connection, now, [&item_id], |row| row.get(0)).map_err(ActError::from)
    })?;
    let now = now.and_then(|now| Content::read(ThreadItemKind::TaskAsk, &now));
    if now.is_none_or(|now| now.text_of("state") != Some("open")) {
        return Ok(());
    }
    let said = came.said.map_or(Json::Null, Json::from);
    content.set("state", came.state);
    content.set("said", said.clone());
    update_item(writing, &project_id, &item_id, &content)?;
    if let Some((at, title)) = came.line {
        let line = content!(Notice; "source" => "runtime", "severity" => "info", "title" => title);
        add_item(writing, &at, &line)?;
    }
    let revision = writing.read(|connection| {
        let task = "SELECT revision FROM tasks WHERE id = ?1";
        first(connection, task, [&task_id], |row| row.get(0)).map_err(ActError::from)
    })?;
    writing.record(&Fact {
        project_id: Some(&project_id),
        aggregate_type: AggregateType::Task,
        aggregate_id: &task_id,
        revision: revision.unwrap_or(1),
        kind: "task.ask_answered",
        payload: fields! { "move" => asked, "state" => came.state, "said" => said },
        actor_id,
        command_id: None,
    })?;
    Ok(())
}

impl Moves {
    /// The card, where it is still to be answered.
    async fn card(&self, item_id: &str) -> Result<Option<Card>, ReadError> {
        let id = item_id.to_owned();
        let read = self.read(move |connection| {
            let asks =
                "SELECT project_id, content, created_at FROM thread_items WHERE id = ?1 AND kind = 'task_ask'";
            let item: Option<(String, String, String)> = first(connection, asks, [&id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?;
            let Some((project_id, content, made_at)) = item else {
                return Ok(None);
            };
            let content =
                Content::read(ThreadItemKind::TaskAsk, &content).ok_or_else(|| unread(&id))?;
            // Answered already, a second press is the first.
            if content.text_of("state") != Some("open") {
                return Ok(None);
            }
            let of = |name: &str| content.text_of(name).map(str::to_owned);
            let task_id = of("taskId").ok_or_else(|| unread(&id))?;
            let asked = of("move").ok_or_else(|| unread(&id))?;
            let task = task_of(connection, &project_id, &task_id)?;
            Ok(Some(Card {
                project_id,
                item_id: id,
                content,
                made_at,
                task_id,
                asked,
                task,
            }))
        });
        read.await
    }

    /// Takes the person's answer to a card. One gone, or answered already, takes no other; pressed twice at once, the second
    /// waits for the first.
    pub async fn answer(&self, cause: Cause, item_id: &str, yes: bool) -> Result<(), NotMoved> {
        // All the move writes, wherever in the layers below, is the press's.
        let answering = cause.clone().over(self.answers_card(cause, item_id, yes));
        self.answering.with_lock(item_id, Box::pin(answering)).await
    }

    async fn answers_card(&self, cause: Cause, item_id: &str, yes: bool) -> Result<(), NotMoved> {
        let Some(card) = self.card(item_id).await? else {
            return Ok(());
        };
        let by = cause.actor_id.clone();
        let came = match card.task.as_ref().filter(|_| yes) {
            None => Came {
                state: "declined",
                said: None,
                line: None,
            },
            Some(task) => {
                let asked = TaskMove::from_word(&card.asked).ok_or_else(|| unread(item_id))?;
                let given = given(&card.content, &card.made_at);
                let moved = self.perform(task, asked, &by, given).await?;
                match moved {
                    Outcome::Done(said) => {
                        let here = asked.did_here();
                        let line = format!("You {here}, from the coordinator’s card.");
                        let at = At::of(&card.project_id, &task.thread_id);
                        Came {
                            state: "done",
                            said: Some(said),
                            line: Some((at, line)),
                        }
                    }
                    Outcome::Nothing(said) => Came {
                        state: "moot",
                        said: Some(said),
                        line: None,
                    },
                }
            }
        };
        let settled = (self.ledger).write(Some(cause), move |writing| {
            settles(writing, card, came, &by)
        });
        Ok(settled.await?)
    }
}
