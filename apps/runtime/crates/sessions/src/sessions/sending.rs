//! What is said to a thread, before a turn says it to its agent (`send`, `takeBack`, `noteQueued` and `releaseHeld`,
//! packages/runtime/src/sessions/{sessions,turns/turns}.ts): accepted once, in its place in the thread's line, and there
//! until a turn takes it, or the person takes it back.

use std::sync::Arc;

use althar_domain::{AggregateType, ArtifactKind, Sensitivity, kinds};
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, Fact, Writing, fields, set};
use althar_rt_place::policy::answers::answer_queued;
use althar_rt_store::artifacts::{About, Put, Subject, record};
use althar_rt_store::canvas_comments::{Sending, SentComment, keep_comments};
use althar_rt_store::follow_ups::{End, PersonSaid};
use althar_rt_store::items::{At, Links, add_linked};
use althar_rt_store::live::LiveEvent;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError, content};
use serde::{Deserialize, Serialize};

use super::Core;
use super::loading::in_live_project;
use super::running::Said;
use crate::briefs::compact::COMPACT;
use crate::input::files::{InputFile, kept_id};
use crate::input::images::InputImage;
use crate::input::line_comments::{KeptLineComment, with_line_comments};
use crate::state::prompt::Disposition;

/// Whose words a message is, as the connection it came over says (`MessageSender`): never what it says of itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Sender {
    /// Althar's own, or what another task's lead or the coordinator passes on.
    #[default]
    Internal,
    /// The person's window on this computer.
    Window,
    /// The person's window on another, or a phone's one call.
    PairedDevice {
        device_id: String,
        approver_id: Option<String>,
        challenge_id: Option<String>,
    },
    /// The socket tools and scripts come over.
    Socket,
}

impl Sender {
    /// As the message keeps its kind.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Internal => "internal",
            Self::Window => "window",
            Self::PairedDevice { .. } => "paired_device",
            Self::Socket => "socket",
        }
    }

    /// Whether it is the person: their window, or their paired device. A socket's message goes on its own.
    pub fn is_the_person(&self) -> bool {
        matches!(self, Self::Window | Self::PairedDevice { .. })
    }

    /// As it is kept with a message that waits.
    pub fn read(kept: &Json) -> Option<Self> {
        let text = |name: &str| kept.text_of(name).map(str::to_owned);
        Some(match kept.text_of("kind")? {
            "window" => Self::Window,
            "paired_device" => Self::PairedDevice {
                device_id: text("deviceId")?,
                approver_id: text("approverId"),
                challenge_id: text("challengeId"),
            },
            "socket" => Self::Socket,
            _ => Self::Internal,
        })
    }

    pub fn json(&self) -> Json {
        match self {
            Self::PairedDevice {
                device_id,
                approver_id,
                challenge_id,
            } => fields! {
                "kind" => self.kind(),
                "deviceId" => device_id.clone(),
                "approverId" if approver_id.clone(),
                "challengeId" if challenge_id.clone(),
            },
            _ => fields! { "kind" => self.kind() },
        }
    }
}

/// A message to a thread.
#[derive(Clone, Debug)]
pub struct Message {
    pub envelope: Envelope,
    pub thread_id: String,
    pub body: String,
    pub disposition: Disposition,
    /// Its images, in the store already.
    pub images: Vec<InputImage>,
    /// Its files, copied already.
    pub files: Vec<InputFile>,
    pub dictated: bool,
    /// Comments on lines of the task's diff: the agent reads them after the words; the thread shows them beside them.
    pub comments: Vec<KeptLineComment>,
    pub canvas_comments: Vec<SentComment>,
    pub sender: Sender,
    /// Althar's news of something that happened, rather than a word of the system's own.
    pub news: bool,
    /// Althar's own words, whoever's command they came with: the thread doesn't show them.
    pub quiet: bool,
    /// Quiet words that wait for the agent's next turn, and start none.
    pub note: bool,
    /// What the coordinator is told that starts one: told as its agent stops, another starts on it. The person's own words do.
    pub wakes: bool,
    /// The question whose answer it tells, by its call, where the agent that asked has gone: a replay leaves the answer to it
    /// while it waits.
    pub answers: Option<String>,
}

impl Message {
    /// A message with nothing beside its words, from Althar itself.
    pub fn of(envelope: Envelope, thread_id: &str, body: &str) -> Self {
        Self {
            envelope,
            thread_id: thread_id.to_owned(),
            body: body.to_owned(),
            disposition: Disposition::AfterCurrent,
            images: Vec::new(),
            files: Vec::new(),
            dictated: false,
            comments: Vec::new(),
            canvas_comments: Vec::new(),
            sender: Sender::Internal,
            news: false,
            quiet: false,
            note: false,
            wakes: false,
            answers: None,
        }
    }

    /// The person's word: what waits on it hears it as they send, not when a turn takes it up.
    fn is_the_persons(&self) -> bool {
        !self.quiet && self.sender.is_the_person()
    }
}

/// A message accepted: its place in the thread's line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Accepted {
    pub input_id: String,
    pub sequence: i64,
}

/// Withdraws an input that waits still, and that no turn has: whether it did.
fn withdraw_input(
    writing: &Writing<'_>,
    project_id: &str,
    input_id: &str,
    by: (&str, Option<&str>),
) -> Result<bool, ActError> {
    let waiting: Option<i64> = writing.read(|connection| {
        first(
            connection,
            "SELECT 1 FROM user_inputs u
            WHERE u.id = ?1 AND u.state = 'queued'
              AND NOT EXISTS (SELECT 1 FROM turn_delivery_inputs di JOIN turn_deliveries d ON d.id = di.delivery_id
                WHERE di.user_input_id = u.id AND d.state = 'pending')",
            [input_id],
            |row| row.get(0),
        )
        .map_err(ActError::from)
    })?;
    if waiting.is_none() {
        return Ok(false);
    }
    let withdrawn = set!("user_inputs"; "state" => "withdrawn".to_owned());
    let revision = writing.change(input_id, &withdrawn)?;
    let kind = "user_input.withdrawn";
    input_fact(writing, project_id, input_id, revision, kind, by)?;
    Ok(true)
}

/// A fact of an input's.
pub(super) fn input_fact(
    writing: &Writing<'_>,
    project_id: &str,
    input_id: &str,
    revision: i64,
    kind: &'static str,
    by: (&str, Option<&str>),
) -> Result<(), ActError> {
    writing.record(&Fact {
        project_id: Some(project_id),
        aggregate_type: AggregateType::UserInput,
        aggregate_id: input_id,
        revision,
        kind,
        payload: fields! {},
        actor_id: by.0,
        command_id: by.1,
    })?;
    Ok(())
}

/// What was held for the person, let go by their own word: their message, their Try again or their switch. It goes next, as
/// theirs; each says so, so every window reads it as on its way again.
pub(super) fn release_held(
    writing: &Writing<'_>,
    thread_id: &str,
    actor_id: &str,
) -> Result<(), ActError> {
    let held: Vec<(String, String)> = writing.read(|connection| {
        let held =
            "SELECT id, project_id FROM user_inputs WHERE thread_id = ?1 AND held_for_person = 1";
        rows(connection, held, [thread_id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .map_err(ActError::from)
    })?;
    for (id, project_id) in held {
        let revision = writing.change(&id, &set!("user_inputs"; "held_for_person" => 0))?;
        let kind = "user_input.released";
        input_fact(writing, &project_id, &id, revision, kind, (actor_id, None))?;
    }
    Ok(())
}

/// A thread's project, where there is such a thread.
pub(super) fn project_of(
    connection: &Connection,
    thread_id: &str,
) -> Result<Option<String>, ReadError> {
    let project = "SELECT project_id FROM threads WHERE id = ?1";
    first(connection, project, [thread_id], |row| row.get(0))
}

/// Whether anything waits in a thread's line for a turn of its own.
pub(super) fn input_waiting(connection: &Connection, thread_id: &str) -> Result<bool, ReadError> {
    let waiting = "SELECT 1 FROM user_inputs WHERE thread_id = ?1 AND state = 'queued' LIMIT 1";
    let waiting: Option<i64> = first(connection, waiting, [thread_id], |row| row.get(0))?;
    Ok(waiting.is_some())
}

impl Message {
    /// Keeps it, in the command's transaction.
    fn accept(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        system_id: &str,
    ) -> Result<Accepted, ActError> {
        // Here, so a removal either came first or sees what was said.
        let sequence: Option<i64> = writing.read(|connection| {
            in_live_project(connection, &self.thread_id)?;
            let next =
                "SELECT coalesce(max(sequence), 0) + 1 FROM user_inputs WHERE thread_id = ?1";
            first(connection, next, [&self.thread_id], |row| row.get(0)).map_err(ActError::from)
        })?;
        let sequence = sequence.unwrap_or(1);
        let input_id = writing.id::<kinds::UserInput>()?;
        let author = match self.quiet {
            true => system_id,
            false => self.envelope.actor_id.as_str(),
        };
        let device = match &self.sender {
            Sender::PairedDevice { device_id, .. } => Some(device_id.clone()),
            _ => None,
        };
        let interrupts = self.disposition == Disposition::InterruptAndContinue;
        let disposition = match interrupts {
            true => "interrupt_and_continue",
            false => "after_current",
        };
        writing.insert(&set!("user_inputs";
            "id" => input_id.clone(),
            "project_id" => project_id.to_owned(),
            "thread_id" => self.thread_id.clone(),
            "sequence" => sequence,
            "command_id" => self.envelope.command_id.clone(),
            "disposition" => disposition.to_owned(),
            // What the agent reads: the person's words, then their comments on the diff, each with its file, lines and code.
            "body" => with_line_comments(&self.body, &self.comments),
            "dictated" => i64::from(self.dictated),
            "sender_kind" => if self.quiet { "internal" } else { self.sender.kind() }.to_owned(),
            "sender_device_id" => device,
            "input_origin" => if self.news { "news" } else { "system" }.to_owned(),
            "author_actor_id" => author.to_owned(),
            "state" => if self.note && self.quiet { "noted" } else { "queued" }.to_owned(),
            "accepted_at" => writing.timestamp()?,
        ))?;
        if let Some(attention_id) = &self.answers {
            answer_queued(writing, attention_id, &input_id)?;
        }
        let pictures = self.keep_images(writing, project_id, &input_id)?;
        if !self.canvas_comments.is_empty() {
            let sending = Sending {
                project_id,
                thread_id: &self.thread_id,
                input_id: &input_id,
                actor_id: &self.envelope.actor_id,
            };
            keep_comments(writing, sending, &self.canvas_comments)?;
        }
        let files = self.keep_files(writing, project_id, &input_id)?;
        if !self.quiet {
            self.show(writing, project_id, &input_id, pictures, files)?;
        }
        let digests: Vec<String> = (self.images.iter())
            .map(|image| image.sha256.clone())
            .collect();
        writing.record(&Fact {
            project_id: Some(project_id),
            aggregate_type: AggregateType::UserInput,
            aggregate_id: &input_id,
            revision: 1,
            kind: match interrupts {
                true => "user_input.interrupt_requested",
                false => "user_input.accepted",
            },
            payload: fields! {
                "disposition" => disposition,
                "sequence" => sequence,
                "images" if (!digests.is_empty()).then_some(digests),
                "files" if (!self.files.is_empty()).then_some(whole(self.files.len())),
                "wakes" if (self.wakes && !self.is_the_persons()).then_some(true),
            },
            actor_id: &self.envelope.actor_id,
            command_id: Some(&self.envelope.command_id),
        })?;
        // The person's own word lets go of what was held for them: it goes with this, as theirs.
        if self.is_the_persons() {
            release_held(writing, &self.thread_id, &self.envelope.actor_id)?;
        }
        Ok(Accepted { input_id, sequence })
    }

    fn about(image: &InputImage, project_id: &str, subject: Subject) -> About {
        About {
            project_id: project_id.to_owned(),
            media_type: image.media_type.to_owned(),
            kind: ArtifactKind::Image,
            // A screenshot can show anything on the screen.
            sensitivity: Sensitivity::MayContainSecrets,
            subject,
        }
    }

    /// Its images, in order, each an artifact the input refers to; their bytes are in the store already. As the item shows
    /// them: as a picture an agent hands back is kept on its item, by what it is and its digest.
    fn keep_images(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        input_id: &str,
    ) -> Result<Vec<Json>, ActError> {
        let mut pictures = Vec::new();
        for (position, image) in (1_i64..).zip(&self.images) {
            let about = Self::about(image, project_id, Subject::InputImage(input_id.to_owned()));
            let artifact_id = record(writing, &put_of(image), &about)?;
            writing.insert(&set!("user_input_images";
                "project_id" => project_id.to_owned(),
                "user_input_id" => input_id.to_owned(),
                "position" => position,
                "artifact_id" => artifact_id.clone(),
            ))?;
            pictures.push(fields! {
                "artifactId" => artifact_id,
                "sha256" => image.sha256.clone(),
                "mediaType" => image.media_type,
                "bytes" => whole(image.size),
                "width" => image.pixels.map(|(width, _)| i64::from(width)),
                "height" => image.pixels.map(|(_, height)| i64::from(height)),
                "name" => image.name.clone(),
            });
        }
        Ok(pictures)
    }

    /// Its files, in order, each by where its copy is; the copies are there already.
    fn keep_files(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        input_id: &str,
    ) -> Result<Vec<Json>, ActError> {
        let mut shown = Vec::new();
        for (position, file) in (1_i64..).zip(&self.files) {
            let kind = if file.folder { "folder" } else { "file" };
            let (bytes, entries) = (whole(file.bytes), file.entries.map(whole));
            writing.insert(&set!("user_input_files";
                "project_id" => project_id.to_owned(),
                "user_input_id" => input_id.to_owned(),
                "position" => position,
                "name" => file.name.clone(),
                "kind" => kind.to_owned(),
                "media_type" => file.media_type.clone(),
                "bytes" => bytes,
                "entries" => entries,
                "path" => file.path.clone(),
            ))?;
            shown.push(fields! {
                "id" => kept_id(input_id, position),
                "name" => file.name.clone(),
                "kind" => kind.to_owned(),
                "mediaType" => file.media_type.clone(),
                "bytes" => bytes,
                "entries" => entries,
                "path" => file.path.clone(),
            });
        }
        Ok(shown)
    }

    /// Shows it in the thread.
    fn show(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        input_id: &str,
        pictures: Vec<Json>,
        files: Vec<Json>,
    ) -> Result<(), ActError> {
        let comments: Vec<Json> = self.comments.iter().map(KeptLineComment::json).collect();
        let some = |list: Vec<Json>| (!list.is_empty()).then_some(Json::List(list));
        let said = content! { UserMessage;
            "text" => self.body.clone(),
            "sender" => self.sender.json(),
            "pictures" if some(pictures),
            "files" if some(files),
            "comments" if some(comments),
        };
        let links = Links {
            user_input_id: Some(input_id.to_owned()),
            ..Links::default()
        };
        let item = add_linked(writing, &At::of(project_id, &self.thread_id), &said, links)?;
        // The item names them too, so it is one of what refers to them.
        for image in &self.images {
            let about = Self::about(image, project_id, Subject::ItemPicture(item.id.clone()));
            record(writing, &put_of(image), &about)?;
        }
        Ok(())
    }
}

/// A count as the record keeps it.
fn whole(count: impl TryInto<i64>) -> i64 {
    count.try_into().unwrap_or(i64::MAX)
}

fn put_of(image: &InputImage) -> Put {
    Put {
        sha256: image.sha256.clone(),
        size: image.size,
    }
}

impl Core {
    /// Accepts a message, once: its place in the thread's line. A turn takes it as the burst it is in is over: now, or
    /// behind what is under way (`placement`).
    pub(super) async fn send(self: &Arc<Self>, message: Message) -> Result<Accepted, ActError> {
        let thread_id = message.thread_id.clone();
        self.may_run.may_run(&thread_id).await?;
        self.batches.hold(&thread_id, self.accepts(message)).await
    }

    async fn accepts(self: &Arc<Self>, message: Message) -> Result<Accepted, ActError> {
        let thread_id = message.thread_id.clone();
        // An undo under way takes the thread back first: what is said waits for it.
        let undoing = super::locked(&self.undoing).get(&thread_id).cloned();
        if let Some(over) = undoing {
            over.wait().await;
        }
        let thread = thread_id.clone();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            project_of(connection, &thread)
        });
        let Some(project_id) = read.await? else {
            return Err(ActError::not_found("thread", thread_id));
        };
        let theirs = message.is_the_persons();
        let starts = theirs || message.wakes;
        let (system_id, follow_ups) = (self.instance.system_id.clone(), self.follow_ups.clone());
        let kept = self.ledger.write(None, move |writing| {
            let mut newly = false;
            let accepted = writing.once(&message.envelope, Some(&project_id), || {
                newly = true;
                message.accept(writing, &project_id, &system_id)
            })?;
            // What follows from it is owed with it: a launch that stops before it is done leaves it to the next.
            let said = PersonSaid {
                thread_id: message.thread_id.clone(),
                input_id: accepted.input_id.clone(),
            };
            let owed = match newly && theirs {
                true => Some((
                    follow_ups.owe(writing, &project_id, End::PersonSaid(said.clone()))?,
                    said,
                )),
                false => None,
            };
            Ok::<_, ActError>((accepted, newly, owed))
        });
        let (accepted, newly, owed) = kept.await?;
        // Only a newly accepted message can resume a held turn or answer a wait.
        if !newly {
            return Ok(accepted);
        }
        // In one step with whether its session still has the thread, which ending it takes away: it answers for what is said by
        // then (`starts_on_what_was_said`).
        let on = self.running();
        if let Some(running) = on.get(&thread_id) {
            let mut now = running.now();
            now.last.touched_at = self.now();
            if starts {
                now.said = Some(Said {
                    stops: self.calls.stops(&thread_id),
                    stopping: now.stopping || now.leaving,
                });
            }
            // What was held for them goes with the person's word; a socket's message lets nothing go.
            if theirs {
                now.words_came();
            }
        }
        if let Some((owed, said)) = owed {
            self.follow_ups.release(owed);
            self.live.tell(LiveEvent::PersonSaid(said));
        }
        Ok(accepted)
    }

    /// Asks the agent on a thread to compact its context, once: a turn of its own, in its place in the line.
    pub(super) async fn compact(
        self: &Arc<Self>,
        envelope: Envelope,
        thread_id: &str,
    ) -> Result<(), ActError> {
        if self.on(thread_id).is_none() {
            return Err(ActError::not_found("agent on the thread", thread_id));
        }
        let asked = Message {
            quiet: true,
            ..Message::of(envelope, thread_id, COMPACT)
        };
        self.send(asked).await.map(drop)
    }

    /// Takes a message back, while it waits: not once a turn has it. A turn takes its input in a transaction that checks it
    /// still waits, and this one checks no turn has it, so the two can't both have it.
    pub(super) async fn take_back(
        &self,
        envelope: Envelope,
        item_id: &str,
    ) -> Result<(), ActError> {
        let item = item_id.to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            first(
                connection,
                "SELECT user_input_id, project_id FROM thread_items WHERE id = ?1 AND user_input_id IS NOT NULL",
                [&item],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
        });
        let Some((input_id, project_id)) = read.await? else {
            return Err(ActError::not_found("thread item", item_id));
        };
        let taken = self.ledger.write(None, move |writing| {
            writing.once(&envelope, Some(&project_id), || {
                let by = (
                    envelope.actor_id.as_str(),
                    Some(envelope.command_id.as_str()),
                );
                match withdraw_input(writing, &project_id, &input_id, by)? {
                    true => Ok(()),
                    false => Err(ErrorCode::AlreadyDelivered.into()),
                }
            })
        });
        taken.await
    }

    /// Takes back what was said with something that didn't happen, whose answer gives it back to who said it.
    pub(super) async fn unsay(&self, project_id: &str, input_id: &str) {
        let (project, input) = (project_id.to_owned(), input_id.to_owned());
        let system = self.instance.system_id.clone();
        let taken: Result<bool, ActError> = self
            .ledger
            .write(None, move |writing| {
                withdraw_input(writing, &project, &input, (&system, None))
            })
            .await;
        if let Err(error) = taken {
            tracing::warn!(%error, "Could not take back what was said with a switch that failed");
        }
    }

    /// What Althar said to a thread that waits starts no turn of its own any more: it is read with the next one, whatever
    /// starts it. How many there were.
    pub(super) async fn note_queued(&self, thread_id: &str) -> Result<usize, ActError> {
        let (thread, system) = (thread_id.to_owned(), self.instance.system_id.clone());
        let noted = self.ledger.write(None, move |writing| {
            let waiting: Vec<(String, String)> = writing.read(|connection| {
                rows(
                    connection,
                    "SELECT i.id, i.project_id FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
                    WHERE i.thread_id = ?1 AND i.state = 'queued' AND a.kind <> 'person' AND i.body <> ?2",
                    [thread.as_str(), COMPACT],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(ActError::from)
            })?;
            for (id, project_id) in &waiting {
                let noted = set!("user_inputs"; "state" => "noted".to_owned());
                let revision = writing.change(id, &noted)?;
                let kind = "user_input.noted";
                input_fact(writing, project_id, id, revision, kind, (&system, None))?;
            }
            Ok::<_, ActError>(waiting.len())
        });
        noted.await
    }
}
