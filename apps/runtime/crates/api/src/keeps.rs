//! What the person keeps of a project beside its tasks, of the `launches`, `canvases` and `threads` areas
//! (packages/runtime/src/api): how it runs, the artifacts they opened and where those go, and what they show of its chat.

use althar_record::fields;
use althar_rt_coordinator::canvases::{self, saves};
use althar_rt_coordinator::moving::NotMoved;
use althar_rt_place::runnables::{self, Keep};
use althar_rt_store::{Lane, chat_view};
use althar_wire::generated::{
    AnswerTaskAskPayload, ArtifactsPlace, ClearViewPayload, DeleteCanvasPayload,
    DropRunnablePayload, ForgetConversationPayload, GetArtifactsPlacePayload, KeepRunnablePayload,
    KeepRunnableSuccess, OrderRunnablesPayload, SaveCanvasPayload, SeeCanvasPayload,
    SetArtifactsHomePayload, ShowEarlierPayload, StopSavingCanvasPayload, UndoClearViewPayload,
};
use althar_wire::server::{Answered, Failure};

use crate::commanded::{Commanded, act};
use crate::errors::{change_failed, read_failed};
use crate::sessions::session_failed;
use crate::{Asked, Services, lane};

/// `KeepRunnable`.
pub async fn keep_runnable(asked: Commanded<KeepRunnablePayload>) -> Answered<KeepRunnableSuccess> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        let keep = Keep {
            project_id: &given.project_id,
            id: given.id.as_deref(),
            name: given.name.as_deref(),
            command: given.command.as_deref(),
            repository: given.repository.as_deref(),
            task_id: None,
        };
        let actor_id = &asked.caller.identity.actor_id;
        let id = runnables::keep(writing, asked.instance(), actor_id, &keep)?;
        Ok(KeepRunnableSuccess {
            id,
            extra: Default::default(),
        })
    })
    .await
}

/// `DropRunnable`.
pub async fn drop_runnable(asked: Commanded<DropRunnablePayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        let actor_id = &asked.caller.identity.actor_id;
        runnables::drop(writing, actor_id, &given.project_id, &given.id)
    })
    .await
}

/// `OrderRunnables`.
pub async fn order_runnables(asked: Commanded<OrderRunnablesPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        let actor_id = &asked.caller.identity.actor_id;
        runnables::order(writing, actor_id, &given.project_id, &given.ids)
    })
    .await
}

/// `SeeCanvas`.
pub async fn see_canvas(asked: Commanded<SeeCanvasPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        canvases::see(writing, &given.canvas_id, given.version.into())
    })
    .await
}

/// `SetArtifactsHome`.
pub async fn set_artifacts_home(asked: Commanded<SetArtifactsHomePayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        let home = given.home.as_ref();
        canvases::set_home(writing, asked.instance(), &given.project_id, home)
    })
    .await
}

/// `GetArtifactsPlace`.
pub async fn get_artifacts_place(
    (services, caller, payload): Asked<GetArtifactsPlacePayload>,
) -> Answered<ArtifactsPlace> {
    let (reads, projects) = (services.queries.reads(), &services.projects);
    let place = canvases::place(reads, projects, lane(&caller), &payload.project_id).await;
    place.map_err(read_failed("GetArtifactsPlace"))
}

/// `SaveCanvas`: kept and answered at once; the commit follows.
pub async fn save_canvas(asked: Commanded<SaveCanvasPayload>) -> Answered<()> {
    let failed = asked.failed();
    let given = asked.payload;
    let saved = asked.services.canvas_saves.save(saves::Asked {
        canvas_id: given.canvas_id,
        repository_id: given.repository_id,
        path: given.path,
        how: given.how.as_str(),
        follow: given.follow,
        make_home: given.make_home == Some(true),
    });
    saved.await.map_err(failed)
}

/// `StopSavingCanvas`.
pub async fn stop_saving_canvas(asked: Commanded<StopSavingCanvasPayload>) -> Answered<()> {
    let stopped = asked.services.canvas_saves.stop(&asked.payload.canvas_id);
    stopped.await.map_err(asked.failed())
}

/// `DeleteCanvas`: its own chat stops first, so it can't publish it again, and doesn't linger as one still drawing.
pub async fn delete_canvas(asked: Commanded<DeleteCanvasPayload>) -> Answered<()> {
    let of = asked.payload.canvas_id.clone();
    let reads = asked.services.queries.reads();
    let chats = reads.run(Lane::Interactive, move |connection| {
        canvases::chats_of(connection, &of)
    });
    let chats = chats.await.map_err(|error| asked.failed()(error.into()))?;
    let checkouts = &asked.services.checkouts;
    for chat in &chats {
        let said = asked.envelope("task.abandon", fields! { "taskId" => chat.as_str() });
        let abandoned = checkouts.course().abandon(said, chat).await;
        abandoned.map_err(asked.failed())?;
        checkouts.moved();
    }
    act(asked, |writing, asked| {
        canvases::delete(writing, &asked.payload.canvas_id)
    })
    .await
}

/// `ClearView`.
pub async fn clear_view(asked: Commanded<ClearViewPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let thread_id = asked.payload.thread_id.as_str();
        let envelope = asked.envelope("thread.clear_view", fields! { "threadId" => thread_id });
        chat_view::clear(writing, &envelope, thread_id)
    })
    .await
}

/// `ShowEarlier`.
pub async fn show_earlier(asked: Commanded<ShowEarlierPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        let thread_id = given.thread_id.as_str();
        let payload = fields! { "threadId" => thread_id, "open" => given.open };
        let envelope = asked.envelope("thread.show_earlier", payload);
        chat_view::show_earlier(writing, &envelope, thread_id, given.open)
    })
    .await
}

/// `ForgetConversation`: the coordinator's session ends, and its conversation goes.
pub async fn forget_conversation(asked: Commanded<ForgetConversationPayload>) -> Answered<()> {
    let thread_id = asked.payload.thread_id.as_str();
    let payload = fields! { "threadId" => thread_id };
    let envelope = asked.envelope("thread.forget_conversation", payload);
    let forgotten = asked.services.sessions.forget(envelope, thread_id);
    forgotten.await.map_err(asked.failed())
}

/// `AnswerTaskAsk`: the person's answer to the coordinator's card asking to move a task.
pub async fn answer_task_ask(asked: Commanded<AnswerTaskAskPayload>) -> Answered<()> {
    let (services, tag) = (&asked.services, asked.caller.rules.tag);
    let moves = &services.moves;
    let answering = moves.answer(asked.cause(), &asked.payload.item_id, asked.payload.yes);
    Box::pin(answering).await.map_err(not_moved(services, tag))
}

/// Why something wasn't done to a task, as the call that asked it says it.
pub(crate) fn not_moved(services: &Services, tag: &'static str) -> impl Fn(NotMoved) -> Failure {
    move |error| match error {
        NotMoved::Failed(error) => change_failed(tag)(error),
        NotMoved::Session(error) => session_failed(services, tag)(error),
    }
}

/// `UndoClearView`.
pub async fn undo_clear_view(asked: Commanded<UndoClearViewPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let thread_id = asked.payload.thread_id.as_str();
        let payload = fields! { "threadId" => thread_id };
        let envelope = asked.envelope("thread.undo_clear_view", payload);
        chat_view::undo_clear(writing, &envelope, thread_id)
    })
    .await
}
