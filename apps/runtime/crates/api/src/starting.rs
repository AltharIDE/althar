//! A task the person starts themselves (`StartTask`, packages/runtime/src/api/plans.ts): made, planned as any other, and
//! started at once.

use std::time::Duration;

use althar_kit::errors::PlacementRefusedWhy;
use althar_kit::js;
use althar_record::fields;
use althar_rt_place::code_hosts::recorded_remotes::RemotesOf;
use althar_rt_place::projects::tasks::{NewTask, Shelf};
use althar_rt_read::placement::{Asked as Placing, Refusal, started_on};
use althar_rt_read::tasks as listed;
use althar_rt_read::thread::end_of;
use althar_rt_read::workers::available;
use althar_rt_store::reads::first;
use althar_rt_store::{Lane, ReadError};
use althar_rt_workflow::plans::{On, Proposal, lead_in};
use althar_wire::generated::{StartTaskPayload, TaskSummary};
use althar_wire::server::Answered;

use crate::commanded::Commanded;
use crate::errors::{act_failed, change_failed, read_failed};
use crate::plans::{steps_of, worker_of};
use crate::tasks::{issues_of, read_issues, tie_issues, words_of};

const TAG: &str = "StartTask";

async fn answer(asked: &Commanded<StartTaskPayload>, task_id: String) -> Answered<TaskSummary> {
    let read = (asked.services.queries).read(Lane::Interactive, move |connection, reading| {
        listed::task(connection, reading, &task_id)
    });
    read.await.map_err(read_failed(TAG))
}

/// An artifact's own chat open already (ADR-104, "Talking to an artifact"): it has one, which asking again opens.
async fn chat_open(
    asked: &Commanded<StartTaskPayload>,
    canvas_id: &str,
) -> Result<Option<String>, ReadError> {
    let (project, canvas) = (asked.payload.project_id.clone(), canvas_id.to_owned());
    let read = (asked.services.queries).read(Lane::Interactive, move |connection, _| {
        first(
            connection,
            "SELECT id FROM tasks WHERE artifact_chat = 1 AND artifact_canvas_id = ?1
                AND project_id = ?2 AND state IN ('open', 'draft')
              ORDER BY created_at DESC LIMIT 1",
            [&canvas, &project],
            |row| row.get(0),
        )
    });
    read.await
}

/// How many repositories the worker a task is started on takes of it: refused where it can't take it, as a plan placed there is.
async fn placed_on(
    asked: &Commanded<StartTaskPayload>,
    worker: &str,
    aside: bool,
) -> Answered<i64> {
    let given = &asked.payload;
    if aside {
        let refused = Refusal::of(PlacementRefusedWhy::Aside).refused();
        return Err(act_failed(TAG)(refused));
    }
    let project = given.project_id.clone();
    let there = (asked.services.queries).read(Lane::Interactive, move |connection, reading| {
        available(connection, reading, &project)
    });
    let there = there.await.map_err(read_failed(TAG))?;
    let steps = steps_of(&given.steps);
    let most = started_on(&there, lead_in(&steps), Placing::of(worker));
    most.map_err(|refusal| act_failed(TAG)(refusal.refused()))
}

/// `StartTask`.
pub async fn start_task(asked: Commanded<StartTaskPayload>) -> Answered<TaskSummary> {
    let given = &asked.payload;
    let failed = || act_failed(TAG);
    let services = &asked.services;
    let issues = issues_of(given.issue.as_deref(), given.issues.as_deref());
    let read = read_issues(&services.changes, &given.project_id, &issues).await;
    let read = read.map_err(change_failed(TAG))?;
    let aside = given.chat == Some(true);
    let artifact = given.artifact.as_ref().filter(|_| aside);
    if let Some(canvas_id) = artifact.and_then(|artifact| artifact.canvas_id.as_deref()) {
        let open = chat_open(&asked, canvas_id).await;
        if let Some(open) = open.map_err(read_failed(TAG))? {
            return answer(&asked, open).await;
        }
    }
    let worker = given.worker_id.as_ref().map(worker_of);
    let worker_most = match worker {
        Some(worker) => Some(placed_on(&asked, worker, aside).await?),
        None => None,
    };
    let (title, description) = (given.title.as_str(), given.description.as_deref());
    let payload = fields! {
        "projectId" => given.project_id.as_str(),
        "title" => title,
        "description" if description,
        "issue" if issues.first().map(String::as_str),
        "workerId" if worker,
    };
    // An aside is made on Scratch, beside the coordinator's conversation, never on the board even for a moment. Its words are
    // the person's, whole, where it was started with them; started with +, they come as its first message.
    let (request, shelf) = if aside {
        let shelf = match artifact {
            Some(artifact) => Shelf::Artifact(artifact.canvas_id.clone()),
            None => Shelf::Scratch,
        };
        let request = description.filter(|words| !js::trim(words).is_empty());
        (request.map(str::to_owned), shelf)
    } else {
        (words_of(title, description, issues.first()), Shelf::Board)
    };
    let task = NewTask {
        description: given.description.clone(),
        draft: true,
        repositories: given.repositories.clone().unwrap_or_default(),
        task_id: given.task_id.clone(),
        plain: aside,
        shelf,
        request,
        issue_key: read.first().map(|one| one.issue.key.clone()),
        worker_most,
        ..NewTask::called(
            asked.envelope("task.create", payload),
            &given.project_id,
            title,
        )
    };
    let made = services.tasks.create(Some(&asked.cause()), task).await;
    let task_id = made.map_err(failed())?.task_id;
    let of = (given.project_id.as_str(), task_id.as_str());
    tie_issues(&services.changes, of, read)
        .await
        .map_err(failed())?;
    // A task you start yourself is planned like any other, and starts at once; its card shows in the coordinator's thread. An
    // aside, as a chat the coordinator starts: nothing of it goes outside the project when it is done; it has its pill rather
    // than a card, and the coordinator hears nothing of it.
    let project_end = if aside {
        None
    } else {
        let (project, task) = (given.project_id.clone(), task_id.clone());
        let its = RemotesOf::Project(project.clone());
        services.changes.look_at_remotes(its);
        let end = (services.queries).read_cards(Lane::Interactive, move |connection, reading| {
            end_of(connection, reading, (&project, &task))
        });
        end.await.map_err(read_failed(TAG))?
    };
    let asked_end = (given.end.as_ref())
        .map(|end| end.as_ref().map(|end| end.as_str().to_owned()))
        .filter(|_| !aside);
    let by = &asked.caller.identity.actor_id;
    let plan = Proposal {
        project_id: given.project_id.clone(),
        task_id: task_id.clone(),
        steps: steps_of(&given.steps),
        actor_id: by.clone(),
        starts_in: Some(Duration::ZERO),
        held: worker.is_some(),
        // The form sends the ending it shows: another than the project's is the person's choice.
        end_chosen: asked_end.as_ref().is_some_and(|end| *end != project_end),
        end: asked_end.unwrap_or(project_end),
        here: aside,
        aside,
        ..Proposal::default()
    };
    let plan_id = services
        .plans
        .propose_to_start(plan)
        .await
        .map_err(failed())?;
    let on = worker.map_or(On::AsPlaced, On::Worker);
    let started = services.plans.start(&plan_id, by, on).await;
    started.map_err(failed())?;
    answer(&asked, task_id).await
}
