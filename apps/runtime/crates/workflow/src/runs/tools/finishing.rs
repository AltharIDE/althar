//! The lead says its step is done (`finish_step`, `finishStep`, packages/runtime/src/workflow/runs/runTools.ts), or gives a
//! turn's summary where no step waits. A description it gives reaches the task's pull requests open already, which opened with
//! an earlier one; what became of each is said after.

use std::path::{Path, PathBuf};

use althar_domain::{NodeAttemptState, kinds};
use althar_kit::js::trim;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields};
use althar_rt_place::code_hosts::descriptions::description_ask;
use althar_rt_place::code_hosts::said_words::files_line;
use althar_rt_place::worktrees::first_write::unbranched;
use althar_rt_read::thread::gallery::{Edit, gallery, keep};
use althar_rt_store::artifacts::handed::Place;
use althar_rt_store::device::this_device;
use althar_rt_store::evidence::handing::{
    Captures, Read, Refusal, built_ask, capture_of, captured, captures_named, evidence_files,
    given_in, keep_evidence, read_evidence, unverified_of, views_handed,
};
use althar_rt_store::evidence::{handed_as, handed_pictures};
use althar_rt_store::items::{At, Content, Links, add_linked};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::redact::redact_credentials;
use althar_rt_store::{ActError, ReadError, content};
use althar_tools::access::Access;
use futures_util::future::BoxFuture;

use super::descriptions::{Described, described_in};
use super::settling::{Settled, settled_in, settles};
use super::{Tools, not_kept, refuses};
use crate::changes::Anew;
use crate::course::shelves::asks_to_be_task;
use crate::runs::quiet::{Why, back_where_it_was, round_of};
use crate::runs::record::{Run, current_run};
use crate::runs::reviewing::Reviewing;
use crate::runs::service::Runs;
use crate::runs::steps::Now;
use crate::runs::worktrees::{Tree, worktrees_of};

/// How many files not committed it is told by name.
const FILES_SHOWN: usize = 8;

pub(super) const DROPPED: &str = "That step was stopped, so Althar keeps nothing of this report.";

const NO_STEP: &str = "No step is waiting on you, so Althar keeps no summary now.";

/// The report, as the lead gave it.
struct Finished {
    summary: String,
    built: Option<String>,
    title: Option<String>,
    descriptions: Described,
    /// Its pictures read now, and kept once the step is taken.
    evidence: Vec<Read>,
    /// When settling a review: what became of each finding.
    findings: Vec<Settled>,
    unverified: Option<Vec<String>>,
    kept_views: Option<Vec<String>>,
    edit: Edit,
    /// The collection's revision its edit is of.
    expected: Option<f64>,
    /// The person only asked something, and what it committed came with answering.
    answers: bool,
    /// The model its turn ran on, kept with its report, so its round keeps its name after a switch (DEV-154).
    model: Option<String>,
}

/// A task as its lead finishes: its worktrees, and what its report made of it.
struct Finishing {
    access: Access,
    task_id: String,
    item_id: String,
    worktrees: Vec<Tree>,
    /// The branches made for it just now.
    branched: Vec<String>,
    /// It has no branch: its lead changed nothing in the repository.
    plain: bool,
    finished: Finished,
}

/// What the task's record has of it as its lead finishes.
struct Known {
    model: Option<String>,
    worktrees: Vec<Tree>,
    /// Its step waits on something outside.
    watches: bool,
}

fn known(
    connection: &Connection,
    device_id: &str,
    (task_id, session_id): (&str, &str),
) -> Result<Known, ReadError> {
    let watches = "SELECT a.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
        JOIN runs r ON r.id = e.run_id WHERE r.task_id = ?1 AND r.state = 'running'
          AND a.state = 'held' AND a.hold_reason = 'external' LIMIT 1";
    let model = "SELECT model FROM provider_sessions WHERE id = ?1";
    let model: Option<Option<String>> = first(connection, model, [session_id], |row| row.get(0))?;
    Ok(Known {
        model: model.flatten(),
        worktrees: worktrees_of(connection, device_id, task_id)?,
        watches: first(connection, watches, [task_id], |_| Ok(()))?.is_some(),
    })
}

/// A list of texts as given; none where it gave none.
fn texts(given: Option<&Json>) -> Option<Vec<String>> {
    let Some(Json::List(given)) = given else {
        return None;
    };
    let texts = given.iter().filter_map(|one| match one {
        Json::Text(text) => Some(text.clone()),
        _ => None,
    });
    Some(texts.collect())
}

/// What it says, trimmed; none where that is nothing.
fn said(given: &Json, name: &str) -> Option<String> {
    let said = trim(given.text_of(name)?);
    (!said.is_empty()).then(|| said.to_owned())
}

fn edit_in(given: Option<&Json>) -> Edit {
    let Some(given) = given else {
        return Edit::default();
    };
    Edit {
        replaces: given.text_of("mode") == Some("replace"),
        remove: texts(given.get("remove")),
        invalidate: texts(given.get("invalidate")),
    }
}

/// What a report shows of its work, kept: its evidence, what it couldn't show, and what it does to the task's collection.
struct Shows {
    evidence: Option<Json>,
    unverified: Option<Json>,
    kept_views: Option<Json>,
    gallery: Json,
}

fn all(texts: &[String]) -> Json {
    Json::List(texts.iter().cloned().map(Json::Text).collect())
}

impl Finished {
    /// The report as the record names it.
    fn reported(&self, step: &str) -> Json {
        fields! { "step" => step, "summary" => self.summary.as_str() }
    }

    /// The report as its thread keeps it: a step's, with its round, or a turn's.
    fn result(&self, step: &str, round: Option<i64>, shows: Shows) -> Content {
        let described = (self.descriptions.iter())
            .map(|(slug, text)| (slug.clone(), Json::Text(text.clone())))
            .collect::<Vec<_>>();
        content!(StepResult;
            "step" => step,
            "round" if round,
            "summary" => self.summary.as_str(),
            "built" if self.built.as_deref(),
            "title" if self.title.as_deref(),
            "descriptions" if (!described.is_empty()).then_some(Json::Fields(described)),
            "model" if self.model.as_deref(),
            "evidence" if shows.evidence,
            "unverified" if shows.unverified,
            "keptViews" if shows.kept_views,
            "gallery" => shows.gallery,
        )
    }
}

/// Refuses an edit of the collection that isn't of it as it stands, and keeps the collection as it was read.
fn is_of_the_collection(
    writing: &Writing<'_>,
    thread_id: &str,
    edit: &Edit,
    expected: Option<f64>,
) -> Result<(), ActError> {
    match keep(writing, thread_id)?.problem(edit, expected) {
        None => Ok(()),
        Some(problem) => Err(refuses(problem)),
    }
}

/// Whether its step waits on the person's answer still, which starts it again. One that asked only to be made a task, and is
/// one, has its answer: its report withdraws the call.
fn waits_on_the_person(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let open = "SELECT q.payload, k.state = 'open' AND k.shelf IS NOT 'scratch' FROM attention_requests q
        JOIN tasks k ON k.id = q.task_id WHERE q.task_id = ?1 AND q.kind = 'stuck' AND q.state = 'open'";
    let open: Vec<(String, bool)> = rows(connection, open, [task_id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    let waits = |payload: &str| {
        Json::parse(payload).is_ok_and(|call| call.text_of("why") == Some("waiting_on_person"))
    };
    let answered = |(payload, a_task): &(String, bool)| *a_task && asks_to_be_task(payload);
    Ok(open.iter().any(|(payload, _)| waits(payload)) && !open.iter().any(answered))
}

/// The step a report ends, with how its task ends.
struct Step {
    run: Run,
    now: Now,
    /// Where the task was before a round, which goes back there where it made nothing new.
    back: Option<crate::runs::quiet::Back>,
    /// Only a round answers: what it committed opens no pull request, so it needs no description (ADR-034).
    answered: bool,
}

/// What the task's worktrees held as its lead was told to settle.
fn before_settling(now: &Now) -> String {
    let input = Json::parse(&now.input).ok();
    let before = input.as_ref().and_then(|input| input.text_of("before"));
    before.unwrap_or_default().to_owned()
}

impl Tools {
    /// It answers only once what it built has gone up, so a client that gave up waiting says it again: told what the first was,
    /// once that ended its step, with nothing kept twice.
    pub(super) async fn finish_step(self, access: Access, given: Json) -> Result<String, ActError> {
        let turn = access.turn.as_ref().and_then(|turn| turn.id.as_deref());
        let Some(turn) = turn else {
            return self.finishes(access, given, &mut false).await;
        };
        let report = format!("{turn} {}", given.text());
        let mine = self.reported.of(&access.thread_id, report);
        let mut answer = mine.lock().await;
        if let Some(answer) = answer.as_ref() {
            return Ok(answer.clone());
        }
        let mut took = false;
        let said = Box::pin(self.finishes(access, given, &mut took)).await;
        if took {
            let told = said.as_deref().unwrap_or("Althar has your summary.");
            *answer = Some(told.to_owned());
        }
        said
    }

    /// What `finish_step` does with a report it wasn't given before; `took`, once its step ended with it.
    async fn finishes(
        &self,
        access: Access,
        given: Json,
        took: &mut bool,
    ) -> Result<String, ActError> {
        let Some(task_id) = access.task_id.clone() else {
            return Err(refuses(NO_STEP));
        };
        let device_id = self.runs.instance.device_id.clone();
        let of = (task_id.clone(), access.session_id.clone());
        let known = self.read(move |connection| known(connection, &device_id, (&of.0, &of.1)));
        let known = known.await?;
        if known.watches {
            return Err(refuses(
                "Your step is waiting on an external condition. End your turn; do not finish it before the wait resolves.",
            ));
        }
        // On a worker, what the lead did is there: it comes here first, as whether there is anything to review, what changed and what
        // it built are read from the workspace's copy. Where it can't, the step goes on, and the lead hears why.
        if let Some(refused) = self.runs.work_back.from_worker(&task_id, None).await? {
            return Err(refuses(format!(
                "Your step isn't finished: {} Call finish_step again once that's fixed.",
                redact_credentials(&refused.words)
            )));
        }
        let worktrees = known.worktrees;
        let evidence = self
            .evidence_in(&access.thread_id, &given, &worktrees)
            .await?;
        // A quick task whose lead changed the repository has its work on a branch of its own from here, before anything below
        // reads it; what it hands as evidence now isn't work. One that changed nothing has no branch still, and has built
        // nothing to say.
        let handed: Vec<(PathBuf, String)> = (evidence_files(&evidence).into_iter())
            .map(|(worktree, file)| (worktree.into(), file))
            .collect();
        let branched = self.runs.changes.branches_now(&task_id, &handed).await?;
        let (task, device) = (task_id.clone(), self.runs.instance.device_id.clone());
        let plain = self
            .read(move |connection| unbranched(connection, &device, &task))
            .await?;
        let item_id = (self.write(|writing| Ok(writing.id::<kinds::ThreadItem>()?))).await?;
        // What it gave before Althar sent the step back, and what it gives now.
        let now = described_in(&worktrees, given.get("descriptions"))?;
        let expected = match given.get("expected_gallery_revision") {
            Some(Json::Number(revision)) => Some(*revision),
            _ => None,
        };
        let finished = Finished {
            summary: given.text_of("summary").unwrap_or_default().to_owned(),
            built: said(&given, "built"),
            title: said(&given, "title"),
            descriptions: self.before.and(&access.thread_id, now),
            evidence,
            findings: settled_in(given.get("findings")),
            unverified: unverified_of(given.get("unverified")),
            // Each once, as what it couldn't show; nothing where it named none.
            kept_views: unverified_of(given.get("kept_views")).filter(|views| !views.is_empty()),
            edit: edit_in(given.get("gallery")),
            expected,
            answers: given.get("answered") == Some(&Json::Bool(true)),
            model: known.model,
        };
        let task = task_id.clone();
        let run = self
            .read(move |connection| current_run(connection, &task))
            .await?;
        let its = Finishing {
            access,
            task_id,
            item_id,
            worktrees,
            branched,
            plain,
            finished,
        };
        let (said, anew) = match run {
            None => self.turn_reported(its).await?,
            Some(run) => self.step_reported(its, run, took).await?,
        };
        // What became of its descriptions on the task's open pull requests.
        Ok(std::iter::once(said)
            .chain(anew)
            .collect::<Vec<_>>()
            .join(" "))
    }

    /// What it shows of its work, read: a screenshot of the computer by its id, the rest from its worktrees.
    async fn evidence_in(
        &self,
        thread_id: &str,
        given: &Json,
        worktrees: &[Tree],
    ) -> Result<Vec<Read>, ActError> {
        let given = given_in(given.get("evidence"));
        let (named, thread) = (captures_named(&given), thread_id.to_owned());
        let found = self.read(move |connection| {
            let found = named.into_iter().map(|name| {
                let capture = capture_of(connection, &thread, &name)?;
                Ok::<_, ReadError>((name, capture))
            });
            found.collect::<Result<Vec<_>, _>>()
        });
        let found = found.await?;
        let artifacts = self.keeper.artifacts.clone();
        let paths: Vec<String> = worktrees.iter().map(|one| one.path.clone()).collect();
        let reading = tokio::task::spawn_blocking(move || {
            let captures = found.into_iter().map(|(name, capture)| {
                let kept =
                    capture.and_then(|(digest, kind)| Some((artifacts.read(&digest)?, kind)));
                (name, captured(kept))
            });
            let captures: Captures = captures.collect();
            read_evidence(given, &paths, &captures)
        });
        let broke = |_| Err(Refusal("Althar couldn’t read that evidence.".to_owned()));
        reading.await.unwrap_or_else(broke).map_err(not_kept)
    }

    /// Refuses what a report does to the task's collection that it can't, by its pictures and by the collection as it is now:
    /// looked at before any picture is kept, so one refused leaves none.
    async fn can_show(&self, its: &Finishing) -> Result<(), ActError> {
        let finished = &its.finished;
        let (thread, edit) = (its.access.thread_id.clone(), finished.edit.clone());
        let expected = finished.expected;
        let looks =
            self.read(move |connection| Ok(gallery(connection, &thread)?.problem(&edit, expected)));
        let problem = match looks.await? {
            None => finished.edit.clashes(&views_handed(&finished.evidence)),
            problem => problem,
        };
        problem.map_or(Ok(()), |problem| Err(refuses(problem)))
    }

    /// Keeps what it shows, for its report.
    async fn shows(&self, its: &mut Finishing) -> Shows {
        let place = Place {
            project_id: its.access.project_id.clone(),
            item_id: its.item_id.clone(),
            folders: Vec::new(),
        };
        let read = std::mem::take(&mut its.finished.evidence);
        let kept = keep_evidence(&self.keeper, &place, read).await;
        let finished = &its.finished;
        // A list given is kept even empty: what an earlier step couldn't show, this one may have.
        Shows {
            evidence: (!kept.is_empty()).then_some(Json::List(kept)),
            unverified: finished.unverified.as_deref().map(all),
            kept_views: finished.kept_views.as_deref().map(all),
            gallery: finished.edit.kept(),
        }
    }

    /// Sets the descriptions given on the task's open pull requests, once its report is taken: what came of each, in lines.
    async fn describes(&self, task_id: &str, finished: &Finished) -> Vec<String> {
        if finished.descriptions.is_empty() {
            return Vec::new();
        }
        let anew = Anew {
            given: &finished.descriptions,
            built: finished.built.as_deref(),
        };
        Box::pin(self.runs.changes.redescribe(task_id, anew)).await
    }

    /// After its plan, a lead's turn is a turn, not a round (a task is a conversation plus parts): a summary it gives is kept,
    /// its evidence and descriptions with it, and opens nothing. What it committed waits for the person's Ship, which reviews
    /// it. A task started without a plan has no steps: the summary is still what the person reads, and what it built, its end.
    async fn turn_reported(&self, mut its: Finishing) -> Result<(String, Vec<String>), ActError> {
        let (task, thread) = (its.task_id.clone(), its.access.thread_id.clone());
        let session = its.access.session_id.clone();
        let read = self.read(move |connection| {
            let planned = "SELECT 1 FROM runs WHERE task_id = ?1 LIMIT 1";
            let planned = first(connection, planned, [&task], |_| Ok(()))?.is_some();
            // After its plan, only the task's lead gives it a summary in a turn: a session of another thread's, or one handed
            // over, keeps none.
            let own = "SELECT 1 FROM provider_sessions WHERE id = ?1 AND thread_id = ?2 AND state != 'superseded'";
            let own = first(connection, own, [&session, &thread], |_| Ok(()))?.is_some();
            Ok((planned, own))
        });
        let (planned, own) = read.await?;
        if planned && !own {
            return Err(refuses(NO_STEP));
        }
        // Where it changed the work since the last run left it, what the task built is said again, so the pull request and
        // Outputs are never older than its work.
        let changes = &self.runs.changes;
        let made = planned && changes.made_since_rest(&its.task_id).await?;
        if (!planned || made) && its.finished.built.is_none() && !its.plain {
            return Err(refuses(built_ask(false)));
        }
        self.can_show(&its).await?;
        let expected = its.finished.expected;
        let shows = self.shows(&mut its).await;
        let content = its.finished.result("implement", None, shows);
        let at = At::of(&its.access.project_id, &its.access.thread_id);
        let (edit, item_id) = (its.finished.edit.clone(), its.item_id.clone());
        let add = self.write(move |writing| {
            is_of_the_collection(writing, &at.thread_id, &edit, expected)?;
            let links = Links {
                id: Some(item_id),
                ..Links::default()
            };
            add_linked(writing, &at, &content, links)?;
            Ok(())
        });
        add.await?;
        let anew = self.describes(&its.task_id, &its.finished).await;
        let said = match planned && self.runs.changes.holds(&its.task_id).await? {
            false => "Althar has your summary.",
            true => {
                "Althar has your summary. What you committed waits on the branch for the person’s Ship, which reviews it and then pushes it."
            }
        };
        Ok((its.reply(said), anew))
    }

    /// Its run's step under way ends with its report, and the run goes on.
    async fn step_reported(
        &self,
        mut its: Finishing,
        run: Run,
        took: &mut bool,
    ) -> Result<(String, Vec<String>), ActError> {
        let of = run.clone();
        let read = self.read(move |connection| {
            let now = of.running(connection, &["implement", "settle"])?;
            Ok((now, waits_on_the_person(connection, &of.task)?))
        });
        let (Some(now), waits) = read.await? else {
            return Err(refuses(NO_STEP));
        };
        if waits {
            return Err(refuses(
                "You are waiting on the person’s answer: end your turn. Their answer starts you again; don’t call finish_step until the work is done.",
            ));
        }
        let settling = now.key == "settle";
        let changes = &self.runs.changes;
        // A round of work that made nothing new ends with its summary, and the task is back where it was.
        let round = (run.plan.is_none() && !settling)
            .then(|| round_of(&now.input))
            .flatten();
        let quiet = match &round {
            Some((_, start)) => !changes.made_since(&run.task, start).await?,
            None => false,
        };
        let step = Step {
            answered: round.is_some() && its.finished.answers,
            back: round.map(|(back, _)| back),
            run,
            now,
        };
        // Whether settling changed the work: then what the task built is said again, so its end is never older than its work.
        let changed = match settling {
            true => Some(changes.digest_all(&step.run.task).await? != before_settling(&step.now)),
            false => None,
        };
        if its.finished.built.is_none() && !quiet && !its.plain && changed != Some(false) {
            return Err(refuses(built_ask(settling)));
        }
        self.can_end(&its, &step, quiet).await?;
        // Nothing on its branch to read: no review runs, and the task goes on to its ending as it is.
        let nothing = !quiet && !settling && changes.nothing_built(&step.run.task).await;
        // Stopped while all this was looked at, or doing to the collection what it can't, nothing it shows is kept.
        if !self.still_keeps(&its, &step).await? {
            return Err(refuses(DROPPED));
        }
        self.can_show(&its).await?;
        let shows = self.shows(&mut its).await;
        let Some(settled) = self.step_ends(&its, &step, quiet, shows).await? else {
            return Err(refuses(DROPPED));
        };
        *took = true;
        self.before.forget(&its.access.thread_id);
        let anew = self.describes(&its.task_id, &its.finished).await;
        if quiet {
            self.runs.back(&step.run, settled).await?;
            let place = if its.plain {
                "in the repository"
            } else {
                "on the branch"
            };
            let said = format!(
                "Althar has your summary. Nothing {place} changed this round, so the task is back where it was."
            );
            return Ok((said, anew));
        }
        let round = changed.map_or(0, |_| step.now.iteration + 1);
        let goes_on = self.goes_on(&its, &step, (changed, nothing));
        let said = match goes_on.await {
            Ok(said) => said,
            Err(error) => {
                let asked = self.runs.asks_where_none(&step.run, (round, 0), error);
                asked.await?;
                "Althar has your summary. What follows it couldn’t start, so the person decides what comes next."
                    .to_owned()
            }
        };
        Ok((said, anew))
    }

    /// Where a run goes from its lead's report, in the record by now: what the lead is told of it.
    fn goes_on<'a>(
        &'a self,
        its: &'a Finishing,
        step: &'a Step,
        (changed, nothing): (Option<bool>, bool),
    ) -> BoxFuture<'a, Result<String, ActError>> {
        Box::pin(async move {
            if let Some(changed) = changed {
                let summary = &its.finished.summary;
                let on = (&step.run, &step.now);
                let goes_on = self.goes_on_from_settling(on, summary, changed);
                return Ok(goes_on.await?.to_owned());
            }
            if nothing {
                Runs(self.runs.clone()).conclude(&step.run).await?;
                let said = "Althar has your summary. Nothing was built, so there is nothing to review; the task is ready for the person.";
                return Ok(its.reply(said));
            }
            let review = self.runs.reviews(&step.run, 0, Reviewing::default());
            let said = match review.await? {
                None => "Althar has your summary. The task is ready for the person.",
                Some(_) => "Althar has your summary. A review starts now; wait for its findings.",
            };
            Ok(its.reply(said))
        })
    }

    /// Refuses a step whose task ends on its host with files its lead left uncommitted, or a pull request it hasn't described.
    async fn can_end(&self, its: &Finishing, step: &Step, quiet: bool) -> Result<(), ActError> {
        let (run, changes) = (&step.run, &self.runs.changes);
        let ending = run.steps()?;
        let end = match ending.end {
            Some(end) => Some(end),
            None if ending.here => None,
            None => changes.end_for((&run.project, &run.task), false).await?,
        };
        let Some(end) = end.filter(|end| end != "here") else {
            return Ok(());
        };
        // Althar pushes commits only: what isn't committed is the lead's to commit or clear away first.
        let left = self.uncommitted(its).await?;
        if !left.is_empty() {
            return Err(refuses(format!(
                "These aren't committed: {}. Althar pushes commits only, so commit what belongs to the task, delete the rest (scratch files, logs), and call finish_step again.",
                files_line(&left, FILES_SHOWN)
            )));
        }
        if !matches!(end.as_str(), "draft" | "ready") || quiet || step.answered {
            return Ok(());
        }
        // A pull request the task opens is described by the lead, for its reviewer. A round's work after its task's pull
        // request merged or closed goes in a new one, described from what came since.
        let after = match step.back {
            Some(_) => changes.unshipped(&run.task).await.unwrap_or_default(),
            None => Vec::new(),
        };
        let (thread, given) = (&its.access.thread_id, &its.finished.descriptions);
        let undescribed = (self.undescribed(thread, &its.worktrees, given, &after)).await?;
        if undescribed.is_empty() {
            return Ok(());
        }
        self.before.keep(thread, given.clone());
        let several = its.worktrees.len() > 1;
        Err(refuses(description_ask(&undescribed, several)))
    }

    /// The files its worktrees hold uncommitted, in a task of several repositories each by the repository it is in. A picture
    /// handed as evidence, now or at an earlier step, needn't be committed.
    async fn uncommitted(&self, its: &Finishing) -> Result<Vec<String>, ActError> {
        let task = its.task_id.clone();
        let before = self
            .read(move |connection| handed_pictures(connection, &task))
            .await?;
        let now = evidence_files(&its.finished.evidence);
        let mut left = Vec::new();
        for worktree in &its.worktrees {
            let path = Path::new(&worktree.path);
            let files = self.runs.changes.git().uncommitted_files(path).await?;
            let handed = |file: &String| {
                let mut now = now.iter();
                handed_as(&before, path, file)
                    || now.any(|(of, picture)| *of == worktree.path && picture == file)
            };
            let files = files.into_iter().filter(|file| !handed(file));
            left.extend(files.map(|file| match its.worktrees.len() {
                1 => file,
                _ => format!("{}/{file}", worktree.name),
            }));
        }
        Ok(left)
    }

    /// Whether the step waits for its report still: one that doesn't has it said in the record.
    async fn still_keeps(&self, its: &Finishing, step: &Step) -> Result<bool, ActError> {
        let (run, now) = (step.run.clone(), step.now.clone());
        let report = its.finished.reported(&now.key);
        let system = self.runs.instance.system_id.clone();
        self.write(move |writing| run.keeps(writing, &system, &now.attempt.id, report))
            .await
    }

    /// Takes the report, where its step still waits for it: stopped and resumed meanwhile, it is dropped. Whether its task
    /// settled again with it.
    async fn step_ends(
        &self,
        its: &Finishing,
        step: &Step,
        quiet: bool,
        shows: Shows,
    ) -> Result<Option<bool>, ActError> {
        let (run, now) = (step.run.clone(), step.now.clone());
        let (finished, system) = (&its.finished, self.runs.instance.system_id.clone());
        let report = finished.reported(&now.key);
        let output = fields! {
            "summary" => finished.summary.as_str(),
            "answered" if step.answered.then_some(true),
        };
        let content = finished.result(&now.key, Some(now.iteration), shows);
        let (edit, expected, item_id) = (
            finished.edit.clone(),
            finished.expected,
            its.item_id.clone(),
        );
        let (thread, findings) = (its.access.thread_id.clone(), finished.findings.clone());
        let back = step.back.clone().filter(|_| quiet);
        let ending = self.write(move |writing| {
            if !run.keeps(writing, &system, &now.attempt.id, report)? {
                return Ok(None);
            }
            is_of_the_collection(writing, &thread, &edit, expected)?;
            let done = (NodeAttemptState::Succeeded, output);
            run.ended(writing, &system, &now.attempt, done)?;
            let links = Links {
                id: Some(item_id),
                ..Links::default()
            };
            add_linked(writing, &run.at(), &content, links)?;
            // What became of each finding, as the lead says: the input to the next round, and to what reviews learn.
            if now.key == "settle" {
                settles(writing, (&run, &system), &now.attempt.id, &findings)?;
            }
            // A step that needed the person and reported after all no longer does.
            run.unstuck(writing, &system)?;
            let settled = match back {
                Some(back) => back_where_it_was(writing, (&run, &system), (back, Why::NothingNew))?,
                None => false,
            };
            Ok(Some(settled))
        });
        ending.await
    }
}

impl Finishing {
    /// What the lead is told, with the branch its work is on where one was made just now.
    fn reply(&self, said: &str) -> String {
        if self.branched.is_empty() {
            return said.to_owned();
        }
        format!(
            "{said} You changed the repository, so Althar put the task's work on a branch of its own, {}, which stays on {}: commit there.",
            self.branched.join(", "),
            this_device()
        )
    }
}
