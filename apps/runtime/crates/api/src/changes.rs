//! Tasks' changes on their code hosts, of the `changes` area (packages/runtime/src/api/changes.ts).

use althar_wire::generated::{
    AttachPullRequestPayload, Attachment, AttachmentKind, ClosePullRequestPayload,
    ClosePullRequestSuccess, DropChangePayload, JoinChangesPayload, LeaveMergeLinePayload,
    LeaveOutCommitsPayload, LookForConflictsPayload, MarkReadyPayload, MergeHerePayload,
    MergeNotePayload, MergeNoteSuccess, MergePayload, MergePayloadHow, MergeWhenGreenPayload,
    OpenChangePayload, PostScreenshotsPayload, PushBranchPayload, PushFromWorkerPayload,
    PushHerePayload, PushPayload, RefreshTaskPayload, ReplacePullRequestPayload,
    ResolveConflictsNowPayload, RouteShipPayload, ShipPayload, ShipRoute, StopListeningPayload,
};
use althar_wire::server::Answered;

use althar_kit::errors::{ChangeRefusedWhy, ErrorCode};
use althar_record::fields;
use althar_rt_read::thread::ship::Route;
use althar_rt_store::ActError;
use althar_rt_workflow::changes::ship::MergeHow;
use althar_rt_workflow::line::Pressed;

use crate::commanded::Commanded;
use crate::errors::change_failed;

/// `RefreshTask`.
pub async fn refresh_task(asked: Commanded<RefreshTaskPayload>) -> Answered<()> {
    asked.services.changes.refresh(&asked.payload.task_id);
    Ok(())
}

/// `ResolveConflictsNow`.
pub async fn resolve_conflicts_now(asked: Commanded<ResolveConflictsNowPayload>) -> Answered<()> {
    let changes = &asked.services.changes;
    changes.resolve_now(asked.payload.task_id.clone()).await;
    Ok(())
}

/// `LookForConflicts`.
pub async fn look_for_conflicts(asked: Commanded<LookForConflictsPayload>) -> Answered<()> {
    let changes = &asked.services.changes;
    changes.look_for_conflicts(asked.payload.project_id.clone());
    Ok(())
}

/// `StopListening`.
pub async fn stop_listening(asked: Commanded<StopListeningPayload>) -> Answered<()> {
    let given = &asked.payload;
    let changes = &asked.services.changes;
    let stopped = changes.stop_listening(asked.cause(), &given.task_id, &given.url);
    stopped.await.map_err(asked.failed())
}

/// `LeaveOutCommits`.
pub async fn leave_out_commits(asked: Commanded<LeaveOutCommitsPayload>) -> Answered<()> {
    let cause = asked.cause();
    let left = (asked.services.changes).leave_out(cause, asked.payload.task_id);
    left.await.map_err(change_failed(asked.caller.rules.tag))
}

/// `JoinChanges`.
pub async fn join_changes(asked: Commanded<JoinChangesPayload>) -> Answered<()> {
    let cause = asked.cause();
    let JoinChangesPayload {
        task_id,
        change,
        into,
        ..
    } = asked.payload;
    let joined = (asked.services.changes).join(cause, task_id, change, into);
    joined.await.map_err(change_failed(asked.caller.rules.tag))
}

/// `DropChange`.
pub async fn drop_change(asked: Commanded<DropChangePayload>) -> Answered<()> {
    let cause = asked.cause();
    let DropChangePayload {
        task_id, change, ..
    } = asked.payload;
    let dropped = (asked.services.changes).drop_change(cause, task_id, change);
    dropped.await.map_err(change_failed(asked.caller.rules.tag))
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

/// `PostScreenshots`.
pub async fn post_screenshots(asked: Commanded<PostScreenshotsPayload>) -> Answered<()> {
    let cause = asked.cause();
    let given = asked.payload;
    let changes = &asked.services.changes;
    let posted = changes.post_screenshots(cause, given.task_id, given.url, given.left_out);
    posted.await.map_err(change_failed(asked.caller.rules.tag))
}

/// `Push`.
pub async fn push(asked: Commanded<PushPayload>) -> Answered<()> {
    let cause = asked.cause();
    let given = asked.payload;
    let changes = &asked.services.changes;
    let pushed = changes.push(cause, given.task_id, given.head, given.url);
    let pushed = pushed.await.map(drop);
    pushed.map_err(change_failed(asked.caller.rules.tag))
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

/// `PushFromWorker`.
pub async fn push_from_worker(asked: Commanded<PushFromWorkerPayload>) -> Answered<()> {
    let cause = asked.cause();
    let brought = (asked.services.changes).push_from_worker(cause, asked.payload.task_id);
    brought.await.map_err(change_failed("PushFromWorker"))
}

/// `PushBranch`.
pub async fn push_branch(asked: Commanded<PushBranchPayload>) -> Answered<()> {
    let cause = asked.cause();
    let PushBranchPayload { task_id, heads, .. } = asked.payload;
    let heads = heads.into_iter().map(|one| (one.repository, one.head));
    let pushed = (asked.services.changes).push_branch(cause, task_id, heads.collect());
    let pushed = pushed.await.map(drop);
    pushed.map_err(change_failed(asked.caller.rules.tag))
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

/// `Merge`: at the head the person saw; with `how`, what waits here goes too.
pub async fn merge(asked: Commanded<MergePayload>) -> Answered<()> {
    let cause = asked.cause();
    let failed = change_failed(asked.caller.rules.tag);
    let (changes, given) = (&asked.services.changes, asked.payload);
    let without_queue = given.bypass_queue == Some(true);
    let at = (given.head, given.url);
    let how = match given.how {
        None => {
            let merged = changes.merge(cause, given.task_id, at, without_queue);
            return merged.await.map_err(failed);
        }
        Some(_) if without_queue => {
            let held = ErrorCode::ChangeRefused {
                why: ChangeRefusedWhy::QueueHeld,
                name: None,
                repository: None,
                repositories: None,
                branch: None,
                count: None,
                most: None,
            };
            return Err(failed(held.into()));
        }
        Some(MergePayloadHow::Review) => MergeHow::Review,
        Some(MergePayloadHow::Now) => MergeHow::Now,
    };
    let merged = changes.merge_waiting(cause, given.task_id, how, at);
    merged.await.map_err(failed)
}

fn route(asked: &ShipRoute) -> Route {
    Route {
        review: asked.review,
        far: asked.far.as_str().to_owned(),
    }
}

/// `Ship`: answered once it is under way; the task shows the rest.
pub async fn ship(asked: Commanded<ShipPayload>) -> Answered<()> {
    let cause = asked.cause();
    let (changes, given) = (&asked.services.changes, asked.payload);
    let its = given.route.as_ref().map(route);
    let shipped = changes.ship(cause, given.task_id, given.change, its);
    shipped.await.map_err(change_failed(asked.caller.rules.tag))
}

/// `RouteShip`.
pub async fn route_ship(asked: Commanded<RouteShipPayload>) -> Answered<()> {
    let cause = asked.cause();
    let payload = fields! { "taskId" => asked.payload.task_id.as_str() };
    let said = asked.envelope("task.route_ship", payload);
    let (runs, given) = (&asked.services.runs, asked.payload);
    let routed = runs.route_ship(cause, given.task_id, (route(&given.route).into(), said));
    let routed = routed.await.map(drop);
    routed.map_err(change_failed(asked.caller.rules.tag))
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

/// `AttachPullRequest`: attached, or what attaching would do to the task's branch, for the person to say so.
pub async fn attach_pull_request(
    asked: Commanded<AttachPullRequestPayload>,
) -> Answered<Attachment> {
    let cause = asked.cause();
    let given = asked.payload;
    let (changes, start) = (&asked.services.changes, given.start == Some(true));
    let attached = changes.attach(cause, given.task_id, given.pull_request, start);
    let attached = attached
        .await
        .map_err(change_failed(asked.caller.rules.tag))?;
    let own = attached.own as f64;
    let (kind, kept) = match attached.asks {
        true => (AttachmentKind::Start, 0.0),
        false => (AttachmentKind::Attached, own),
    };
    Ok(Attachment {
        kept: kept.into(),
        kind,
        name: attached.name,
        own: own.into(),
        source: attached.source,
        started: attached.started,
        extra: Default::default(),
    })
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
