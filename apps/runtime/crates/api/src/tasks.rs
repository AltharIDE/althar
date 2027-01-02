//! What the person says of a task, of the `tasks` area (packages/runtime/src/api/tasks.ts): its name, that they have it
//! open, that it waits for later, and how they settled a card.

use althar_kit::js;
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_coordinator::helpers::StoppedBy;
use althar_rt_place::connections::IssueRead;
use althar_rt_place::projects::tasks::NewTask;
use althar_rt_place::projects::waits;
use althar_rt_place::worktrees::local::{MoveConsent, Moved, To};
use althar_rt_read::tasks as listed;
use althar_rt_sessions::turns::thread_moves::MovedLead;
use althar_rt_store::{ActError, Lane};
use althar_rt_workflow::changes::Changes;
use althar_rt_workflow::changes::lead_stopped::{Stopped, StoppedOf};
use althar_rt_workflow::course::Done;
use althar_rt_workflow::failed::Failed;
use althar_rt_workflow::runs::checkouts;
use althar_rt_workflow::runs::record::Planned;
use althar_rt_workflow::runs::task_places::{Place, TaskPlaced, WORKSPACE};
use althar_rt_workflow::runs::toward::Toward;
use althar_rt_workflow::tasks;
use althar_wire::generated::{
    AbandonTaskPayload, CreateTaskPayload, DropMovePayload, KeepTaskForLaterPayload,
    MarkTaskDonePayload, MoveOutcome, MoveOutcomeAsks, MoveOutcomeAsksSeen, MoveOutcomeMoved,
    MoveOutcomeWaits, MoveTaskPayload, MoveTaskToPayload, PlaceOutcome, PlaceOutcomePlaced,
    PlaceOutcomeSame, PlaceOutcomeWaits, RenameTaskPayload, ReopenTaskPayload, ResumeTaskPayload,
    SeeTaskPayload, SettledWithOnePressPayload, ShelveTaskPayload, StopHelperPayload,
    StopTaskPayload, StopWaitingPayload, TaskPlace, TaskSummary, WorkTowardPayload, WorksIn,
};
use althar_wire::server::Answered;
use futures_util::stream::{self, StreamExt as _, TryStreamExt as _};

use crate::commanded::{Commanded, act};
use crate::commands::cause;
use crate::errors::{act_failed, change_failed, read_failed};

/// How many of the issues a task is made from are read at once.
const READING: usize = 4;

/// The issues a task is made from, each once, in the order given: the first by itself, then the others.
pub(crate) fn issues_of(issue: Option<&str>, issues: Option<&[String]>) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    let named = issue.into_iter().map(str::to_owned);
    for one in named.chain(issues.unwrap_or_default().iter().cloned()) {
        let one = js::trim(&one);
        let again = |other: &String| other.to_lowercase() == one.to_lowercase();
        if !one.is_empty() && !all.iter().any(again) {
            all.push(one.to_owned());
        }
    }
    all
}

/// The issues a task is made from, each read before it is made, so one no tracker has makes no task.
pub(crate) async fn read_issues(
    changes: &Changes,
    project_id: &str,
    issues: &[String],
) -> Result<Vec<IssueRead>, Failed> {
    let reading: Vec<_> = (issues.iter())
        .map(|one| changes.read_issue(project_id, one))
        .collect();
    Ok(stream::iter(reading)
        .buffered(READING)
        .try_collect()
        .await?)
}

/// Ties a task just made to the issues it is from.
pub(crate) async fn tie_issues(
    changes: &Changes,
    of: (&str, &str),
    issues: Vec<IssueRead>,
) -> Result<(), ActError> {
    for one in issues {
        changes.attach_issue(of, one).await?;
    }
    Ok(())
}

/// What the person asked for, as a task they made says it: what they wrote, the title among it but where it is its issue's.
pub(crate) fn words_of(
    title: &str,
    description: Option<&str>,
    issue: Option<&String>,
) -> Option<String> {
    let title = if issue.is_some() { "" } else { title };
    let words = [title, description.unwrap_or_default()];
    let words: Vec<&str> = (words.into_iter())
        .filter(|part| !js::trim(part).is_empty())
        .collect();
    (!words.is_empty()).then(|| words.join("\n\n"))
}

/// `CreateTask`.
pub async fn create_task(asked: Commanded<CreateTaskPayload>) -> Answered<TaskSummary> {
    let services = asked.services.clone();
    let given = &asked.payload;
    let failed = act_failed("CreateTask");
    let issues = issues_of(given.issue.as_deref(), given.issues.as_deref());
    let read = read_issues(&services.changes, &given.project_id, &issues).await;
    let read = read.map_err(change_failed("CreateTask"))?;
    let (title, description) = (given.title.as_str(), given.description.as_deref());
    let payload = fields! {
        "projectId" => given.project_id.as_str(),
        "title" => title,
        "description" if description,
        "issue" if issues.first().map(String::as_str),
    };
    let envelope = asked.envelope("task.create", payload);
    let task = NewTask {
        description: given.description.clone(),
        repositories: given.repositories.clone().unwrap_or_default(),
        request: words_of(title, description, issues.first()),
        issue_key: read.first().map(|one| one.issue.key.clone()),
        ..NewTask::called(envelope, &given.project_id, title)
    };
    let cause = cause(&asked.caller.identity, &asked.command_id);
    let made = services
        .tasks
        .create(Some(&cause), task)
        .await
        .map_err(failed)?;
    let of = (given.project_id.as_str(), made.task_id.as_str());
    let tied = tie_issues(&services.changes, of, read).await;
    tied.map_err(act_failed("CreateTask"))?;
    let read = services
        .queries
        .read(Lane::Interactive, move |connection, reading| {
            listed::task(connection, reading, &made.task_id)
        });
    read.await.map_err(read_failed("CreateTask"))
}

/// `StopTask`.
pub async fn stop_task(asked: Commanded<StopTaskPayload>) -> Answered<()> {
    let task_id = asked.payload.task_id.as_str();
    let said = asked.envelope("task.stop", fields! { "taskId" => task_id });
    let stopped = (asked.services.checkouts.course()).stop(said, task_id);
    stopped.await.map_err(act_failed("StopTask"))?;
    let changes = &asked.services.changes;
    (changes.lead_stopped(StoppedOf::Task(task_id), Stopped::Stopped)).await;
    Ok(())
}

/// `ResumeTask`, with the agent the person picked, else its last lead.
pub async fn resume_task(asked: Commanded<ResumeTaskPayload>) -> Answered<()> {
    let given = &asked.payload;
    let agent_id = given.agent_id.as_deref();
    let payload = fields! {
        "taskId" => given.task_id.as_str(),
        "agentId" if agent_id,
    };
    let said = asked.envelope("task.resume", payload);
    let lead = agent_id.map(|agent_id| Planned {
        agent_id: agent_id.to_owned(),
        model: given.model.clone().flatten(),
        effort: given.effort.clone().flatten(),
    });
    let resumed = Box::pin((asked.services.runs).resume(said, given.task_id.as_str(), lead));
    resumed.await.map_err(act_failed("ResumeTask"))
}

/// `AbandonTask`.
pub async fn abandon_task(asked: Commanded<AbandonTaskPayload>) -> Answered<()> {
    let task_id = asked.payload.task_id.as_str();
    let said = asked.envelope("task.abandon", fields! { "taskId" => task_id });
    let checkouts = &asked.services.checkouts;
    let abandoned = checkouts.course().abandon(said, task_id).await;
    abandoned.map_err(act_failed("AbandonTask"))?;
    checkouts.moved();
    Ok(())
}

/// `StopHelper`: the person's stop of a helper its lead started.
pub async fn stop_helper(asked: Commanded<StopHelperPayload>) -> Answered<()> {
    let given = &asked.payload;
    let helpers = &asked.services.helpers;
    let stopped = Box::pin(helpers.stop(&given.task_id, &given.helper, StoppedBy::Person)).await;
    // What it says is its lead's to read: the person sees it gone.
    stopped.map(drop).map_err(act_failed("StopHelper"))
}

/// `MarkTaskDone`. An aside settles as it stands, as its pill's × says.
pub async fn mark_task_done(asked: Commanded<MarkTaskDonePayload>) -> Answered<()> {
    let task_id = asked.payload.task_id.as_str();
    let said = asked.envelope("task.mark_done", fields! { "taskId" => task_id });
    // One that hasn't begun, waiting for its checkout, is held rather than cleared or settled.
    let held = (asked.services.plans).hold_aside(task_id, &said.actor_id);
    if held.await.map_err(act_failed("MarkTaskDone"))? {
        return Ok(());
    }
    let checkouts = &asked.services.checkouts;
    let marked = checkouts.course().mark_done(said, task_id, Done::Clears);
    let marked = marked.await;
    if marked.map_err(act_failed("MarkTaskDone"))? {
        checkouts.moved();
    }
    Ok(())
}

/// `ReopenTask`.
pub async fn reopen_task(asked: Commanded<ReopenTaskPayload>) -> Answered<()> {
    let task_id = asked.payload.task_id.as_str();
    let said = asked.envelope("task.reopen", fields! { "taskId" => task_id });
    let reopened = (asked.services.checkouts.course()).reopen(said, task_id);
    reopened.await.map_err(act_failed("ReopenTask"))
}

/// `ShelveTask`.
pub async fn shelve_task(asked: Commanded<ShelveTaskPayload>) -> Answered<()> {
    let task_id = asked.payload.task_id.as_str();
    let on_scratch = asked.payload.shelf.is_some();
    let shelf = on_scratch.then_some("scratch");
    let payload = fields! { "taskId" => task_id, "shelf" => shelf.map_or(Json::Null, Json::from) };
    let said = asked.envelope("task.shelve", payload);
    let shelved = (asked.services.checkouts.course()).shelve(said, task_id, on_scratch);
    shelved.await.map_err(act_failed("ShelveTask"))
}

fn outcome(moved: Moved) -> MoveOutcome {
    match moved {
        Moved::Moved => MoveOutcome::Moved(MoveOutcomeMoved {
            kind: Default::default(),
            extra: Default::default(),
        }),
        Moved::Waits(why) => MoveOutcome::Waits(MoveOutcomeWaits {
            kind: Default::default(),
            why,
            extra: Default::default(),
        }),
        Moved::Asks { ask, seen } => MoveOutcome::Asks(MoveOutcomeAsks {
            kind: Default::default(),
            ask: *ask,
            seen: MoveOutcomeAsksSeen {
                branch: seen.branch,
                head: seen.head,
                extra: Default::default(),
            },
            extra: Default::default(),
        }),
    }
}

/// `MoveTask`: between its worktree and the person's own checkout, on their word.
pub async fn move_task(asked: Commanded<MoveTaskPayload>) -> Answered<MoveOutcome> {
    let given = &asked.payload;
    let to = match given.to {
        WorksIn::Checkout => To::Checkout,
        WorksIn::Worktree => To::Worktree,
    };
    let consent = (given.consent.as_ref()).map(|consent| MoveConsent {
        branch: consent.branch.clone(),
        head: consent.head.clone(),
    });
    let cause = cause(&asked.caller.identity, &asked.command_id);
    let moving = checkouts::Asked {
        task_id: &given.task_id,
        to,
        change: given.change.as_ref().and_then(Option::as_deref),
        consent: consent.as_ref(),
    };
    let moved = asked.services.checkouts.move_task(&cause, moving).await;
    moved.map(outcome).map_err(act_failed("MoveTask"))
}

/// `MoveTaskTo`: between the workspace and a worker, or between workers.
pub async fn move_task_to(asked: Commanded<MoveTaskToPayload>) -> Answered<PlaceOutcome> {
    let given = &asked.payload;
    let place = Place {
        task_id: given.task_id.clone(),
        to: match &given.to {
            TaskPlace::Text(_) => WORKSPACE.to_owned(),
            TaskPlace::Text2(worker) => worker.to_string(),
        },
        lead: given.lead.as_ref().map(|lead| MovedLead {
            model: lead.model.clone(),
            effort: lead.effort.clone(),
        }),
        from_last_turn: given.from_last_turn == Some(true),
    };
    let by = &asked.caller.identity.actor_id;
    let placed = Box::pin(asked.services.runs.place(place, by)).await;
    Ok(match placed.map_err(act_failed("MoveTaskTo"))? {
        TaskPlaced::Placed(said) => PlaceOutcome::Placed(PlaceOutcomePlaced {
            said,
            ..Default::default()
        }),
        TaskPlaced::Waits(why) => PlaceOutcome::Waits(PlaceOutcomeWaits {
            why,
            ..Default::default()
        }),
        TaskPlaced::Same => PlaceOutcome::Same(PlaceOutcomeSame::default()),
    })
}

/// `WorkToward`: its change pointed at another branch, or back at its repository's default: what it says of it, in words.
pub async fn work_toward(asked: Commanded<WorkTowardPayload>) -> Answered<Vec<String>> {
    let (services, given) = (&asked.services, &asked.payload);
    let pointing = services.runs.work_toward(Toward {
        task_id: &given.task_id,
        toward: given.toward.as_deref(),
        change: None,
        by_lead: false,
        actor_id: &services.queries.reading.instance.person_id,
    });
    pointing.await.map_err(change_failed("WorkToward"))
}

/// `DropMove`.
pub async fn drop_move(asked: Commanded<DropMovePayload>) -> Answered<()> {
    let dropped = asked.services.checkouts.drop_move(&asked.payload.task_id);
    dropped.await.map_err(act_failed("DropMove"))
}

/// `RenameTask`: its open pull requests take the title after, apart, and its thread hears of one that wouldn't.
pub async fn rename_task(asked: Commanded<RenameTaskPayload>) -> Answered<()> {
    let (services, task_id) = (asked.services.clone(), asked.payload.task_id.clone());
    let renamed = act(asked, |writing, asked| {
        let given = &asked.payload;
        let payload = fields! {
            "taskId" => given.task_id.as_str(),
            "title" => given.title.as_str(),
        };
        let envelope = asked.envelope("task.rename", payload);
        tasks::rename(writing, &envelope, &given.task_id, &given.title)
    });
    if renamed.await? {
        services.changes.follow_title_later(&task_id);
    }
    Ok(())
}

/// `SeeTask`.
pub async fn see_task(asked: Commanded<SeeTaskPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        tasks::see(writing, &asked.payload.task_id)
    })
    .await
}

/// `StopWaiting`: a task no longer waits for another to merge before its plan starts.
pub async fn stop_waiting(asked: Commanded<StopWaitingPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        let by = &asked.caller.identity.actor_id;
        waits::stop_waiting(writing, &given.task_id, &given.on, by).map(drop)
    })
    .await
}

/// `KeepTaskForLater`.
pub async fn keep_task_for_later(asked: Commanded<KeepTaskForLaterPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let task_id = asked.payload.task_id.as_str();
        let envelope = asked.envelope("task.keep", fields! { "taskId" => task_id });
        tasks::keep(writing, &envelope, task_id).map(drop)
    })
    .await
}

/// `SettledWithOnePress`.
pub async fn settled_with_one_press(asked: Commanded<SettledWithOnePressPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        tasks::pressed(
            writing,
            given.task_id.as_deref(),
            given.attention_id.as_deref(),
            given.action.as_str(),
        )
    })
    .await
}
