//! A helper asked more, stopped or let go (`ask` and `stop`, packages/runtime/src/coordinator/helpers.ts).

use std::path::Path;

use althar_kit::js;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{fields, sql};
use althar_rt_place::worktrees::on_disk;
use althar_rt_sessions::briefs::news::ModelNames;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};

use super::starting::{change_words, writing_in};
use super::{
    AT_WORK_OR_WAITING, HELPER, Helper, Helpers, START_ANOTHER, StoppedBy, at_the_most, helper_of,
    working,
};

/// A helper as it is asked more: where it works, and how it stood before, to put back where the ask goes no further.
#[derive(Clone)]
struct Before {
    helper: Helper,
    folder_id: Option<String>,
    copy_path: Option<String>,
    asked_at: Option<String>,
    ended_at: Option<String>,
    unanswered: Option<String>,
    let_go: bool,
    /// The change it works on, as its lead is told of it, and whether its worktree is there.
    change: String,
    ready: bool,
}

/// The helper a lead names, one kept to be asked more before any other, the last started first.
fn named(
    connection: &Connection,
    device_id: &str,
    task_id: &str,
    named: &str,
) -> Result<Option<Before>, ReadError> {
    let which = format!(
        "SELECT {HELPER} WHERE task_id = ?1 AND (id = ?2 OR lower(name) = lower(?3))
          ORDER BY state = 'done' AND let_go_at IS NULL DESC, started_at DESC, rowid DESC LIMIT 1"
    );
    let asked = (task_id, named, js::trim(named));
    let Some(helper) = first(connection, &which, asked, helper_of)? else {
        return Ok(None);
    };
    let kept = "SELECT folder_id, copy_path, asked_at, ended_at, unanswered, let_go_at IS NOT NULL FROM helpers WHERE id = ?1";
    let kept = first(connection, kept, [&helper.id], |row| {
        Ok(Before {
            helper: helper.clone(),
            folder_id: row.get(0)?,
            copy_path: row.get(1)?,
            asked_at: row.get(2)?,
            ended_at: row.get(3)?,
            unanswered: row.get(4)?,
            let_go: row.get(5)?,
            change: String::new(),
            ready: false,
        })
    })?;
    let Some(kept) = kept else {
        return Ok(None);
    };
    // Where it worked: its copy, as it left it, or its change's worktree, the only one writing there until it reports.
    let folder = "SELECT name, (device_id = ?2 AND access = 'write' AND state = 'ready') AS ready FROM folders
        WHERE task_id = ?1 AND (?3 IS NULL OR id = ?3) ORDER BY ready DESC, created_at LIMIT 1";
    let folder = first(
        connection,
        folder,
        (task_id, device_id, &kept.folder_id),
        |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, bool>(1)?)),
    )?;
    let (name, ready) = folder.unwrap_or_default();
    Ok(Some(Before {
        change: change_words(name.as_deref()),
        ready,
        ..kept
    }))
}

/// Why a helper can't be asked more, in words for its lead; none where it can.
fn refused(
    connection: &Connection,
    task_id: &str,
    before: &Before,
) -> Result<Option<String>, ReadError> {
    let helper = &before.helper;
    let name = &helper.name;
    if helper.is_working() {
        return Ok(Some(format!(
            "Helper \"{name}\" is at work already: what it says comes to you as a new turn. Ask it more once it has."
        )));
    }
    if helper.state != "done" || before.let_go {
        let went = match helper.state.as_str() {
            "stopped" => "was stopped",
            "failed" => "couldn't go on",
            _ => "was let go",
        };
        return Ok(Some(format!(
            "Helper \"{name}\" {went}, so it can't be asked more: {START_ANOTHER}."
        )));
    }
    let at_work = working(connection, task_id)?;
    if at_work.len() >= AT_WORK_OR_WAITING {
        return Ok(Some(at_the_most(&at_work)));
    }
    Ok(None)
}

impl Helpers {
    /// Asks a helper that is done more: at work again from now, for an hour, where it worked before. Its agent carries on its
    /// own conversation where its session is still there; where it went, it starts again from its thread so far, and its lead
    /// is told so. Its answer comes back as its result did. What its lead is told, or why not.
    pub async fn ask(
        &self,
        task_id: &str,
        helper: &str,
        message: &str,
    ) -> Result<String, ActError> {
        let asking = Box::pin(self.asks(task_id, helper, js::trim(message)));
        self.0.asking.with_lock(task_id, asking).await
    }

    async fn asks(&self, task_id: &str, asked: &str, message: &str) -> Result<String, ActError> {
        if message.is_empty() {
            return Ok("Say what to ask it, whole: it remembers what it read and did, but nothing of your conversation.".to_owned());
        }
        if self.is_settled(task_id).await? {
            return Ok(format!(
                "This task has settled, and its helpers were let go with it: none can be asked more. Do it yourself, or {START_ANOTHER}."
            ));
        }
        let before = match self.askable(task_id, asked).await? {
            Ok(before) => before,
            Err(why) => return Ok(why),
        };
        let (helper, name) = (&before.helper, &before.helper.name);
        let names = ModelNames::read(&self.parts().limits).await?;
        let runs_on = names.of(&helper.agent_id, helper.model.as_deref());
        let place = match &before.copy_path {
            None => format!("on {}", before.change),
            Some(_) => format!("in its copy of {}", before.change),
        };
        if !self.at_work_again(&helper.id).await? {
            return Ok(format!(
                "Helper \"{name}\" was let go just now, so it can't be asked more: {START_ANOTHER}."
            ));
        }
        // Its agent carries on where its session is still there; where it went, it starts again, from its thread so far.
        let running = self.sessions().summary(&helper.thread_id);
        let kept = running.is_some_and(|running| !running.stopping);
        if !kept
            && !matches!(
                self.sessions().start_last(&helper.thread_id).await,
                Ok(true)
            )
        {
            self.as_before(&before).await;
            return Ok(format!(
                "Helper \"{name}\" couldn't be asked: its agent didn't start again. Ask it later, or {START_ANOTHER}."
            ));
        }
        // Said in both threads, then sent: where any of it fails, it is done again, as it was.
        if let Err(error) = Box::pin(self.puts(task_id, &before, message, (&place, &runs_on))).await
        {
            self.as_before(&before).await;
            return Err(error);
        }
        if let Err(error) = self.touch(task_id).await {
            tracing::warn!(%error, "Could not move the card of a task whose helper was asked more");
        }
        let meanwhile = match before.copy_path {
            None => ", don't write in that worktree meanwhile",
            Some(_) => "",
        };
        let next = format!(
            "Its answer comes to you as a new turn when it ends. Don't wait or poll for it{meanwhile}, and don't say what it will answer: carry on, or end your turn."
        );
        Ok(if kept {
            format!(
                "Asked \"{name}\" on {runs_on}, which goes on from what it read and did, {place}. {next}"
            )
        } else {
            format!(
                "Asked \"{name}\" on {runs_on}. Its agent had stopped since it ended, so it starts again {place}, reading its thread so far: what it said and ran, though not all it read. {next}"
            )
        })
    }

    /// The helper a lead names, where it can be asked more now; or why not.
    async fn askable(
        &self,
        task_id: &str,
        asked: &str,
    ) -> Result<Result<Before, String>, ActError> {
        let device_id = self.parts().instance.device_id.clone();
        let (task, name) = (task_id.to_owned(), asked.to_owned());
        let found = self.read(move |connection| {
            let Some(before) = named(connection, &device_id, &task, &name)? else {
                return Ok(Err(format!(
                    "This task has no helper \"{name}\": start_helper starts one."
                )));
            };
            Ok(match refused(connection, &task, &before)? {
                Some(why) => Err(why),
                None => Ok(before),
            })
        });
        let before = match found.await? {
            Ok(before) => before,
            Err(why) => return Ok(Err(why)),
        };
        let (name, change) = (&before.helper.name, &before.change);
        let there = match before.copy_path.clone() {
            None => before.ready,
            Some(copy) => on_disk(move || Path::new(&copy).exists())
                .await
                .unwrap_or(false),
        };
        if !there {
            let place = match before.copy_path {
                None => format!("The worktree of {change}, where helper \"{name}\" worked,"),
                Some(_) => format!("Helper \"{name}\"'s copy of {change}"),
            };
            return Ok(Err(format!(
                "{place} is gone, so it can't be asked more: {START_ANOTHER}."
            )));
        }
        let shared = before
            .folder_id
            .clone()
            .filter(|_| before.copy_path.is_none());
        if let Some(folder_id) = shared {
            let busy = self.read(move |connection| writing_in(connection, &folder_id));
            if let Some(busy) = busy.await? {
                return Ok(Err(format!(
                    "Helper \"{busy}\" works on {change} now, the only one writing there: ask \"{name}\" once it has reported."
                )));
            }
        }
        Ok(Ok(before))
    }

    /// At work again, from now: its hour starts again, its clock runs, and what it says from here is its answer. False where it
    /// was let go meanwhile.
    async fn at_work_again(&self, id: &str) -> Result<bool, ActError> {
        let helper = id.to_owned();
        let again = self.write(move |writing| {
            let at = writing.timestamp()?;
            let again = sql!(
                "UPDATE helpers SET state = 'working', asks = asks + 1, asked_at = ?2, ended_at = NULL, unanswered = NULL
                  WHERE id = ?1 AND state = 'done' AND let_go_at IS NULL"
            );
            Ok(writing.run(again, (&helper, &at))? > 0)
        });
        self.0.delivering.with_lock(id, again).await
    }

    /// As it was: done, to be asked again, where its ask goes no further.
    async fn as_before(&self, before: &Before) {
        let before = before.clone();
        let back = self.write(move |writing| {
            let back = sql!(
                "UPDATE helpers SET state = 'done', asks = ?2, asked_at = ?3, ended_at = ?4, unanswered = ?5
                  WHERE id = ?1 AND state = 'working'"
            );
            let Before {
                helper,
                asked_at,
                ended_at,
                unanswered,
                ..
            } = &before;
            writing.run(back, (&helper.id, helper.asks, asked_at, ended_at, unanswered))?;
            Ok(())
        });
        if let Err(error) = back.await {
            tracing::warn!(%error, "Could not put a helper that wasn't asked back as it was");
        }
    }

    /// What it is asked, in its lead's thread, in its own, and to its agent.
    async fn puts(
        &self,
        task_id: &str,
        before: &Before,
        message: &str,
        (place, runs_on): (&str, &str),
    ) -> Result<(), ActError> {
        let helper = &before.helper;
        let (project_id, thread_id) = (helper.project_id.as_str(), helper.thread_id.as_str());
        if let Some(lead) = self.lead_thread_of(task_id).await? {
            let said = content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => format!("Helper · {}, asked more, {place} ({runs_on}).", helper.name),
                "description" => Json::Null,
                // Its row of the work again, opening in place to all it did, this too.
                "step" => fields! {
                    "kind" => "helper",
                    "name" => helper.name.as_str(),
                    "branch" => format!("asked more, {place}, {runs_on}"),
                    "toward" => Json::Null,
                    "thread" => thread_id,
                },
            );
            self.say(project_id, &lead, said).await?;
        }
        // On its own thread, what it was asked: read with the rest of its work, and by an agent that starts it again.
        let line = message.split('\n').next().unwrap_or_default();
        let short = match js::length(line) > 120 {
            true => format!("{}…", js::trim_end(&js::slice_to(line, 120))),
            false => line.to_owned(),
        };
        let whole = (short != message).then(|| message.to_owned());
        let said = content!(Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => format!("The lead asked: {short}"),
            "description" => whole,
        );
        self.say(project_id, thread_id, said).await?;
        let works = match before.copy_path {
            None => format!(
                "You work in the worktree of {} again, which may have changed since you ended: you're the only one writing there until you end.",
                before.change
            ),
            Some(_) => "You work in your copy again, as you left it.".to_owned(),
        };
        let body = [
            "The lead asks you more, in its own words, not the person's:",
            message,
            &works,
            "When you are done, end your turn with your answer, short: that last message is what the lead reads, as a new turn.",
        ]
        .join("\n\n");
        let mut asks = self.message(thread_id, &body, None)?;
        asks.news = true;
        self.sessions().send(asks).await?;
        Ok(())
    }

    /// Stops one of the task's helpers, by its name or id, or lets one done go, with all it keeps: what its lead is told.
    pub async fn stop(
        &self,
        task_id: &str,
        asked: &str,
        by: StoppedBy,
    ) -> Result<String, ActError> {
        let (task, name) = (task_id.to_owned(), asked.to_owned());
        let helper = self.read(move |connection| {
            let helper = format!(
                "SELECT {HELPER} WHERE task_id = ?1 AND (state = 'working' OR state = 'done' AND let_go_at IS NULL)
                    AND (id = ?2 OR lower(name) = lower(?2))
                  ORDER BY state = 'working' DESC, started_at DESC LIMIT 1"
            );
            first(connection, &helper, (task, name), helper_of)
        });
        let Some(helper) = helper.await? else {
            return Ok(format!(
                "No helper \"{asked}\" is at work on this task, or kept to be asked more."
            ));
        };
        // Asked meanwhile, it is at work, and stopped as one is.
        let let_go = helper.state == "done" && self.let_go(&helper.id, &helper.thread_id).await?;
        if !let_go {
            self.ended(&helper.id, "stopped", None).await?;
            self.stops(&helper.thread_id).await;
        }
        let name = &helper.name;
        if by == StoppedBy::Person
            && let Some(lead) = self.lead_thread_of(task_id).await?
        {
            let said = content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => format!("You stopped helper “{name}”: what it had said stays on its thread."),
            );
            self.say(&helper.project_id, &lead, said).await?;
        }
        self.touch(task_id).await?;
        Ok(match let_go {
            true => format!(
                "Let \"{name}\" go: its agent and its copy are gone, and it can't be asked more. What it said stays on its thread."
            ),
            false => format!("Stopped \"{name}\". Nothing of it comes back."),
        })
    }
}
