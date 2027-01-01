//! The `threads` area's reads of a thread and of its items (packages/runtime/src/api/threads.ts), the `coordinator` area's of a
//! coordinator's (packages/runtime/src/api/coordinator.ts), and the `collections` area's one call
//! (packages/runtime/src/api/collections.ts): how a window opens on what it shows, and keeps it.

use std::collections::HashSet;
use std::sync::Arc;

use althar_kit::errors::Gone;
use althar_record::Writing;
use althar_rt_place::code_hosts::recorded_remotes::RemotesOf;
use althar_rt_place::launches::wire_of;
use althar_rt_place::worktrees::file_bytes::PieceAsked;
use althar_rt_read::cards::Cards;
use althar_rt_read::collections;
use althar_rt_read::files::{self, Asking};
use althar_rt_read::handed_back;
use althar_rt_read::items::item_shown;
use althar_rt_read::output;
use althar_rt_read::thread::commands::agent_commands;
use althar_rt_read::thread::held::HeldHere;
use althar_rt_read::thread::spending::Paying;
use althar_rt_read::thread::{Beside, coordinator, gallery, page, thread};
use althar_rt_sessions::reading;
use althar_rt_store::ReadError;
use althar_rt_store::artifacts::picture_type;
use althar_wire::generated::{
    AgentCommands, CollectionsRead, CoordinatorSnapshot, CountTableRowsPayload,
    CountTableRowsSuccess, DocumentText, FilePiece, GetCollectionsPayload, GetCoordinatorPayload,
    GetThreadItemPayload, GetThreadItemsPayload, GetThreadPayload, ListAgentCommandsPayload,
    OutputText, PictureBytes, PictureBytesMediaType, ReadCanvasPiecePayload, ReadDocumentPayload,
    ReadFilePiecePayload, ReadOutputPayload, ReadPicturePayload, ReadTablePayload, TablePage,
    TablePlace, ThreadItem, ThreadSnapshot,
};
use althar_wire::server::Answered;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use crate::errors::{act_failed, is_gone, read_failed};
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
/// Asked to read past what is kept (`fresh`), the files its task changed are read from git again, and its branches' remotes are
/// asked where they are: the thread is read again once they say.
pub async fn get_thread(
    (services, caller, payload): Asked<GetThreadPayload>,
) -> Answered<ThreadSnapshot> {
    let beside = beside(&services);
    let asking = page::Asking {
        before: payload.before,
        limit: payload.limit,
        fresh: payload.fresh == Some(true),
    };
    let looks = payload.fresh == Some(true);
    let (thread_id, lane) = (payload.thread_id, lane(&caller));
    let opened = thread(&services.queries, lane, &beside, thread_id.clone(), asking).await;
    let mut opened = opened.map_err(act_failed("GetThread"))?;
    let snapshot = &mut opened.snapshot;
    // Its host is found by its repositories' remotes: one added since is on the next read.
    let its = RemotesOf::Task(snapshot.task.id.clone());
    services.changes.look_at_remotes(its);
    if looks {
        services.changes.ask_remotes(&snapshot.task.id);
    }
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

/// `ReadDocument`.
pub async fn read_document(
    (services, caller, payload): Asked<ReadDocumentPayload>,
) -> Answered<DocumentText> {
    let (lane, of) = (lane(&caller), payload.thread_id);
    let read = handed_back::document(&services.queries, lane, of, &payload.path);
    let read = read.await.map_err(act_failed("ReadDocument"))?;
    Ok(DocumentText {
        path: read.path,
        body: read.body,
        bytes: (read.bytes as f64).into(),
        lines: (read.lines as f64).into(),
        extra: Default::default(),
    })
}

/// `ReadTable`.
pub async fn read_table(
    (services, caller, payload): Asked<ReadTablePayload>,
) -> Answered<TablePage> {
    let after = payload.after.map(|after| reading::TablePlace {
        byte: u64::try_from(after.byte).unwrap_or_default(),
        line: usize::try_from(after.line).unwrap_or_default(),
    });
    let (lane, of) = (lane(&caller), payload.thread_id);
    let read = handed_back::table(&services.queries, lane, of, &payload.path, after);
    let read = read.await.map_err(act_failed("ReadTable"))?;
    Ok(TablePage {
        path: read.path,
        bytes: (read.bytes as f64).into(),
        head: read.head,
        rows: read.rows,
        next: read.next.map(|next| TablePlace {
            byte: i64::try_from(next.byte).unwrap_or(i64::MAX),
            line: i64::try_from(next.line).unwrap_or(i64::MAX),
            extra: Default::default(),
        }),
        extra: Default::default(),
    })
}

/// `CountTableRows`.
pub async fn count_table_rows(
    (services, caller, payload): Asked<CountTableRowsPayload>,
) -> Answered<CountTableRowsSuccess> {
    let (lane, of) = (lane(&caller), payload.thread_id);
    let rows = handed_back::rows(&services.queries, lane, of, &payload.path);
    let rows = rows.await.map_err(act_failed("CountTableRows"))?;
    Ok(CountTableRowsSuccess {
        rows: (rows as f64).into(),
        extra: Default::default(),
    })
}

/// The largest picture a client is sent (`PICTURE_BYTES`, packages/contracts/src/api/threads.ts).
const PICTURE_BYTES: usize = 20 * 1024 * 1024;

/// `ReadPicture`: a picture a thread shows, by its digest, for a window on another computer or a phone: only what a window
/// draws.
pub async fn read_picture(
    (services, caller, payload): Asked<ReadPicturePayload>,
) -> Answered<PictureBytes> {
    let queries = &services.queries;
    let config = queries.reading.config.clone();
    let read = queries.cpu.run(lane(&caller), move || {
        let bytes = config.artifacts.read(&payload.digest);
        let drawn = bytes.filter(|bytes| bytes.len() <= PICTURE_BYTES);
        let drawn = drawn.and_then(|bytes| {
            let kind = picture_type(&bytes)?;
            let mut kinds = PictureBytesMediaType::ALL.iter();
            Some(PictureBytes {
                media_type: *kinds.find(|one| one.as_str() == kind)?,
                body_base64: STANDARD.encode(bytes),
                extra: Default::default(),
            })
        });
        drawn.ok_or_else(|| is_gone(Gone::Picture))
    });
    read.await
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
        workers: &services.workers,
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
