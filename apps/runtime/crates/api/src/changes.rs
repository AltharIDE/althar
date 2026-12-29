//! Tasks' changes on their code hosts, of the `changes` area (packages/runtime/src/api/changes.ts).

use althar_wire::generated::{
    ClosePullRequestPayload, ClosePullRequestSuccess, LeaveMergeLinePayload, MarkReadyPayload,
    MergeHerePayload, MergeNotePayload, MergeNoteSuccess, MergePayload, MergeWhenGreenPayload,
    OpenChangePayload, PushBranchPayload, PushHerePayload, PushPayload, RefreshTaskPayload,
    ReplacePullRequestPayload, StopListeningPayload,
};
use althar_wire::server::Answered;

use althar_kit::errors::{ChangeRefusedWhy, ErrorCode};
use althar_rt_store::ActError;
use althar_rt_workflow::line::Pressed;

use crate::commanded::Commanded;
use crate::errors::change_failed;

/// `RefreshTask`.
pub async fn refresh_task(asked: Commanded<RefreshTaskPayload>) -> Answered<()> {
    asked.services.changes.refresh(&asked.payload.task_id);
    Ok(())
}

/// `StopListening`.
pub async fn stop_listening(asked: Commanded<StopListeningPayload>) -> Answered<()> {
    let given = &asked.payload;
    let changes = &asked.services.changes;
    let stopped = changes.stop_listening(asked.cause(), &given.task_id, &given.url);
    stopped.await.map_err(asked.failed())
}

/// `OpenChange`.
pub async fn open_change(asked: Commanded<OpenChangePayload>) -> Answered<()> {
    let cause = asked.cause();
    let changes = &asked.services.changes;
    let opened = changes.open_change(cause, asked.payload.task_id);
    opened.await.map_err(change_failed(asked.caller.rules.tag))
}

/// `MarkReady`.
pub async fn mark_ready(asked: Commanded<MarkReadyPayload>) -> Answered<()> {
    let cause = asked.cause();
    let MarkReadyPayload { task_id, url, .. } = asked.payload;
    let marked = asked.services.changes.mark_ready(cause, task_id, url);
    marked.await.map_err(change_failed(asked.caller.rules.tag))
}

/// `Push`.
pub async fn push(asked: Commanded<PushPayload>) -> Answered<()> {
    let cause = asked.cause();
    let given = asked.payload;
    let changes = &asked.services.changes;
    let pushed = changes.push(cause, given.task_id, given.head, given.url);
    pushed.await.map_err(change_failed(asked.caller.rules.tag))
}

/// `ReplacePullRequest`.
pub async fn replace_pull_request(asked: Commanded<ReplacePullRequestPayload>) -> Answered<()> {
    let cause = asked.cause();
    let given = asked.payload;
    let changes = &asked.services.changes;
    let replaced = changes.replace(
        cause,
        given.task_id,
        (given.head, given.replaces),
        given.url,
    );
    replaced
        .await
        .map_err(change_failed(asked.caller.rules.tag))
}

/// `MergeNote`.
pub async fn merge_note(asked: Commanded<MergeNotePayload>) -> Answered<MergeNoteSuccess> {
    let cause = asked.cause();
    let MergeNotePayload { task_id, url, .. } = asked.payload;
    let note = asked.services.changes.merge_note(cause, task_id, url);
    let note = note.await.map_err(change_failed(asked.caller.rules.tag))?;
    Ok(MergeNoteSuccess {
        note,
        ..Default::default()
    })
}

/// `PushBranch`.
pub async fn push_branch(asked: Commanded<PushBranchPayload>) -> Answered<()> {
    let cause = asked.cause();
    let PushBranchPayload { task_id, heads, .. } = asked.payload;
    let heads = heads.into_iter().map(|one| (one.repository, one.head));
    let pushed = (asked.services.changes).push_branch(cause, task_id, heads.collect());
    pushed.await.map_err(change_failed(asked.caller.rules.tag))
}

/// `MergeHere`.
pub async fn merge_here(asked: Commanded<MergeHerePayload>) -> Answered<()> {
    let cause = asked.cause();
    let MergeHerePayload { task_id, heads, .. } = asked.payload;
    let heads = heads.into_iter().map(|one| (one.repository, one.head));
    let merged = (asked.services.changes).merge_here(cause, task_id, heads.collect());
    merged.await.map_err(change_failed(asked.caller.rules.tag))
}

/// `PushHere`.
pub async fn push_here(asked: Commanded<PushHerePayload>) -> Answered<()> {
    let cause = asked.cause();
    let PushHerePayload { task_id, heads, .. } = asked.payload;
    let heads = heads.map(|heads| {
        let seen = heads.into_iter().map(|one| (one.repository, one.head));
        seen.collect()
    });
    let pushed = (asked.services.changes).push_here(cause, task_id, heads);
    pushed.await.map_err(change_failed(asked.caller.rules.tag))
}

/// `Merge`. With how what waits goes too, it is a Ship's, which comes with sessions.
pub async fn merge(asked: Commanded<MergePayload>) -> Answered<()> {
    let cause = asked.cause();
    let given = asked.payload;
    let without_queue = given.bypass_queue == Some(true);
    if given.how.is_some() {
        let why = ChangeRefusedWhy::QueueHeld;
        let failed = match without_queue {
            true => ErrorCode::ChangeRefused {
                why,
                name: None,
                repository: None,
                repositories: None,
                branch: None,
                count: None,
                most: None,
            }
            .into(),
            false => ActError::owed("shipping what waits as a pull request merges"),
        };
        return Err(change_failed(asked.caller.rules.tag)(failed.into()));
    }
    let changes = &asked.services.changes;
    let merged = changes.merge(cause, given.task_id, (given.head, given.url), without_queue);
    merged.await.map_err(change_failed(asked.caller.rules.tag))
}

/// `MergeWhenGreen`: the pull request waits in line at the head the person saw, and merges once its checks pass.
pub async fn merge_when_green(asked: Commanded<MergeWhenGreenPayload>) -> Answered<()> {
    let failed = change_failed(asked.caller.rules.tag);
    let (line, given) = (&asked.services.merge_line, asked.payload);
    let project = line.project_of(&given.task_id).await;
    let Some(project_id) = project.map_err(|error| failed(ActError::from(error).into()))? else {
        let gone = ErrorCode::ChangeRefused {
            why: ChangeRefusedWhy::TaskGone,
            name: None,
            repository: None,
            repositories: None,
            branch: None,
            count: None,
            most: None,
        };
        return Err(failed(ActError::from(gone).into()));
    };
    let pressed = Pressed {
        project_id,
        task_id: given.task_id,
        url: given.url,
        press_id: given.press,
    };
    line.press(pressed, given.head).await.map_err(failed)
}

/// `LeaveMergeLine`: Don't merge. A task that is gone has nothing waiting.
pub async fn leave_merge_line(asked: Commanded<LeaveMergeLinePayload>) -> Answered<()> {
    let failed = change_failed(asked.caller.rules.tag);
    let (line, given) = (&asked.services.merge_line, asked.payload);
    let project = line.project_of(&given.task_id).await;
    let Some(project_id) = project.map_err(|error| failed(ActError::from(error).into()))? else {
        return Ok(());
    };
    let pressed = Pressed {
        project_id,
        task_id: given.task_id,
        url: given.url,
        press_id: given.press,
    };
    (line.unpress(pressed, given.errand).await).map_err(failed)
}

/// `ClosePullRequest`.
pub async fn close_pull_request(
    asked: Commanded<ClosePullRequestPayload>,
) -> Answered<ClosePullRequestSuccess> {
    let cause = asked.cause();
    let given = asked.payload;
    let changes = &asked.services.changes;
    let closed = changes.close(cause, given.task_id, given.url, given.delete_branch);
    let branch = closed
        .await
        .map_err(change_failed(asked.caller.rules.tag))?;
    Ok(ClosePullRequestSuccess {
        branch,
        ..Default::default()
    })
}
