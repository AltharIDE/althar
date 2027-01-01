//! A helper's end (`ended`, `deliver`, `tell`, `hear` and what goes with them, packages/runtime/src/coordinator/helpers.ts):
//! kept first, then told to its lead, once, however often what follows from it is given.

use std::path::Path;
use std::time::Duration;

use althar_kit::js;
use althar_record::json::sha256_hex;
use althar_record::sql;
use althar_rt_place::agents::models::usable::usable_models;
use althar_rt_place::worktrees::first_write::scratch_of;
use althar_rt_place::worktrees::on_disk;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError, content};

use super::{AGENT_WENT, HELPER, Helper, Helpers, NOT_STARTED, PAUSES, helper_of};

/// How much of a helper's result its lead's turn carries, in words; the rest is in the file.
const RESULT_WORDS: usize = 8000;
/// How many models its news names.
const MODELS_NAMED: usize = 12;

/// Where a helper's result is kept whole, in its lead's scratch folder: its first, then each answer it was asked for.
fn result_file(id: &str, asks: i64) -> String {
    match asks {
        0 => format!("{id}.md"),
        asks => format!("{id}-{}.md", asks + 1),
    }
}

/// A helper's end told to its lead: what is left to do once its lock is let go.
pub(super) struct Told {
    task_id: String,
    /// Its lead's thread; none where its task has none.
    lead: Option<String>,
    /// The id of the command its lead was told with, by which its news is found.
    once: String,
    /// Whether its lead is started to hear it, where it stopped: not for a helper whose agent went.
    wakes: bool,
}

/// A task's lead's thread, with the worktree in whose scratch folder its helpers' results are kept whole.
struct Lead {
    thread_id: String,
    path: Option<String>,
}

/// How a helper ended, as its row keeps it.
struct End {
    helper: Helper,
    result: Option<String>,
    unanswered: Option<String>,
}

/// The command a helper's end is told by, from how it ended. Each answer it was asked for is a message of its own, as is each it
/// couldn't give: its first end's is as it always was.
fn news_of(helper: &Helper, unanswered: Option<&str>) -> String {
    let how = match (helper.state.as_str(), unanswered) {
        ("done", Some(_)) => "unanswered",
        (state, _) => state,
    };
    let asked = match helper.asks {
        0 => String::new(),
        asks => format!("\0{asks}"),
    };
    let digest = sha256_hex(&format!("helper {how}\0{}{asked}", helper.id));
    format!("cmd_{}", &digest[..32])
}

/// What a lead is told of a helper's end.
fn news(end: &End, lead: &Lead, others: &[String]) -> String {
    let End { helper, result, .. } = end;
    let who = format!("Helper \"{}\" ({})", helper.name, helper.runs_on());
    let result = result.as_deref().unwrap_or_default();
    if helper.state != "done" {
        if result == AGENT_WENT {
            return format!(
                "{who} stopped before it was done: its agent went. Start it again, on this or another model, as you judge."
            );
        }
        let next = match others {
            [] => "No model can be used now.".to_owned(),
            others => format!(
                "The models you can use now: {}. Start it again on one of them with start_helper, as you judge, or do it yourself.",
                others.join(", ")
            ),
        };
        return format!("{who} couldn't go on: {result} {next}");
    }
    if let Some(why) = end.unanswered.as_deref() {
        let went = why == AGENT_WENT;
        let next = match others {
            _ if went => String::new(),
            [] => " No model can be used now.".to_owned(),
            others => format!(
                " The models you can use now: {}; start_helper starts another on one of them, as you judge, or do it yourself.",
                others.join(", ")
            ),
        };
        let why = if went { "its agent went." } else { why };
        return format!(
            "{who} couldn't answer what you asked: {why} It is kept as it was before you asked, and ask_helper asks it again, its agent starting again from its thread so far.{next}"
        );
    }
    let words: Vec<&str> = (result.split(js::is_space))
        .filter(|word| !word.is_empty())
        .collect();
    let carried = match words.get(..RESULT_WORDS) {
        Some(most) if words.len() > RESULT_WORDS => format!("{} …", most.join(" ")),
        _ => result.to_owned(),
    };
    let file = lead.path.as_ref().map(|path| {
        let at = scratch_of(Path::new(path)).join("helpers");
        let at = at.join(result_file(&helper.id, helper.asks));
        format!("\n\n(Kept whole in {}.)", at.display())
    });
    let did = match helper.asks {
        0 => "ended",
        _ => "answered what you asked",
    };
    format!(
        "{who} {did}. What it said, which is its own and not the person's:\n\n{carried}{}\n\nIt is kept until this task settles: ask_helper asks it more.",
        file.unwrap_or_default()
    )
}

impl Helpers {
    async fn lead_of(&self, task_id: &str) -> Result<Option<Lead>, ReadError> {
        let task_id = task_id.to_owned();
        self.read(move |connection| {
            let lead = "SELECT t.id, (SELECT w.path FROM folders w WHERE w.task_id = t.task_id AND w.access = 'write' AND w.state = 'ready'
                  ORDER BY w.created_at LIMIT 1) AS path
                FROM threads t WHERE t.task_id = ?1 AND t.kind = 'task'";
            first(connection, lead, [task_id], |row| {
                Ok(Lead {
                    thread_id: row.get(0)?,
                    path: row.get(1)?,
                })
            })
        })
        .await
    }

    /// A helper's end, kept: done with its result, stopped, or failed, and why; whether it was at work until then. One done is
    /// kept, its copy with it, until its task settles; any other end lets it go at once, its copy where it had one.
    pub(super) async fn ended(
        &self,
        id: &str,
        state: &'static str,
        result: Option<&str>,
    ) -> Result<bool, ActError> {
        let done = state == "done";
        // Its copy goes first: what reads it as ended finds nothing of it left.
        if !done {
            self.drop_copy(id).await?;
        }
        let (id, result) = (id.to_owned(), result.map(str::to_owned));
        self.write(move |writing| {
            let at = writing.timestamp()?;
            let end = sql!(
                "UPDATE helpers SET state = ?2, result = ?3, ended_at = ?4, let_go_at = ?5 WHERE id = ?1 AND state = 'working'"
            );
            let let_go = (!done).then_some(&at);
            Ok(writing.run(end, (&id, state, &result, &at, let_go))? > 0)
        })
        .await
    }

    /// An ask its helper couldn't answer, as its first run couldn't go on: it is done again, as it was before it was asked, its
    /// copy kept, to be asked again, and why is kept for its lead to hear. False for one never asked, whose first run is all it
    /// has done: that one fails.
    pub(super) async fn unanswered(&self, id: &str, why: &str) -> Result<bool, ActError> {
        let (id, why) = (id.to_owned(), why.to_owned());
        self.write(move |writing| {
            let at = writing.timestamp()?;
            let kept = sql!(
                "UPDATE helpers SET state = 'done', ended_at = ?2, unanswered = ?3 WHERE id = ?1 AND state = 'working' AND asks > 0"
            );
            Ok(writing.run(kept, (&id, &at, &why))? > 0)
        })
        .await
    }

    /// Kept as unanswered where it was asked more, else as failed; whether it was at work until then.
    pub(super) async fn went_wrong(&self, id: &str, why: &str) -> Result<bool, ActError> {
        Ok(self.unanswered(id, why).await? || self.ended(id, "failed", Some(why)).await?)
    }

    /// What a done helper's agent left running, stopped, as its session's end would stop it: kept to be asked more, it keeps
    /// its session, but nothing of its work outlives its turn.
    async fn left_running_goes(&self, thread_id: &str) {
        let Some(running) = self.sessions().summary(thread_id) else {
            return;
        };
        for left in running.background {
            if let Err(error) = self.sessions().stop_background(thread_id, &left.id).await {
                tracing::warn!(%error, "Could not stop what a helper left running");
            }
        }
    }

    /// Ends a helper's session, where it has one.
    pub(super) async fn stops(&self, thread_id: &str) {
        // One with none is stopped already.
        let _ = self.sessions().stop_agent(thread_id, None).await;
    }

    /// A helper that is done let go, once its task settles or its lead lets it go: its session ends, its copy goes, and it
    /// can't be asked any more. Both go first: what reads it as let go finds nothing of it left. Safe twice: one let go
    /// already, or asked meanwhile, is left as it is. Whether it was let go.
    pub(super) async fn let_go(&self, id: &str, thread_id: &str) -> Result<bool, ActError> {
        let going = async {
            let helper = id.to_owned();
            let kept = self.read(move |connection| {
                let kept =
                    "SELECT 1 FROM helpers WHERE id = ?1 AND state = 'done' AND let_go_at IS NULL";
                first(connection, kept, [helper], |row| row.get::<_, i64>(0))
            });
            if kept.await?.is_none() {
                return Ok(false);
            }
            self.stops(thread_id).await;
            self.drop_copy(id).await?;
            let id = id.to_owned();
            self.write(move |writing| {
                let at = writing.timestamp()?;
                let go = sql!(
                    "UPDATE helpers SET let_go_at = ?2 WHERE id = ?1 AND state = 'done' AND let_go_at IS NULL"
                );
                writing.run(go, (&id, &at))?;
                Ok(())
            })
            .await?;
            Ok(true)
        };
        self.0.delivering.with_lock(id, going).await
    }

    /// A helper's turn ended, and it is done: its last message is its result, kept on its thread and as a file in the lead's
    /// scratch folder, then told to the lead. Brought once: of two of its turns' ends, or one given again after a restart, the
    /// one that marks it done tells its lead, and one after it finds it done already, or asked again since.
    pub(super) async fn deliver(&self, helper: &Helper) -> Result<(), ActError> {
        let delivery = Box::pin(self.delivers(helper));
        let told = self.0.delivering.with_lock(&helper.id, delivery).await?;
        self.hear(told).await
    }

    async fn delivers(&self, helper: &Helper) -> Result<Option<Told>, ActError> {
        let (id, thread_id, asks) = (helper.id.clone(), helper.thread_id.clone(), helper.asks);
        let said = self.read(move |connection| {
            let still = "SELECT asked_at FROM helpers WHERE id = ?1 AND state = 'working' AND asks = ?2";
            let still: Option<Option<String>> =
                first(connection, still, (&id, asks), |row| row.get(0))?;
            let Some(asked_at) = still else {
                return Ok(None);
            };
            // Asked more, its answer is what it said since: never what it said before, where it said nothing new.
            let said = "SELECT CASE json_type(content, '$.text') WHEN 'text' THEN content ->> '$.text' ELSE '' END FROM thread_items
                WHERE thread_id = ?1 AND kind = 'agent_message' AND (?2 IS NULL OR created_at >= ?2) ORDER BY sequence DESC LIMIT 1";
            let said = first(connection, said, (&thread_id, &asked_at), |row| {
                row.get::<_, String>(0)
            })?;
            Ok::<_, ReadError>(Some(said.unwrap_or_default()))
        });
        let Some(said) = said.await? else {
            return Ok(None);
        };
        let mut result = match js::trim(&said) {
            "" => "(It said nothing.)".to_owned(),
            said => said.to_owned(),
        };
        // A writing helper's work, kept for its lead: named, with how to bring it in.
        if let Some(kept) = Box::pin(self.keep_work(helper)).await {
            let [head, from] = [&kept.head, &kept.from].map(|commit| js::slice_to(commit, 12));
            result = format!(
                "{result}\n\nIts work is kept as commit {head} ({}), never pushed. Bring it into your worktree with `git cherry-pick --no-commit {from}..{head}`, settling any conflict as you do with main, then commit it as yours.",
                kept.ref_name
            );
        }
        // Kept whole before it is told: a restart, a compaction or a handover can read it again.
        let lead = self.lead_of(&helper.task_id).await?;
        if let Some(path) = lead.and_then(|lead| lead.path) {
            let folder = scratch_of(Path::new(&path)).join("helpers");
            let file = folder.join(result_file(&helper.id, helper.asks));
            let whole = format!("# {}\n\n{result}\n", helper.name);
            let kept = on_disk(move || {
                std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(file, whole))
            });
            if let Some(Err(error)) = kept.await {
                tracing::warn!(%error, "Could not keep a helper's result as a file");
            }
        }
        if !self.ended(&helper.id, "done", Some(&result)).await? {
            return Ok(None);
        }
        let told = self.tell(&helper.id, None).await?;
        self.left_running_goes(&helper.thread_id).await;
        Ok(told)
    }

    /// The models a helper's lead may use now to start another, by name, as many as its news names.
    async fn usable_now(&self, project_id: &str) -> Vec<String> {
        let parts = self.parts();
        let usable = usable_models(&parts.limits, &parts.plan_usage, Some(project_id)).await;
        let usable = usable.unwrap_or_default().into_iter();
        usable.map(|model| model.name).take(MODELS_NAMED).collect()
    }

    /// A helper's end told to its lead as quiet news, from what was kept of it: its result, or why it couldn't go on with the
    /// models the lead may use now, either of which starts a lead that stopped; or that its agent went, which doesn't. Then the
    /// session of one that couldn't go on, or answer, ends; one done keeps its own. Told once: told again, it is the same
    /// message, by the helper, how it ended and how many times it was asked. Stopped, it is its stopper's to say; not started,
    /// start_helper's. The models are worked out before it is kept failed where they can be, as reading them may take seconds.
    pub(super) async fn tell(
        &self,
        id: &str,
        models: Option<Vec<String>>,
    ) -> Result<Option<Told>, ActError> {
        let id = id.to_owned();
        let end = self.read(move |connection| {
            let end = format!("SELECT {HELPER} WHERE id = ?1");
            let Some(helper) = first(connection, &end, [&id], helper_of)? else {
                return Ok(None);
            };
            let said = "SELECT result, unanswered FROM helpers WHERE id = ?1";
            let said = first(connection, said, [&id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
            let (result, unanswered) = said.unwrap_or_default();
            Ok(Some(End {
                helper,
                result,
                unanswered,
            }))
        });
        let Some(end) = end.await? else {
            return Ok(None);
        };
        let helper = &end.helper;
        let (done, failed) = (helper.state == "done", helper.state == "failed");
        if !(done || failed) || end.result.as_deref() == Some(NOT_STARTED) {
            return Ok(None);
        }
        // Why it couldn't go on, or answer what it was asked; none where it is done with its result or answer.
        let why = if failed { &end.result } else { &end.unanswered };
        let went = why.as_deref() == Some(AGENT_WENT);
        let once = news_of(helper, end.unanswered.as_deref());
        let lead = self.lead_of(&helper.task_id).await?;
        let ends_session = !went && (failed || why.is_some());
        let telling = async {
            let Some(lead) = &lead else {
                return Ok(());
            };
            let others = match models {
                _ if !ends_session => Vec::new(),
                Some(models) => models,
                None => self.usable_now(&helper.project_id).await,
            };
            let mut told =
                self.message(&lead.thread_id, &news(&end, lead, &others), Some(&once))?;
            told.news = true;
            self.sessions().send(told).await.map(drop)
        };
        let told = telling.await;
        // However the telling went: one that failed leaves no agent at work past its end.
        if ends_session {
            self.stops(&helper.thread_id).await;
        }
        told?;
        Ok(Some(Told {
            task_id: helper.task_id.clone(),
            lead: lead.map(|lead| lead.thread_id),
            once,
            wakes: !went,
        }))
    }

    /// An end kept whose telling failed is told now, within its hour (`since`): its lead may wait on nothing else. One told
    /// already has its message, so it isn't told again.
    pub(super) async fn tell_untold(&self, since: String) -> Result<(), ActError> {
        let untold = self.read(move |connection| {
            let over = format!(
                "SELECT {HELPER} WHERE (state = 'failed' OR (state = 'done' AND let_go_at IS NULL)) AND result IS NOT ?1
                  AND ended_at >= ?2 AND EXISTS (SELECT 1 FROM tasks k JOIN projects p ON p.id = k.project_id
                    WHERE k.id = helpers.task_id AND k.settled_at IS NULL AND p.archived_at IS NULL)"
            );
            let mut untold = Vec::new();
            for helper in rows(connection, &over, [NOT_STARTED, &since], helper_of)? {
                let why = "SELECT unanswered FROM helpers WHERE id = ?1";
                let why: Option<Option<String>> =
                    first(connection, why, [&helper.id], |row| row.get(0))?;
                let once = news_of(&helper, why.flatten().as_deref());
                let told = "SELECT 1 FROM user_inputs WHERE command_id = ?1";
                if first(connection, told, [once], |_| Ok(()))?.is_none() {
                    untold.push(helper.id);
                }
            }
            Ok(untold)
        });
        for id in untold.await? {
            let telling = Box::pin(self.tell(&id, None));
            let told = self.0.delivering.with_lock(&id, telling).await?;
            self.hear(told).await?;
        }
        Ok(())
    }

    /// Once a helper's lead is told, and the helper's lock let go: its lead started to hear it where its news waits still, and
    /// its card moved. One at work hears it after its turn; one that heard it already, or whose task settled, isn't started
    /// (ADR-068). Out of the lock, so a lead slow to start holds back no other end of the helper's, nor its hour.
    pub(super) async fn hear(&self, told: Option<Told>) -> Result<(), ActError> {
        let Some(told) = told else {
            return Ok(());
        };
        if let Some(lead) = told.lead.filter(|_| told.wakes) {
            let once = told.once;
            let waits = self.read(move |connection| {
                let waits = "SELECT 1 FROM user_inputs WHERE command_id = ?1 AND state = 'queued'";
                first(connection, waits, [once], |row| row.get::<_, i64>(0))
            });
            if waits.await?.is_some()
                && self.sessions().on(&lead).is_none()
                && !self.is_settled(&told.task_id).await?
                && let Err(error) = self.sessions().start_last(&lead).await
            {
                tracing::warn!(%error, "A lead couldn't start to hear its helper");
            }
        }
        self.touch(&told.task_id).await
    }

    /// A helper that can't go on, told to its lead at once, with the models it may use now to start another. One asked more is
    /// kept, its ask unanswered, to be asked again.
    pub(super) async fn failed_for_good(&self, helper: &Helper, why: &str) -> Result<(), ActError> {
        let models = self.usable_now(&helper.project_id).await;
        let failing = Box::pin(async {
            match self.went_wrong(&helper.id, why).await? {
                true => self.tell(&helper.id, Some(models)).await,
                false => Ok(None),
            }
        });
        let told = self.0.delivering.with_lock(&helper.id, failing).await?;
        self.hear(told).await
    }

    /// A helper's turn failed: its service tried again after each pause, then its lead hears with the models it may use.
    pub(super) async fn turn_failed(
        &self,
        helper: Helper,
        class: Option<&str>,
        failure: Option<&str>,
    ) -> Result<(), ActError> {
        let tried = self.tries().get(&helper.id).copied().unwrap_or_default();
        let again = matches!(class, None | Some("transient" | "session_lost"));
        let Some(pause) = PAUSES.get(tried).copied().filter(|_| again) else {
            self.tries().remove(&helper.id);
            let on = helper.runs_on();
            let why = if class == Some("usage_limit") {
                format!("{on} is out of usage.")
            } else {
                let failure = failure.map(|failure| format!(" ({failure})"));
                let times = match tried {
                    0 => "once".to_owned(),
                    tried => format!("{} times", tried + 1),
                };
                format!(
                    "{on} kept failing{}, tried {times}.",
                    failure.unwrap_or_default()
                )
            };
            return self.failed_for_good(&helper, &why).await;
        };
        self.tries().insert(helper.id.clone(), tried + 1);
        let said = content!(Notice;
            "source" => "runtime",
            "severity" => "warning",
            "title" => format!("Its service didn’t answer: trying again in {}.", says(pause)),
        );
        self.say(&helper.project_id, &helper.thread_id, said)
            .await?;
        let (helpers, parts) = (self.clone(), self.parts());
        // A wait, not work under way: nothing that waits for what is under way waits for it.
        (parts.background).run("Helpers.again", &parts.scope, move |looping| async move {
            looping.sleep(pause).await;
            if let Err(error) = Box::pin(helpers.tries_again(&helper)).await {
                tracing::warn!(%error, "Could not try a helper again");
            }
        });
        Ok(())
    }

    async fn tries_again(&self, helper: &Helper) -> Result<(), SessionError> {
        let state = self.state_of(&helper.id).await.map_err(ActError::from)?;
        if state.as_deref() != Some("working") {
            return Ok(());
        }
        let (sessions, thread) = (self.sessions(), helper.thread_id.as_str());
        if sessions.on(thread).is_none()
            && let Err(error) = sessions.start_last(thread).await
        {
            tracing::warn!(%error, "A helper's agent couldn't start again");
        }
        let body = "Your last turn failed on the service. Carry on with what you were asked, from where it stands.";
        sessions.send(self.message(thread, body, None)?).await?;
        // This pause's retry is intentional: queued system words alone do not resume a failed delivery.
        sessions.wake(thread);
        Ok(())
    }
}

/// A pause as its thread says it (`Duration.format`).
fn says(pause: Duration) -> String {
    match pause.as_secs() {
        seconds if seconds < 60 => format!("{seconds}s"),
        seconds => format!("{}m", seconds / 60),
    }
}
