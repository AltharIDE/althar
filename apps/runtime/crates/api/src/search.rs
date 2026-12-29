//! The `search` area's reads (packages/runtime/src/api/search.ts): what may be found, the files a thread names, and what a
//! task changed. Each reads where to look from the record, then git and the disk once the reader is given back.

use althar_rt_place::worktrees::code::{read_code as code_of, read_code_image};
use althar_rt_place::worktrees::line_comments::comments_rows;
use althar_rt_place::worktrees::task_findings::findings_rows;
use althar_rt_read::code::{self, code_found, code_roots, diff_of, files_in, said_at, works};
use althar_rt_read::documents::{self, SAID_KEPT};
use althar_rt_read::worktrees::worktrees_of;
use althar_rt_store::Lane;
use althar_wire::generated::{
    CodeText, FileDiff, FindCodePayload, FindCodeSuccess, GetFileDiffPayload,
    GetLineCommentsPayload, GetSearchDocumentsPayload, GetSearchFilesPayload,
    GetSearchFilesSuccess, GetTaskFindingsPayload, ReadCodePayload, SearchDocuments, TaskFindings,
    TaskLineComments,
};
use althar_wire::server::Answered;

use crate::errors::read_failed;
use crate::{Asked, lane};

/// `GetSearchDocuments`: a page of all that may be found, or what is typed looked for in the index.
pub async fn get_search_documents(
    (services, _, payload): Asked<GetSearchDocumentsPayload>,
) -> Answered<SearchDocuments> {
    let queries = &services.queries;
    let found = match payload.search {
        None => {
            let after = payload.after.unwrap_or_default();
            documents::page(queries, &after, SAID_KEPT).await
        }
        Some(typed) => {
            let found = queries.read(Lane::Background, move |connection, reading| {
                documents::find(connection, reading.clock.now_millis(), typed)
            });
            found.await
        }
    };
    found.map_err(read_failed("GetSearchDocuments"))
}

/// `GetSearchFiles`.
pub async fn get_search_files(
    (services, caller, payload): Asked<GetSearchFilesPayload>,
) -> Answered<GetSearchFilesSuccess> {
    let queries = &services.queries;
    let found = queries.read(lane(&caller), move |connection, reading| {
        works(connection, reading, &payload.thread_id)
    });
    let failed = read_failed("GetSearchFiles");
    let works = found.await.map_err(&failed)?;
    let place = code_roots(&queries.git, works).await;
    let files = files_in(&queries.git, &place).await.map_err(failed)?;
    Ok(GetSearchFilesSuccess {
        files,
        extra: Default::default(),
    })
}

/// `GetLineComments`.
pub async fn get_line_comments(
    (services, caller, payload): Asked<GetLineCommentsPayload>,
) -> Answered<TaskLineComments> {
    let queries = &services.queries;
    let found = queries.read(lane(&caller), move |connection, reading| {
        let worktrees = worktrees_of(connection, &reading.instance, &payload.task_id)?;
        Ok((worktrees, comments_rows(connection, &payload.task_id)?))
    });
    let (worktrees, sent) = found.await.map_err(read_failed("GetLineComments"))?;
    Ok(code::line_comments(&queries.git, worktrees, sent).await)
}

/// `FindCode`.
pub async fn find_code(
    (services, caller, payload): Asked<FindCodePayload>,
) -> Answered<FindCodeSuccess> {
    let FindCodePayload {
        thread_id,
        messages,
        ..
    } = payload;
    let queries = &services.queries;
    let found = queries.read(lane(&caller), move |connection, reading| {
        let works = works(connection, reading, &thread_id)?;
        let said = said_at(connection, &works, &thread_id, &messages)?;
        Ok((works, said, messages))
    });
    let (works, said, messages) = found.await.map_err(read_failed("FindCode"))?;
    Ok(code_found(&queries.git, works, &said, messages).await)
}

/// `ReadCode`: a file as text, or a picture whole.
pub async fn read_code((services, caller, payload): Asked<ReadCodePayload>) -> Answered<CodeText> {
    let ReadCodePayload {
        thread_id,
        path,
        commit,
        line,
        image,
        ..
    } = payload;
    let queries = &services.queries;
    let found = queries.read(lane(&caller), move |connection, reading| {
        works(connection, reading, &thread_id)
    });
    let works = found.await.map_err(read_failed("ReadCode"))?;
    let (git, place) = (&queries.git, code_roots(&queries.git, works).await);
    let read = if image == Some(true) {
        read_code_image(git, &place, &path).await
    } else {
        code_of(git, &place, &path, commit.as_deref(), line).await
    };
    read.map_err(read_failed("ReadCode"))
}

/// `GetFileDiff`.
pub async fn get_file_diff(
    (services, caller, payload): Asked<GetFileDiffPayload>,
) -> Answered<FileDiff> {
    let GetFileDiffPayload {
        task_id,
        path,
        untouched,
        ..
    } = payload;
    let queries = &services.queries;
    let of = task_id.clone();
    let found = queries.read(lane(&caller), move |connection, reading| {
        worktrees_of(connection, &reading.instance, &of)
    });
    let failed = read_failed("GetFileDiff");
    let worktrees = found.await.map_err(&failed)?;
    let untouched = untouched == Some(true);
    let diff = diff_of(&queries.git, &worktrees, &task_id, &path, untouched);
    diff.await.map_err(failed)
}

/// `GetTaskFindings`.
pub async fn get_task_findings(
    (services, caller, payload): Asked<GetTaskFindingsPayload>,
) -> Answered<TaskFindings> {
    let queries = &services.queries;
    let found = queries.read(lane(&caller), move |connection, reading| {
        let GetTaskFindingsPayload {
            task_id, review, ..
        } = &payload;
        let worktrees = worktrees_of(connection, &reading.instance, task_id)?;
        let found = findings_rows(connection, task_id, review.as_deref())?;
        Ok((worktrees, found))
    });
    let failed = read_failed("GetTaskFindings");
    let (worktrees, found) = found.await.map_err(&failed)?;
    let placed = code::findings(&queries.git, worktrees, found);
    placed.await.map_err(failed)
}
