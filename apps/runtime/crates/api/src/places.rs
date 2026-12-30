//! The places agents take on this computer, as the person sees them, how many there are, and the line for them, of the
//! `settings`, `tasks` and `workspace` areas (packages/runtime/src/api).

use althar_rt_place::settings::say;
use althar_rt_workflow::places;
use althar_wire::generated::{
    LineOldestFirstPayload, MoveInLinePayload, Places, SetAgentsAtOncePayload, StartAnywayPayload,
};
use althar_wire::rpc::NoPayload;
use althar_wire::server::Answered;

use crate::commanded::{Commanded, act};
use crate::errors::read_failed;
use crate::{Asked, lane};

/// `GetPlaces`: how many agents are at work, how many may be and why fewer, and how many tasks wait for a place.
pub async fn get_places((services, caller, _): Asked<NoPayload>) -> Answered<Places> {
    let busy = services.busy.clone();
    let read = services.queries.read(lane(&caller), move |connection, _| {
        let now = busy.now(connection)?;
        Ok(Places {
            busy: now.busy,
            configured: now.configured,
            at_once: now.capacity.count,
            why: now.capacity.why,
            waiting: now.waiting,
            // No workspace's worker takes agents here yet.
            on_workers: Some(0),
            extra: Default::default(),
        })
    });
    read.await.map_err(read_failed("GetPlaces"))
}

/// `SetAgentsAtOnce`: it takes effect at once, so what waits starts if there is room.
pub async fn set_agents_at_once(asked: Commanded<SetAgentsAtOncePayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let count = asked.payload.count;
        places::set_at_once(writing, count)?;
        say(writing, "agentsAtOnce")?;
        let busy = asked.services.busy.clone();
        writing.once_kept(move || busy.wake());
        Ok(())
    })
    .await
}

/// `LineOldestFirst`.
pub async fn line_oldest_first(asked: Commanded<LineOldestFirstPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let busy = &asked.services.busy;
        busy.oldest_first(writing, &asked.payload.project_id)
    })
    .await
}

/// `MoveInLine`.
pub async fn move_in_line(asked: Commanded<MoveInLinePayload>) -> Answered<()> {
    let given = &asked.payload;
    let by = &asked.caller.identity.actor_id;
    let moved = asked.services.plans.move_to(&given.task_id, given.to, by);
    moved.await.map(drop).map_err(asked.failed())
}

/// `StartAnyway`: whether anything of the task waited.
pub async fn start_anyway(asked: Commanded<StartAnywayPayload>) -> Answered<bool> {
    let started = asked.services.busy.start_now(&asked.payload.task_id);
    started.await.map_err(asked.failed())
}
