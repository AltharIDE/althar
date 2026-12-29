//! What the person says to a thread, of the `threads` area (`Send` and `TakeBack`, packages/runtime/src/api/threads.ts): a
//! message with its images, its files and its comments on a canvas, accepted in its place in the thread's line, and one
//! taken back while it waits.
//!
//! So far to a project's coordinator, which it starts where none runs. What is said to a task's agents is refused before
//! anything of it is kept, as nothing here follows what comes of their turns yet.

use althar_record::fields;
use althar_record::json::Json;
use althar_rt_sessions::input::files::{InputFile, SentFile as File};
use althar_rt_sessions::input::images::{
    ImageSource, InputImage, SentImage as Picture, keep_images,
};
use althar_rt_sessions::sessions::sending::{Message, Sender};
use althar_rt_sessions::state::prompt::Disposition;
use althar_rt_store::canvas_comments::SentComment;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};
use althar_wire::generated::{
    ClientIdentity, ClientRole, Disposition as WireDisposition, SendPayload, SentCanvasComment,
    SentFile, SentImage, TakeBackPayload,
};
use althar_wire::server::Answered;
use serde::Serialize;

use crate::Services;
use crate::commanded::Commanded;
use crate::sessions::session_failed;

/// Whose words they are, as their connection was taken.
fn sender(identity: &ClientIdentity) -> Sender {
    match identity.role {
        ClientRole::Window => Sender::Window,
        ClientRole::PairedDevice => Sender::PairedDevice {
            device_id: identity.device_id.clone(),
            approver_id: None,
            challenge_id: None,
        },
        ClientRole::Internal => Sender::Internal,
        ClientRole::Socket => Sender::Socket,
    }
}

/// The images sent with a message, read, checked and kept.
async fn images_kept(
    services: &Services,
    thread_id: &str,
    images: Option<&[SentImage]>,
) -> Result<Vec<InputImage>, ActError> {
    let sent = images.unwrap_or_default().iter().map(|image| match image {
        SentImage::Data(image) => Picture {
            source: ImageSource::Data(image.data.clone()),
            name: image.name.clone(),
        },
        SentImage::Digest(image) => Picture {
            source: ImageSource::Digest(image.digest.clone()),
            name: image.name.clone(),
        },
    });
    let sent: Vec<Picture> = sent.collect();
    if sent.is_empty() {
        return Ok(Vec::new());
    }
    let id = thread_id.to_owned();
    let read = (services.queries).read(Lane::Interactive, move |connection, _| {
        let project = "SELECT project_id FROM threads WHERE id = ?1";
        let project = first(connection, project, [&id], |row| row.get::<_, String>(0))?;
        project.ok_or_else(|| ReadError::not_found("thread", &id))
    });
    let project_id = read.await?;
    let reads = services.queries.reads();
    let artifacts = &services.queries.reading.config.artifacts;
    keep_images(reads, artifacts, &project_id, sent).await
}

/// The files sent with a message, measured and copied where its agent reads.
async fn files_copied(
    services: &Services,
    thread_id: &str,
    files: Option<&[SentFile]>,
) -> Result<Vec<InputFile>, ActError> {
    let sent = files.unwrap_or_default().iter().map(|file| match file {
        SentFile::Grant(file) => File::Grant(file.grant.clone()),
        SentFile::Kept(file) => File::Kept(file.kept.clone()),
    });
    let files = services.sessions.files();
    files.keep(thread_id, sent.collect()).await
}

/// Something of a call's as the record keeps it.
fn as_sent(of: &impl Serialize) -> Json {
    let text = serde_json::to_string(of).unwrap_or_default();
    Json::parse(&text).unwrap_or(Json::Null)
}

fn canvas_comment(comment: &SentCanvasComment) -> SentComment {
    SentComment {
        canvas_id: comment.canvas_id.clone(),
        version: comment.version.0 as i64,
        anchor: as_sent(&comment.anchor),
        body: comment.body.clone(),
    }
}

/// `Send`.
pub async fn send(asked: Commanded<SendPayload>) -> Answered<()> {
    let sessions = asked.services.sessions.clone();
    let thread_id = asked.payload.thread_id.clone();
    // In the order it was sent, however long what it carries takes to be kept.
    sessions.accepting(&thread_id, sending(asked)).await
}

async fn sending(asked: Commanded<SendPayload>) -> Answered<()> {
    let services = &asked.services;
    let given = &asked.payload;
    let thread_id = given.thread_id.as_str();
    let failed = asked.failed();
    // Asked before anything of it is kept.
    (services.sessions.may_run(thread_id).await).map_err(&failed)?;
    if given.comments.as_ref().is_some_and(|all| !all.is_empty()) {
        return Err(failed(ActError::owed("comments on a task's diff")));
    }
    // Its images and files are read, checked and kept first, outside the command's transaction: one that can't be sent
    // refuses the message.
    let images = images_kept(services, thread_id, given.images.as_deref()).await;
    let images = images.map_err(&failed)?;
    let files = files_copied(services, thread_id, given.files.as_deref()).await;
    let files = files.map_err(&failed)?;
    let canvas_comments = given.canvas_comments.as_deref().unwrap_or_default();
    let dictated = given.dictated == Some(true);
    let digests: Vec<Json> = (images.iter())
        .map(|image| Json::from(image.sha256.as_str()))
        .collect();
    // The command says its images by their digests, never their bytes, and how many files, never their paths.
    let payload = fields! {
        "threadId" => thread_id,
        "body" => given.body.as_str(),
        "disposition" => given.disposition.as_str(),
        "images" if (!digests.is_empty()).then_some(digests),
        "files" if (!files.is_empty()).then_some(files.len() as i64),
        "dictated" if dictated.then_some(true),
        "canvasComments" if (!canvas_comments.is_empty()).then(|| as_sent(&canvas_comments)),
    };
    let message = Message {
        disposition: match given.disposition {
            WireDisposition::InterruptAndContinue => Disposition::InterruptAndContinue,
            WireDisposition::AfterCurrent => Disposition::AfterCurrent,
        },
        images,
        files,
        dictated,
        canvas_comments: canvas_comments.iter().map(canvas_comment).collect(),
        sender: sender(&asked.caller.identity),
        ..Message::of(
            asked.envelope("thread.send", payload),
            thread_id,
            &given.body,
        )
    };
    let said = services.coordinator.say(message).await;
    said.map_err(session_failed(services, asked.caller.rules.tag))?;
    // Links in what the person said unfurl on their message, without holding up the reply.
    services.connections.unfurl_input(&asked.command_id);
    Ok(())
}

/// `TakeBack`.
pub async fn take_back(asked: Commanded<TakeBackPayload>) -> Answered<()> {
    let item_id = asked.payload.item_id.as_str();
    let said = asked.envelope("thread.take_back", fields! { "itemId" => item_id });
    let taken = asked.services.sessions.take_back(said, item_id);
    taken.await.map_err(asked.failed())
}
