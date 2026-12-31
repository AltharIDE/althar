//! What a project's own screens ask of it, of the `projects`, `tasks`, `settings`, `automations`, `canvases`, `search` and
//! `devices` areas (packages/runtime/src/api): each one read, answered as it stands.

use althar_rt_read::{automations, canvases, devices, project, search, tasks};
use althar_wire::generated::{
    ArtifactDrawing, AutomationSnapshot, AutomationsSnapshot, CanvasDetail, CanvasSummary,
    CanvasText, ClientPage, FoundTasks, GetAutomationPayload, GetAutomationsPayload,
    GetCanvasPayload, GetInstructionsPayload, GetPinsPayload, GetProjectNotesPayload,
    GetProjectPulsePayload, GetProjectTrackerPayload, Instructions, ListArtifactsDrawingPayload,
    ListCanvasesPayload, ListClientDevicesPayload, ListTasksPayload, ProjectNote, ProjectPulse,
    ProjectTracker, ReadCanvasTextPayload, SearchTasksPayload, TaskList,
};
use althar_wire::server::Answered;

use crate::errors::read_failed;
use crate::{Asked, lane, read};

/// `ListTasks`.
pub async fn list_tasks(asked: Asked<ListTasksPayload>) -> Answered<TaskList> {
    read("ListTasks", asked, |connection, reading, payload| {
        tasks::tasks(connection, reading, &payload.project_id)
    })
    .await
}

/// `GetPins`: this workspace's person's own.
pub async fn get_pins(asked: Asked<GetPinsPayload>) -> Answered<Vec<String>> {
    let actor = asked.1.identity.actor_id.clone();
    read("GetPins", asked, move |connection, _, payload| {
        project::pins(connection, &actor, &payload.project_id)
    })
    .await
}

/// `GetProjectPulse`.
pub async fn get_project_pulse(asked: Asked<GetProjectPulsePayload>) -> Answered<ProjectPulse> {
    read("GetProjectPulse", asked, |connection, reading, payload| {
        project::pulse(connection, reading, &payload.project_id)
    })
    .await
}

/// `GetProjectNotes`.
pub async fn get_project_notes(asked: Asked<GetProjectNotesPayload>) -> Answered<Vec<ProjectNote>> {
    read("GetProjectNotes", asked, |connection, _, payload| {
        project::notes(connection, &payload.project_id)
    })
    .await
}

/// `GetProjectTracker`.
pub async fn get_project_tracker(
    asked: Asked<GetProjectTrackerPayload>,
) -> Answered<Option<ProjectTracker>> {
    read("GetProjectTracker", asked, |connection, _, payload| {
        project::tracker(connection, &payload.project_id)
    })
    .await
}

/// `GetInstructions`.
pub async fn get_instructions(asked: Asked<GetInstructionsPayload>) -> Answered<Vec<Instructions>> {
    read("GetInstructions", asked, |connection, _, payload| {
        project::instructions(connection, payload.project_id.as_deref())
    })
    .await
}

/// `GetAutomations`.
pub async fn get_automations(asked: Asked<GetAutomationsPayload>) -> Answered<AutomationsSnapshot> {
    read("GetAutomations", asked, |connection, reading, payload| {
        automations::list(connection, reading, &payload.project_id)
    })
    .await
}

/// `GetAutomation`.
pub async fn get_automation(asked: Asked<GetAutomationPayload>) -> Answered<AutomationSnapshot> {
    read("GetAutomation", asked, |connection, reading, payload| {
        automations::read(connection, reading, &payload.automation_id)
    })
    .await
}

/// `ListCanvases`.
pub async fn list_canvases(asked: Asked<ListCanvasesPayload>) -> Answered<Vec<CanvasSummary>> {
    read("ListCanvases", asked, |connection, _, payload| {
        let archived = payload.archived == Some(true);
        canvases::list(connection, &payload.project_id, archived)
    })
    .await
}

/// `ListArtifactsDrawing`.
pub async fn list_artifacts_drawing(
    asked: Asked<ListArtifactsDrawingPayload>,
) -> Answered<Vec<ArtifactDrawing>> {
    let on_tasks = asked.0.sessions.on_tasks().into_iter();
    let turning = on_tasks.filter(|(_, on)| on.in_turn());
    let turning = turning.map(|(task, _)| task).collect();
    read(
        "ListArtifactsDrawing",
        asked,
        move |connection, _, payload| canvases::drawing(connection, &payload.project_id, &turning),
    )
    .await
}

/// `GetCanvas`.
pub async fn get_canvas(asked: Asked<GetCanvasPayload>) -> Answered<CanvasDetail> {
    read("GetCanvas", asked, |connection, _, payload| {
        canvases::get(connection, &payload.canvas_id)
    })
    .await
}

/// `SearchTasks`.
pub async fn search_tasks(asked: Asked<SearchTasksPayload>) -> Answered<FoundTasks> {
    read("SearchTasks", asked, |connection, reading, payload| {
        let project = payload.project_id.as_deref();
        search::tasks(connection, reading, &payload.text, project, payload.limit)
    })
    .await
}

/// `ListClientDevices`.
pub async fn list_client_devices(asked: Asked<ListClientDevicesPayload>) -> Answered<ClientPage> {
    read("ListClientDevices", asked, |connection, _, payload| {
        devices::clients(connection, payload.after.as_deref(), payload.limit)
    })
    .await
}

/// `ReadCanvasText`.
pub async fn read_canvas_text(
    (services, caller, payload): Asked<ReadCanvasTextPayload>,
) -> Answered<CanvasText> {
    let read = services.queries.read_kept(
        lane(&caller),
        move |connection, _| {
            canvases::drawn(connection, &payload.canvas_id, payload.version.into())
        },
        canvases::text,
    );
    read.await.map_err(read_failed("ReadCanvasText"))
}
