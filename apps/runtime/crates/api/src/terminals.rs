//! The person's own terminals, of the `launches` area (packages/runtime/src/api/launches.ts): opened, listed, read as they
//! print, typed into, sized and closed. Each is a shell on the computer the workspace is on, whichever window opens it.

use althar_kit::errors::{ErrorCode, Gone};
use althar_rt_place::launches::terminals::{self, Chunk, ToOpen, wire_of};
use althar_wire::generated::{
    AttachTerminalPayload, CloseTerminalPayload, ListTerminalsPayload, OpenTerminalPayload,
    ResizeTerminalPayload, ShownTerminal, TerminalChunk, TerminalChunkData, TerminalChunkExit,
    WriteTerminalPayload,
};
use althar_wire::server::{Answered, Failure};
use futures_util::Stream;
use futures_util::stream;

use crate::Asked;
use crate::commanded::Commanded;
use crate::errors::{act_failed, coded};

/// How many characters a terminal is wide or high, which the contract holds well within this.
fn size(asked: i64) -> u16 {
    u16::try_from(asked).unwrap_or(u16::MAX)
}

/// `OpenTerminal`.
pub async fn open_terminal(asked: Commanded<OpenTerminalPayload>) -> Answered<ShownTerminal> {
    let failed = asked.failed();
    let OpenTerminalPayload {
        id,
        project_id,
        task_id,
        launch_id,
        cols,
        rows,
        ..
    } = asked.payload;
    let opened = asked.services.terminals.open(ToOpen {
        id,
        project_id,
        task_id,
        launch_id,
        cols: size(cols),
        rows: size(rows),
    });
    Ok(wire_of(&opened.await.map_err(failed)?))
}

/// `ListTerminals`.
pub async fn list_terminals(
    (services, _, payload): Asked<ListTerminalsPayload>,
) -> Answered<Vec<ShownTerminal>> {
    let all = services.terminals.of_project(&payload.project_id);
    Ok(all.iter().map(wire_of).collect())
}

fn chunk_of(chunk: Chunk) -> TerminalChunk {
    match chunk {
        Chunk::Printed(data) => TerminalChunk::Data(TerminalChunkData {
            data,
            ..Default::default()
        }),
        Chunk::Ended(code) => TerminalChunk::Exit(TerminalChunkExit {
            code: (code as f64).into(),
            ..Default::default()
        }),
    }
}

/// `AttachTerminal`: what it printed, kept to its end, then each piece as it comes, until it ends or is closed.
pub fn attach_terminal(
    (services, _, payload): Asked<AttachTerminalPayload>,
) -> impl Stream<Item = Answered<Vec<TerminalChunk>>> + Send + 'static {
    let attached = services.terminals.attach(&payload.id);
    // The one way it fails: said by its id, as where a window elsewhere asks.
    let attached = attached.map_err(|_| no_terminal(payload.id));
    stream::try_unfold(Attaching::Begins(attached), |attaching| async move {
        let mut attached = match attaching {
            Attaching::Begins(attached) => attached?,
            Attaching::On(attached) => attached,
        };
        let chunks = attached.next().await;
        Ok(chunks.map(|chunks| {
            let chunks = chunks.into_iter().map(chunk_of).collect();
            (chunks, Attaching::On(attached))
        }))
    })
}

fn no_terminal(id: String) -> Failure {
    let what = Some(Gone::Terminal);
    Failure::Fail(coded(&ErrorCode::NotFound {
        what,
        name: Some(id),
    }))
}

/// A window's reading of one: refused as it begins, where there is none.
enum Attaching {
    Begins(Answered<terminals::Attached>),
    On(terminals::Attached),
}

/// `WriteTerminal`: each key as it is pressed, in the order they came, straight to the shell.
pub fn write_terminal(
    (services, _, payload): Asked<WriteTerminalPayload>,
) -> impl Future<Output = Answered<()>> + Send + 'static {
    let written = services.terminals.write(&payload.id, payload.data);
    async move { written.await.map_err(act_failed("WriteTerminal")) }
}

/// `ResizeTerminal`.
pub fn resize_terminal(
    (services, _, payload): Asked<ResizeTerminalPayload>,
) -> impl Future<Output = Answered<()>> + Send + 'static {
    let (cols, rows) = (size(payload.cols), size(payload.rows));
    let resized = services.terminals.resize(&payload.id, cols, rows);
    async move { resized.await.map_err(act_failed("ResizeTerminal")) }
}

/// `CloseTerminal`.
pub async fn close_terminal(asked: Commanded<CloseTerminalPayload>) -> Answered<()> {
    asked.services.terminals.close(&asked.payload.id);
    Ok(())
}
