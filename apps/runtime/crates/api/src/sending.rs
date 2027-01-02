//! What the person says to a thread, of the `threads` area (`Send` and `TakeBack`, packages/runtime/src/api/threads.ts): a
//! message with its images, its files and its comments on a diff or a canvas, accepted in its place in the thread's line, and one
//! taken back while it waits; and what they say to the agent they hand a thread to (`SwitchAgent`, api/models.ts).
//!
//! What is said to a project's coordinator starts it where none runs; a task kept for later is back as it is written to.
//! What is said to a task's reviewers and helpers is refused before anything of it is kept, as none of them run here yet.

use althar_record::json::{Json, sha256_hex};
use althar_record::{Cause, Envelope, fields};
use althar_rt_read::code::comments_made_on;
use althar_rt_sessions::input::files::{InputFile, SentFile as File};
use althar_rt_sessions::input::images::{
    ImageSource, InputImage, SentImage as Picture, keep_images,
};
use althar_rt_sessions::input::line_comments::KeptLineComment;
use althar_rt_sessions::sessions::Asked;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::{Message, Sender};
use althar_rt_sessions::sessions::switching::Switch;
use althar_rt_sessions::state::prompt::Disposition;
use althar_rt_store::canvas_comments::SentComment;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};
use althar_wire::generated::{
    CanvasAnchor, ClientIdentity, ClientRole, Disposition as WireDisposition, LineComment,
    SendPayload, SentCanvasComment, SentFile, SentImage, SwitchAgentPayload, TakeBackPayload,
};
use althar_wire::server::Answered;
use serde::Serialize;

use crate::Services;
use crate::commanded::Commanded;
use crate::errors::still_open;
use crate::goals::said_goal;
use crate::sessions::session_failed;

/// Whose words they are, as their connection was taken.
pub(crate) fn sender(identity: &ClientIdentity) -> Sender {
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

/// The comments sent with a message on a task's diff, each with the files as they are now, so a commit since can be told to
/// change their lines.
async fn comments_kept(
    services: &Services,
    thread_id: &str,
    comments: &[LineComment],
) -> Result<Vec<KeptLineComment>, ActError> {
    if comments.is_empty() {
        return Ok(Vec::new());
    }
    let paths: Vec<&str> = comments.iter().map(|one| one.path.as_str()).collect();
    let made = comments_made_on(&services.queries, thread_id, &paths).await?;
    let kept = comments
        .iter()
        .zip(made)
        .map(|(comment, made)| KeptLineComment {
            comment: comment.clone(),
            tree: made.tree,
            head: made.head,
        });
    Ok(kept.collect())
}

/// Something of a call's as the record keeps it.
fn as_sent(of: &impl Serialize) -> Json {
    let text = serde_json::to_string(of).unwrap_or_default();
    Json::parse(&text).unwrap_or(Json::Null)
}

/// Where a comment points, its fields in the contract's order, as the TypeScript keeps them.
fn anchored(anchor: &CanvasAnchor) -> Json {
    match anchor {
        CanvasAnchor::Whole(_) => fields! { "kind" => "whole" },
        CanvasAnchor::Passage(at) => fields! {
            "kind" => "passage",
            "text" => at.text.as_str(),
            "heading" => at.heading.clone(),
        },
        CanvasAnchor::Area(at) => fields! {
            "kind" => "area",
            "x" => f64::from(at.x),
            "y" => f64::from(at.y),
            "width" => f64::from(at.width),
            "height" => f64::from(at.height),
        },
        CanvasAnchor::Element(at) => fields! {
            "kind" => "element",
            "selector" => at.selector.as_str(),
            "label" => at.label.as_str(),
            "text" => at.text.as_str(),
            "page" if at.page.clone(),
            "board" if at.board.clone(),
        },
    }
}

fn canvas_comment(comment: &SentCanvasComment) -> SentComment {
    SentComment {
        canvas_id: comment.canvas_id.clone(),
        version: comment.version.0 as i64,
        anchor: anchored(&comment.anchor),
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

/// Refused, before anything of it is kept, while another process has a conversation brought into the thread open: the window
/// puts the message back in the composer, and the person sends it again once it is closed.
async fn closed_elsewhere(services: &Services, thread_id: &str) -> Answered<()> {
    match services.elsewhere.open_elsewhere(thread_id).await {
        None => Ok(()),
        Some(agent) => Err(still_open(agent)),
    }
}

async fn sending(asked: Commanded<SendPayload>) -> Answered<()> {
    let services = &asked.services;
    let given = &asked.payload;
    let thread_id = given.thread_id.as_str();
    if said_goal(&asked).await.map_err(asked.failed())? {
        return Ok(());
    }
    closed_elsewhere(services, thread_id).await?;
    // Asked before anything of it is kept.
    (services.sessions.may_run(thread_id).await).map_err(asked.failed())?;
    let words = Words {
        thread_id,
        body: &given.body,
        disposition: match given.disposition {
            WireDisposition::InterruptAndContinue => Disposition::InterruptAndContinue,
            WireDisposition::AfterCurrent => Disposition::AfterCurrent,
        },
        images: given.images.as_deref(),
        files: given.files.as_deref(),
        dictated: given.dictated == Some(true),
        comments: given.comments.as_deref().unwrap_or_default(),
        canvas_comments: given.canvas_comments.as_deref().unwrap_or_default(),
    };
    let message = words.said(&asked, asked.command_id.clone()).await;
    let by = asked.cause();
    let said = say(services, by, message.map_err(asked.failed())?).await;
    said.map_err(session_failed(services, asked.caller.rules.tag))?;
    // Links in what the person said unfurl on their message, without holding up the reply.
    services.connections.unfurl_input(&asked.command_id);
    Ok(())
}

/// Says it to whom the thread is with.
async fn say(services: &Services, by: Cause, message: Message) -> Result<(), SessionError> {
    let with = threads_with(services, &message.thread_id).await?;
    match with {
        Some((kind, _)) if kind == "coordinator" => services.coordinator.say(message).await,
        // Written to again, a task kept for later is back: what its lead does next ends in Needs you.
        Some((_, Some(task_id))) => {
            let sent = async { Ok(services.sessions.send(message).await.map(drop)?) };
            (services.checkouts.course())
                .written_to(by, &task_id, sent)
                .await
        }
        _ => Ok(services.sessions.send(message).await.map(drop)?),
    }
}

/// A thread's kind, and the task it is the lead's of.
async fn threads_with(
    services: &Services,
    thread_id: &str,
) -> Result<Option<(String, Option<String>)>, ActError> {
    let id = thread_id.to_owned();
    let read = services
        .queries
        .read(Lane::Interactive, move |connection, _| {
            let sql =
                "SELECT kind, CASE WHEN kind = 'task' THEN task_id END FROM threads WHERE id = ?1";
            first(connection, sql, [&id], |row| Ok((row.get(0)?, row.get(1)?)))
        });
    Ok(read.await?)
}

/// What the person says to a thread, as a call has it.
struct Words<'a> {
    thread_id: &'a str,
    body: &'a str,
    disposition: Disposition,
    images: Option<&'a [SentImage]>,
    files: Option<&'a [SentFile]>,
    dictated: bool,
    /// Its comments on the task's diff.
    comments: &'a [LineComment],
    canvas_comments: &'a [SentCanvasComment],
}

impl Words<'_> {
    /// The message it is, under a command of its own. Its images and files are read, checked and kept first, outside the
    /// command's transaction: one that can't be sent refuses the message.
    async fn said<P>(&self, asked: &Commanded<P>, command_id: String) -> Result<Message, ActError> {
        let (services, thread_id) = (&asked.services, self.thread_id);
        let images = images_kept(services, thread_id, self.images).await?;
        let files = files_copied(services, thread_id, self.files).await?;
        let comments = comments_kept(services, thread_id, self.comments).await?;
        let digests: Vec<Json> = (images.iter())
            .map(|image| Json::from(image.sha256.as_str()))
            .collect();
        // The command says its images by their digests, never their bytes, and how many files and comments, never their
        // paths.
        let payload = fields! {
            "threadId" => thread_id,
            "body" => self.body,
            "disposition" => match self.disposition {
                Disposition::InterruptAndContinue => WireDisposition::InterruptAndContinue.as_str(),
                Disposition::AfterCurrent => WireDisposition::AfterCurrent.as_str(),
            },
            "images" if (!digests.is_empty()).then_some(digests),
            "files" if (!files.is_empty()).then_some(files.len() as i64),
            "comments" if (!comments.is_empty()).then_some(comments.len() as i64),
            "dictated" if self.dictated.then_some(true),
            "canvasComments" if (!self.canvas_comments.is_empty()).then(|| as_sent(&self.canvas_comments)),
        };
        let envelope = Envelope {
            command_id,
            ..asked.envelope("thread.send", payload)
        };
        Ok(Message {
            disposition: self.disposition,
            images,
            files,
            dictated: self.dictated,
            comments,
            canvas_comments: self.canvas_comments.iter().map(canvas_comment).collect(),
            sender: sender(&asked.caller.identity),
            ..Message::of(envelope, thread_id, self.body)
        })
    }
}

/// `SwitchAgent`: the thread handed to another agent, with what the person says to it.
pub async fn switch_agent(asked: Commanded<SwitchAgentPayload>) -> Answered<String> {
    let services = &asked.services;
    let given = &asked.payload;
    let thread_id = given.thread_id.as_str();
    // Handed over with words, it waits as a send does.
    if given.body.is_some() {
        closed_elsewhere(services, thread_id).await?;
    }
    // Asked before anything of it is kept.
    (services.sessions.may_run(thread_id).await).map_err(asked.failed())?;
    let message = match &given.body {
        None => None,
        Some(body) => {
            let words = Words {
                thread_id,
                body,
                disposition: Disposition::AfterCurrent,
                images: given.images.as_deref(),
                files: given.files.as_deref(),
                dictated: given.dictated == Some(true),
                comments: given.comments.as_deref().unwrap_or_default(),
                canvas_comments: &[],
            };
            // Under a command of its own, made of the switch's: a retry of the switch is a retry of it too.
            let once = sha256_hex(&format!("{}\0said", asked.command_id));
            let said = words.said(&asked, format!("cmd_{}", &once[..32])).await;
            Some(said.map_err(asked.failed())?)
        }
    };
    let said_by = message
        .as_ref()
        .map(|said| said.envelope.command_id.clone());
    let switched = services.sessions.switch_agent(Switch {
        asked: Asked {
            thread_id: thread_id.to_owned(),
            agent_id: given.agent_id.clone(),
            model: given.model.clone(),
            effort: given.effort.clone(),
            account_id: None,
        },
        message,
        by_person: sender(&asked.caller.identity).is_the_person(),
        ..Switch::default()
    });
    let with = match &said_by {
        Some(_) => threads_with(services, thread_id).await,
        None => Ok(None),
    };
    // Written to again with the switch, a task kept for later is back, as when it is sent on its own.
    let session = match with.map_err(asked.failed())? {
        Some((_, Some(task_id))) => {
            let course = services.checkouts.course();
            let by = asked.cause();
            course.written_to(by, &task_id, switched).await
        }
        _ => switched.await,
    };
    let session = session.map_err(session_failed(services, asked.caller.rules.tag))?;
    if let Some(command_id) = said_by {
        services.connections.unfurl_input(&command_id);
    }
    Ok(session)
}

/// `TakeBack`.
pub async fn take_back(asked: Commanded<TakeBackPayload>) -> Answered<()> {
    let item_id = asked.payload.item_id.as_str();
    let said = asked.envelope("thread.take_back", fields! { "itemId" => item_id });
    let taken = asked.services.sessions.take_back(said, item_id);
    taken.await.map_err(asked.failed())
}
