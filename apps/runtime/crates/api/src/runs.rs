//! What Althar runs of a project for the person, with no agent, of the `launches` area
//! (packages/runtime/src/api/launches.ts): started, stopped, cleared, read as it goes, and what else there is to run. And
//! what an agent left running in the background, stopped, cleared and read the same way.

use althar_rt_place::launches::{self, Ref, RefKind, wire_of};
use althar_rt_place::reviewing::Trust;
use althar_rt_workflow::reviews::of_others::RunIt;
use althar_rt_workflow::reviews::stop_running::Stops;
use althar_wire::generated::{
    ClearBackgroundPayload, ClearLaunchPayload, GetRunnableRefsPayload, Launch,
    ListLaunchesPayload, OfferedRefs, OutputText, ReadBackgroundOutputPayload,
    ReadLaunchOutputPayload, ReviewBriefTrust, RunItPayload, RunItSuccess, RunItSuccessRan,
    RunProjectPayload, StopBackgroundPayload, StopLaunchPayload, StopRunningPayload,
};
use althar_wire::server::Answered;

use crate::Asked;
use crate::commanded::Commanded;
use crate::errors::{act_failed, read_failed};

/// `RunIt`: a reviewed pull request's code run, as far as the person says to trust it.
pub async fn run_it(asked: Commanded<RunItPayload>) -> Answered<RunItSuccess> {
    let services = &asked.services;
    let how = asked.payload.how.map(|how| match how {
        ReviewBriefTrust::Safe => Trust::Safe,
        ReviewBriefTrust::Full => Trust::Full,
    });
    let of = (asked.payload.task_id.as_str(), how);
    let ran = (services.reviews).run_it(&services.setups, Some(asked.cause()), of);
    Ok(match ran.await.map_err(asked.failed())? {
        RunIt::Asks => RunItSuccess::Asks(Default::default()),
        RunIt::Ran { trust, said } => RunItSuccess::Ran(RunItSuccessRan {
            kind: Default::default(),
            said,
            trust: match trust {
                Trust::Safe => ReviewBriefTrust::Safe,
                Trust::Full => ReviewBriefTrust::Full,
            },
            extra: Default::default(),
        }),
    })
}

/// `StopRunning`: a reviewed pull request's code, and the trust it was given.
pub async fn stop_running(asked: Commanded<StopRunningPayload>) -> Answered<String> {
    let services = &asked.services;
    let stops = Stops {
        ledger: &services.ledger,
        instance: asked.instance(),
        launches: &services.launches,
        sessions: &services.sessions,
    };
    let stopped = stops.stop_running(asked.cause(), &asked.payload.task_id);
    stopped.await.map_err(asked.failed())
}

/// `RunProject`.
pub async fn run_project(asked: Commanded<RunProjectPayload>) -> Answered<Launch> {
    let failed = asked.failed();
    let RunProjectPayload {
        project_id,
        task_id,
        thread_id,
        runnable_id,
        repository,
        branch,
        pull_request,
        ..
    } = asked.payload;
    let of = |kind| move |which| Ref { kind, which };
    let wanted = branch.map(of(RefKind::Branch));
    let wanted = wanted.or_else(|| pull_request.map(of(RefKind::PullRequest)));
    let started = asked.services.launches.start(launches::Asked {
        project_id,
        task_id,
        thread_id,
        runnable_id,
        repository,
        r#ref: wanted,
    });
    Ok(wire_of(&started.await.map_err(failed)?))
}

/// `StopLaunch`: over once nothing of it runs.
pub async fn stop_launch(asked: Commanded<StopLaunchPayload>) -> Answered<()> {
    asked.services.launches.stop(&asked.payload.id).await;
    Ok(())
}

/// `ClearLaunch`.
pub async fn clear_launch(asked: Commanded<ClearLaunchPayload>) -> Answered<()> {
    asked.services.launches.clear(&asked.payload.id);
    Ok(())
}

/// `ListLaunches`.
pub async fn list_launches(
    (services, _, payload): Asked<ListLaunchesPayload>,
) -> Answered<Vec<Launch>> {
    let runs = services.launches.of_project(&payload.project_id);
    Ok(runs.iter().map(wire_of).collect())
}

/// `ReadLaunchOutput`: the end of what it printed, as much as is kept.
pub async fn read_launch_output(
    (services, _, payload): Asked<ReadLaunchOutputPayload>,
) -> Answered<OutputText> {
    let text = services.launches.output(&payload.id);
    Ok(OutputText {
        text: text.map_err(act_failed("ReadLaunchOutput"))?,
        dropped: 0.0.into(),
        extra: Default::default(),
    })
}

/// `StopBackground`: over once nothing of it runs.
pub async fn stop_background(asked: Commanded<StopBackgroundPayload>) -> Answered<()> {
    let StopBackgroundPayload { thread_id, id, .. } = &asked.payload;
    let stopped = asked.services.sessions.stop_background(thread_id, id);
    stopped.await.map_err(asked.failed())
}

/// `ClearBackground`: one that ended by itself.
pub async fn clear_background(asked: Commanded<ClearBackgroundPayload>) -> Answered<()> {
    let ClearBackgroundPayload { thread_id, id, .. } = &asked.payload;
    asked.services.sessions.clear_background(thread_id, id);
    Ok(())
}

/// `ReadBackgroundOutput`: the end of what it printed, as much as is read.
pub async fn read_background_output(
    (services, _, payload): Asked<ReadBackgroundOutputPayload>,
) -> Answered<OutputText> {
    let text = services
        .sessions
        .background_output(&payload.thread_id, &payload.id);
    Ok(OutputText {
        text: text.await.map_err(act_failed("ReadBackgroundOutput"))?,
        dropped: 0.0.into(),
        extra: Default::default(),
    })
}

/// `GetRunnableRefs`: the branches and pull requests there are to run, asked of each repository's remote now.
pub async fn get_runnable_refs(
    (services, _, payload): Asked<GetRunnableRefsPayload>,
) -> Answered<Vec<OfferedRefs>> {
    let fetches = &services.fetches;
    let offered = fetches.offered(&payload.project_id, payload.text.as_deref());
    offered.await.map_err(read_failed("GetRunnableRefs"))
}
