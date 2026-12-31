//! The `threads` area's reads of a thread and of its items (packages/runtime/src/api/threads.ts), the `coordinator` area's of a
//! coordinator's (packages/runtime/src/api/coordinator.ts), and the `collections` area's one call
//! (packages/runtime/src/api/collections.ts): how a window opens on what it shows, and keeps it.

use std::collections::HashSet;
use std::sync::Arc;

use althar_record::Writing;
use althar_rt_place::code_hosts::recorded_remotes::RemotesOf;
use althar_rt_place::launches::wire_of;
use althar_rt_place::worktrees::file_bytes::PieceAsked;
use althar_rt_read::cards::Cards;
use althar_rt_read::collections;
use althar_rt_read::files::{self, Asking};
use althar_rt_read::items::item_shown;
use althar_rt_read::output;
use althar_rt_read::thread::commands::agent_commands;
use althar_rt_read::thread::held::HeldHere;
use althar_rt_read::thread::spending::Paying;
use althar_rt_read::thread::{Beside, coordinator, gallery, page, thread};
use althar_rt_store::ReadError;
use althar_wire::generated::{
    AgentCommands, CollectionsRead, CoordinatorSnapshot, FilePiece, GetCollectionsPayload,
    GetCoordinatorPayload, GetThreadItemPayload, GetThreadItemsPayload, GetThreadPayload,
    ListAgentCommandsPayload, OutputText, ReadCanvasPiecePayload, ReadFilePiecePayload,
    ReadOutputPayload, ThreadItem, ThreadSnapshot,
};
use althar_wire::server::Answered;

use crate::errors::{act_failed, read_failed};
use crate::{Asked, Services, lane};

/// What a thread is read with, beside the record.
fn beside(services: &Services) -> Beside {
    let agents = &services.agents;
    Beside {
        paying: Paying {
            agents: agents.base.agents.clone(),
            plan_usage: agents.plan_usage.clone(),
            facts: agents.facts.clone(),
        },
        limits: agents.limits.clone(),
        held: Arc::new(HeldHere(services.sessions.clone())),
    }
}

/// `GetCoordinator`: with every run in the project, the tasks' too, as the coordinator's screen is the project's.
pub async fn get_coordinator(
    (services, caller, payload): Asked<GetCoordinatorPayload>,
) -> Answered<CoordinatorSnapshot> {
    let (beside, lane) = (beside(&services), lane(&caller));
    let asking = page::Asking {
        before: payload.before,
        limit: payload.limit,
        ..Default::default()
    };
    let opened = coordinator(&services.queries, lane, &beside, payload.project_id, asking);
    let mut opened = opened.await.map_err(act_failed("GetCoordinator"))?;
    let runs = services.launches.of_project(&opened.project.id);
    opened.launches = runs.iter().map(wire_of).collect();
    Ok(opened)
}

/// `ListAgentCommands`: what the composer's `/` lists of an agent on a thread, before it starts there too.
pub async fn list_agent_commands(
    (services, caller, payload): Asked<ListAgentCommandsPayload>,
) -> Answered<AgentCommands> {
    let ListAgentCommandsPayload {
        thread_id,
        agent_id,
        ..
    } = payload;
    let started = HeldHere(services.sessions.clone()).started(&thread_id, &agent_id);
    let (queries, agents) = (&services.queries, &services.agents);
    let of = (thread_id, agent_id.as_str());
    let listed = agent_commands(queries, lane(&caller), agents, of, started).await;
    listed.map_err(read_failed("ListAgentCommands"))
}

/// `GetThread`. A page of what came earlier says no places: a client watches from the latest.
///
/// Asked to read past what is kept (`fresh`), the files its task changed are read from git again. Where its task's branches stand on their remotes is still what git and Althar's own pushes noted, as no remote is asked.
pub async fn get_thread(
    (services, caller, payload): Asked<GetThreadPayload>,
) -> Answered<ThreadSnapshot> {
    let beside = beside(&services);
    let asking = page::Asking {
        before: payload.before,
        limit: payload.limit,
        fresh: payload.fresh == Some(true),
    };
    let (thread_id, lane) = (payload.thread_id, lane(&caller));
    let opened = thread(&services.queries, lane, &beside, thread_id.clone(), asking).await;
    let mut opened = opened.map_err(act_failed("GetThread"))?;
    let snapshot = &mut opened.snapshot;
    // Its host is found by its repositories' remotes: one added since is on the next read.
    let its = RemotesOf::Task(snapshot.task.id.clone());
    services.changes.look_at_remotes(its);
    let runs = services.launches.of_project(&snapshot.project.id);
    let its = runs
        .iter()
        .filter(|run| run.task_id.as_ref() == Some(&snapshot.task.id));
    snapshot.task.launches = its.map(wire_of).collect();
    if opened.gallery_behind {
        let write = move |writing: &Writing<'_>| gallery::keep(writing, &thread_id).map(drop);
        // Read again from its reports as the thread is next opened, where it couldn't be kept.
        if let Err(error) = services.ledger.write(None, write).await {
            tracing::warn!(error = %error, "Could not keep the screenshots a lead handed");
        }
    }
    Ok(opened.snapshot)
}

/// `GetThreadItem`.
pub async fn get_thread_item(
    (services, caller, payload): Asked<GetThreadItemPayload>,
) -> Answered<Option<ThreadItem>> {
    let read = services
        .queries
        .read_cards(lane(&caller), move |connection, reading| {
            let instance = &reading.instance;
            let cards = Cards::new(connection, reading)?;
            let GetThreadItemPayload {
                thread_id, item_id, ..
            } = &payload;
            item_shown(connection, instance, &cards, thread_id, item_id)
        });
    read.await.map_err(read_failed("GetThreadItem"))
}

/// `GetThreadItems`: what a burst of changes touched, in one call, the ones the thread shows. One gone since is left out on
/// its own, as one it keeps for Althar is, rather than failing the rest.
pub async fn get_thread_items(
    (services, caller, payload): Asked<GetThreadItemsPayload>,
) -> Answered<Vec<ThreadItem>> {
    let read = services
        .queries
        .read_cards(lane(&caller), move |connection, reading| {
            let instance = &reading.instance;
            let cards = Cards::new(connection, reading)?;
            let mut asked = HashSet::new();
            let mut found = Vec::new();
            for id in payload.item_ids.iter().filter(|id| asked.insert(*id)) {
                match item_shown(connection, instance, &cards, &payload.thread_id, id) {
                    Ok(item) => found.extend(item),
                    Err(ReadError::NotFound { .. }) => {}
                    Err(error) => return Err(error),
                }
            }
            Ok(found)
        });
    read.await.map_err(read_failed("GetThreadItems"))
}

/// `GetCollections`.
pub async fn get_collections(
    (services, caller, payload): Asked<GetCollectionsPayload>,
) -> Answered<CollectionsRead> {
    let read = services
        .queries
        .read_cards(lane(&caller), move |connection, reading| {
            collections::collections(connection, reading, &payload.collections)
        });
    read.await.map_err(read_failed("GetCollections"))
}

/// `ReadOutput`.
pub async fn read_output(
    (services, caller, payload): Asked<ReadOutputPayload>,
) -> Answered<OutputText> {
    let read = services.queries.read_kept(
        lane(&caller),
        move |connection, _| output::output(connection, &payload.thread_id, &payload.item_id),
        output::text,
    );
    read.await.map_err(read_failed("ReadOutput"))
}

/// A piece, by where it starts and how long it is: the contract lets none be less than nothing.
fn piece_asked(offset: i64, length: i64, version: Option<String>) -> PieceAsked {
    PieceAsked {
        offset: u64::try_from(offset).unwrap_or_default(),
        length: u64::try_from(length).unwrap_or_default(),
        version,
    }
}

/// `ReadFilePiece`.
pub async fn read_file_piece(
    (services, caller, payload): Asked<ReadFilePiecePayload>,
) -> Answered<FilePiece> {
    let ReadFilePiecePayload {
        thread_id,
        path,
        side,
        offset,
        length,
        version,
        ..
    } = payload;
    let (of, sided) = (path.clone(), side);
    let queries = &services.queries;
    let found = queries.read_cards(lane(&caller), move |connection, reading| {
        files::source(connection, reading, &thread_id, &of, sided.as_ref())
    });
    let failed = read_failed("ReadFilePiece");
    let source = found.await.map_err(&failed)?;
    let asking = Asking {
        git: &queries.git,
        held: &queries.held,
    };
    let piece = piece_asked(offset, length, version);
    let read = asking.piece(source, &path, side.as_ref(), &piece);
    read.await.map_err(failed)
}

/// `ReadCanvasPiece`.
pub async fn read_canvas_piece(
    (services, caller, payload): Asked<ReadCanvasPiecePayload>,
) -> Answered<FilePiece> {
    let ReadCanvasPiecePayload {
        canvas_id,
        number,
        offset,
        length,
        version,
        ..
    } = payload;
    let queries = &services.queries;
    let named = format!("{canvas_id} v{number}");
    let found = queries.read_cards(lane(&caller), move |connection, _| {
        files::canvas_entry(connection, &canvas_id, number)
    });
    let failed = read_failed("ReadCanvasPiece");
    let digest = found.await.map_err(&failed)?;
    let kept = queries.reading.config.artifacts.file(&digest);
    let (root, file) = kept.ok_or_else(|| failed(ReadError::not_found("file", named)))?;
    let piece = piece_asked(offset, length, version);
    let read = files::canvas_piece(root, &file, &piece);
    read.await.map_err(failed)
}
