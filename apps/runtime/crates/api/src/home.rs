//! What the workspace opens on, of the `projects`, `tasks` and `workspace` areas (packages/runtime/src/api): the home,
//! the projects, and a project's board. Each of the first two says where every log stands in the same moment, for its
//! client to watch from (`positioned`).

use althar_rt_read::{board, home};
use althar_wire::generated::{
    BoardSnapshot, GetBoardPayload, GetHomePayload, GetOlderSettledPayload, GetOlderSettledSuccess,
    HomeSnapshot, ProjectList,
};
use althar_wire::server::Answered;

use crate::errors::read_failed;
use crate::{Asked, lane};

/// `ListProjects`.
pub async fn list_projects((services, caller, _): Asked<()>) -> Answered<ProjectList> {
    let read = services
        .queries
        .read_cards(lane(&caller), home::project_list);
    read.await.map_err(read_failed("ListProjects"))
}

/// `GetHome`. Asked for the cards as they were last written (`cached`) or worked out again, it gives those written that
/// stand: what git or the time moved of one since, the feed says as it is looked at again.
pub async fn get_home(
    (services, caller, payload): Asked<GetHomePayload>,
) -> Answered<HomeSnapshot> {
    let device_id = caller.identity.device_id.clone();
    let read = services
        .queries
        .read_cards(lane(&caller), move |connection, reading| {
            home::home(connection, reading, payload.since.clone(), &device_id)
        });
    read.await.map_err(read_failed("GetHome"))
}

/// `GetBoard`, its cards as [`get_home`]'s are.
pub async fn get_board(
    (services, caller, payload): Asked<GetBoardPayload>,
) -> Answered<BoardSnapshot> {
    let read = services
        .queries
        .read_cards(lane(&caller), move |connection, reading| {
            board::board(connection, reading, &payload.project_id)
        });
    read.await.map_err(read_failed("GetBoard"))
}

/// `GetOlderSettled`.
pub async fn get_older_settled(
    (services, caller, payload): Asked<GetOlderSettledPayload>,
) -> Answered<GetOlderSettledSuccess> {
    let read = services
        .queries
        .read_cards(lane(&caller), move |connection, reading| {
            let GetOlderSettledPayload {
                project_id,
                before,
                task_id,
                ..
            } = &payload;
            board::older_settled(connection, reading, project_id, before, task_id)
        });
    let tasks = read.await.map_err(read_failed("GetOlderSettled"))?;
    Ok(GetOlderSettledSuccess {
        tasks,
        extra: Default::default(),
    })
}
