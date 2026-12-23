//! What waits to go with what the person writes in one composer (the renderer's `shared/composer/useAttachments.ts`):
//! images and files, shown as they are added, taken off, and sent with the message. An image goes as an image to an
//! agent that takes them (its models' `images`); any other file, a folder, or an image for an agent that says it doesn't
//! take them, goes as a file: the host measures and grants it, and the runtime copies it where the agent reads as the
//! message goes (ADR-064). Where the agent hasn't said, images go.
//!
//! Not ported: reading a `File` into an image and asking `Host.attach` for a file's grant are the shell's (the dropped
//! or pasted bytes never reach Rust as a DOM `File`). The composer asks [`Attachments::begin_images`] /
//! [`Attachments::begin_files`] for the chips that show at once, "reading", and gives each its answer when the shell has
//! it ([`Attachments::image_read`], [`Attachments::file_read`]).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use althar_client::{HERE, Workspace};
use althar_contract::{
    AgentModels, AttachedFile, AttachedFileKind, LineComment, Picture, SentCanvasComment, SentFile,
};
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt as _};

use super::drafts::Drafts;
use super::history::{Step, put_back};
use crate::host::{AddedFrom, Hosted, ImageRefused};
use crate::model::{Scope, State};
use crate::shared::items::files::{self, Attached, MESSAGE_FILES_COUNT, meta_of, refused_text};
use crate::shared::items::images::{
    MESSAGE_IMAGES_COUNT, Previews, ReadImage, SentImage, picture_of, picture_url, sent_of,
};

/// The agent a message would go to: its name, and whether it takes images (none where it hasn't said).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receiver {
    pub name: String,
    pub takes: Option<bool>,
}

/// Whether an agent takes images, as its models say; none where it hasn't said, or there is no agent to say.
pub fn takes_images(models: Option<&[AgentModels]>, agent_id: Option<&str>) -> Option<bool> {
    models?
        .iter()
        .find(|agent| Some(agent.agent_id.as_str()) == agent_id)
        .and_then(|agent| agent.images)
}

/// What goes with a message: the images as sent, and as its window copy names them; and the files so.
#[derive(Clone, Default)]
pub struct Outgoing {
    pub sent: Vec<SentImage>,
    pub pictures: Vec<Picture>,
    pub files: Vec<SentFile>,
    /// The files as the window's copy of the message shows them, until the store's arrives.
    pub attached: Vec<AttachedFile>,
    /// Some of its words were dictated, even if edited after: the agent is told so.
    pub dictated: bool,
    /// Comments on lines of the task's diff, sent with it from the Changes view.
    pub comments: Vec<LineComment>,
    /// The person's comments on canvases, kept with the message as it is sent (ADR-104).
    pub canvas_comments: Vec<SentCanvasComment>,
    /// Runs in the window as soon as the runtime accepts the message.
    pub on_accepted: Option<Rc<dyn Fn()>>,
}

/// What a send or a switch carries of a message's images, files, comments and its being dictated: nothing where it has
/// none (the renderer's `sentWith`).
#[derive(Clone, Default, PartialEq)]
pub struct SentWith {
    pub images: Vec<SentImage>,
    pub files: Vec<SentFile>,
    pub dictated: bool,
    pub comments: Vec<LineComment>,
    pub canvas_comments: Vec<SentCanvasComment>,
}

pub fn sent_with(outgoing: Option<&Outgoing>) -> SentWith {
    let Some(outgoing) = outgoing else {
        return SentWith::default();
    };
    SentWith {
        images: outgoing.sent.clone(),
        files: outgoing.files.clone(),
        dictated: outgoing.dictated,
        comments: outgoing.comments.clone(),
        canvas_comments: outgoing.canvas_comments.clone(),
    }
}

/// What a queued message went with, as its item says.
#[derive(Clone, Default)]
pub struct Said {
    pub pictures: Vec<Picture>,
    pub files: Vec<AttachedFile>,
    pub dictated: bool,
    pub comments: Option<Vec<LineComment>>,
}

/// What goes again with a queued message: its images by their digests and its files by their copies, which Althar keeps,
/// and its being dictated.
pub fn outgoing_of(said: &Said) -> Outgoing {
    let kept: Vec<(&Picture, String, String)> = said
        .pictures
        .iter()
        .enumerate()
        .filter_map(|(index, picture)| {
            let digest = picture.digest.clone()?;
            let name = picture
                .name
                .clone()
                .unwrap_or_else(|| words().app.conversation.images.image((index + 1) as f64));
            Some((picture, digest, name))
        })
        .collect();
    Outgoing {
        sent: kept
            .iter()
            .map(|(_, digest, name)| sent_of(None, digest, name))
            .collect(),
        pictures: kept
            .iter()
            .map(|(picture, ..)| (*picture).clone())
            .collect(),
        files: said
            .files
            .iter()
            .map(|file| {
                SentFile::Kept(althar_contract::SentFileKept {
                    kept: file.id.clone(),
                    ..Default::default()
                })
            })
            .collect(),
        attached: said.files.clone(),
        dictated: said.dictated,
        comments: said.comments.clone().unwrap_or_default(),
        ..Default::default()
    }
}

/// An image read: ready to go, with the bytes it goes by (none for one the store keeps already) and how it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadyImage {
    /// In base64, shared: a draft is cloned each time it is read.
    pub data: Option<Rc<str>>,
    pub picture: Picture,
    pub digest: String,
    pub src: String,
}

/// An image waiting in a thread's draft.
#[derive(Clone, Debug, PartialEq)]
pub struct Waiting {
    pub id: String,
    pub name: String,
    /// None while it is read.
    pub ready: Option<ReadyImage>,
}

/// A file measured and granted: as it waits to go and as the window's copy of its message shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadyFile {
    pub sent: SentFile,
    pub attached: AttachedFile,
}

/// A file or folder waiting in a thread's draft.
#[derive(Clone, Debug, PartialEq)]
pub struct WaitingFile {
    pub id: String,
    pub name: String,
    /// None while the host measures it.
    pub ready: Option<ReadyFile>,
}

trait Chip: Clone + 'static {
    fn id(&self) -> &str;
    fn reading(&self) -> bool;
}

impl Chip for Waiting {
    fn id(&self) -> &str {
        &self.id
    }
    fn reading(&self) -> bool {
        self.ready.is_none()
    }
}

impl Chip for WaitingFile {
    fn id(&self) -> &str {
        &self.id
    }
    fn reading(&self) -> bool {
        self.ready.is_none()
    }
}

/// An image chip as the composer draws it.
// kit: composer/ComposerImage once ported.
#[derive(Clone, Debug, PartialEq)]
pub struct ComposerImage {
    pub id: String,
    pub name: String,
    pub reading: bool,
    pub src: Option<String>,
}

/// A file chip as the composer draws it.
// kit: composer/ComposerFile once ported.
#[derive(Clone, Debug, PartialEq)]
pub struct ComposerFile {
    pub id: String,
    pub name: String,
    pub reading: bool,
    pub meta: Option<String>,
    pub folder: bool,
}

/// What the composer takes of its attachments, for the agent the message would go to.
#[derive(Clone, Debug, PartialEq)]
pub struct AttachmentProps {
    pub images: Vec<ComposerImage>,
    pub files: Vec<ComposerFile>,
    pub file_note: Option<String>,
}

/// What a file main measured and granted, as it waits to go.
fn ready_of(grant: &str, name: &str, folder: bool, bytes: f64, entries: Option<f64>) -> ReadyFile {
    ReadyFile {
        sent: SentFile::Grant(althar_contract::SentFileGrant {
            grant: grant.to_owned(),
            ..Default::default()
        }),
        attached: AttachedFile {
            id: grant.to_owned(),
            name: name.to_owned(),
            kind: if folder {
                AttachedFileKind::Folder
            } else {
                AttachedFileKind::File
            },
            media_type: None,
            bytes: bytes.into(),
            entries: entries.map(Into::into),
            // Where its copy will be is the runtime's to say.
            path: String::new(),
            extra: Default::default(),
        },
    }
}

/// Something the person dropped on the composer, pasted into it or picked.
#[derive(Clone, Debug)]
pub struct Added {
    pub name: String,
    pub from: AddedFrom,
    /// It is one of the kinds the window sends as images: PNG, JPEG, GIF or WebP.
    pub picture: bool,
}

impl Added {
    fn name_or_pasted(&self) -> String {
        if self.name.trim().is_empty() {
            words().app.conversation.images.pasted.to_owned()
        } else {
            self.name.clone()
        }
    }
}

fn refused_elsewhere(name: String) -> BoxedLocal<Option<Attached>> {
    let why = files::Why::Elsewhere;
    async move { Some(Attached::Refused { name, why }) }.boxed_local()
}

/// Why the host couldn't read an image, in a line over the field.
fn image_refused(name: &str, why: ImageRefused) -> String {
    let text = &words().app.conversation.images;
    match why {
        ImageRefused::TooLarge => text.too_large(name),
        ImageRefused::Unreadable => text.unreadable(name),
        ImageRefused::Unsupported => text.unsupported(name),
    }
}

/// How a change to a draft's list is made.
type Change<T> = Box<dyn FnOnce(&[T]) -> Vec<T>>;

type ReadAs<T> = Rc<RefCell<BTreeMap<String, Option<T>>>>;

/// The images and files waiting in the draft kept under `key` (`Drafts`).
#[derive(Clone)]
pub struct Attachments {
    key: String,
    drafts: Drafts,
    previews: Rc<RefCell<Previews>>,
    note: State<Option<String>>,
    /// What each image or file added came to as its reading ended: read, or none where it failed. One taken off while it
    /// was read comes back with Undo as its reading came to.
    read_images: ReadAs<Waiting>,
    read_files: ReadAs<WaitingFile>,
    /// The window is on another computer's workspace, which files and folders don't reach yet.
    away: bool,
}

impl Attachments {
    pub fn new(
        key: &str,
        drafts: &Drafts,
        previews: Rc<RefCell<Previews>>,
        scope: &Scope,
    ) -> Attachments {
        Attachments {
            key: key.to_owned(),
            drafts: drafts.clone(),
            previews,
            note: State::new(None, scope),
            read_images: Rc::default(),
            read_files: Rc::default(),
            away: false,
        }
    }

    /// For the composer of `workspace`: on another computer, a file or folder added says why it isn't; pictures go.
    pub fn on(mut self, workspace: &Workspace) -> Attachments {
        self.away = workspace.id != HERE;
        self
    }

    /// The line over the composer about what was added or can't go yet.
    pub fn note(&self) -> Option<String> {
        self.note.cloned()
    }

    fn set_note(&self, note: Option<String>) {
        self.note.set(note);
    }

    fn waiting(&self) -> Vec<Waiting> {
        self.drafts.draft_of(&self.key).images
    }

    fn waiting_files(&self) -> Vec<WaitingFile> {
        self.drafts.draft_of(&self.key).files
    }

    /// What the composer takes, for the agent the message would go to.
    pub fn props(&self, receiver: &Receiver) -> AttachmentProps {
        let draft = self.drafts.draft_of(&self.key);
        // Waiting for an agent that doesn't take them, images hold the message back, and say so before it is sent.
        let note = if !draft.images.is_empty() && receiver.takes == Some(false) {
            Some(words().app.conversation.images.blocked(&receiver.name))
        } else {
            self.note()
        };
        AttachmentProps {
            images: draft
                .images
                .iter()
                .map(|one| ComposerImage {
                    id: one.id.clone(),
                    name: one.name.clone(),
                    reading: one.ready.is_none(),
                    src: one.ready.as_ref().map(|ready| ready.src.clone()),
                })
                .collect(),
            files: draft
                .files
                .iter()
                .map(|one| {
                    let attached = one.ready.as_ref().map(|ready| &ready.attached);
                    ComposerFile {
                        id: one.id.clone(),
                        name: one.name.clone(),
                        reading: one.ready.is_none(),
                        meta: attached.map(|file| {
                            meta_of(
                                file.kind == AttachedFileKind::Folder,
                                file.bytes.into(),
                                file.entries.map(Into::into),
                            )
                        }),
                        folder: attached.is_some_and(|file| file.kind == AttachedFileKind::Folder),
                    }
                })
                .collect(),
            file_note: note,
        }
    }

    /// Something is added: the line about the last addition goes.
    pub fn adding(&self) {
        self.set_note(None);
    }

    /// Adds what the person dropped, pasted or picked, for the agent the message would go to: each shows at once, and is
    /// read behind it. A picture is an image where that agent takes them, or hasn't said; anything else, and a picture
    /// for one that doesn't, is a file. A picture with nothing behind it, as a pasted screenshot, can't go as a file.
    pub fn add(&self, added: Vec<Added>, receiver: &Receiver, host: &Hosted) {
        self.adding();
        let (images, files): (Vec<Added>, Vec<Added>) = added
            .into_iter()
            .partition(|one| one.picture && receiver.takes != Some(false));
        if !images.is_empty() {
            let names: Vec<String> = images.iter().map(|one| one.name.clone()).collect();
            for (id, one) in self.begin_images(&names).into_iter().zip(images) {
                let name = one.name_or_pasted();
                let (attachments, reading) = (self.clone(), host.read_image(&name, one.from));
                self.note.scope().detach(async move {
                    let read = reading.await.map_err(|why| image_refused(&name, why));
                    attachments.image_read(&id, read);
                });
            }
        }
        if !files.is_empty() {
            let names: Vec<String> = files.iter().map(Added::name_or_pasted).collect();
            let asked = self.begin_files(&names).into_iter().zip(names).zip(files);
            for ((id, name), one) in asked {
                let unread = one
                    .picture
                    .then(|| words().app.conversation.images.refused(&receiver.name));
                let reading = match one.from {
                    AddedFrom::Path(_) if self.away => Some(refused_elsewhere(name.clone())),
                    AddedFrom::Path(path) => Some(host.attach(path)),
                    AddedFrom::Bytes(_) => None,
                };
                let attachments = self.clone();
                self.note.scope().detach(async move {
                    let attached = match reading {
                        Some(reading) => reading.await,
                        None => None,
                    };
                    attachments.file_read(&id, &name, attached, unread);
                });
            }
        }
    }

    /// Images are being added, named `names`: each shows at once as one being read, up to the room the message has, and
    /// the line says where there was not room. Gives the id of each chip made, in order.
    pub fn begin_images(&self, names: &[String]) -> Vec<String> {
        // Clipboard reads can finish after another paste or drop has added attachments.
        let room = MESSAGE_IMAGES_COUNT.saturating_sub(self.waiting().len());
        if names.len() > room {
            self.set_note(Some(crate::shared::items::images::too_many()));
        }
        let reading: Vec<Waiting> = names
            .iter()
            .take(room)
            .map(|name| Waiting {
                id: self.drafts.next_image_id(),
                name: if name.trim().is_empty() {
                    words().app.conversation.images.pasted.to_owned()
                } else {
                    name.clone()
                },
                ready: None,
            })
            .collect();
        let ids = reading.iter().map(|one| one.id.clone()).collect();
        self.drafts
            .set_images(&self.key, |now| [now.to_vec(), reading].concat());
        ids
    }

    /// The image chip `id` was read, or could not be (`Err`: the line why).
    pub fn image_read(&self, id: &str, read: Result<ReadImage, String>) {
        let ready = match read {
            Err(note) => {
                self.set_note(Some(note));
                self.read_images.borrow_mut().insert(id.to_owned(), None);
                return self.drafts.set_images(&self.key, |now| {
                    now.iter().filter(|one| one.id != id).cloned().collect()
                });
            }
            Ok(image) => Waiting {
                id: id.to_owned(),
                name: image.name.clone(),
                ready: Some(ReadyImage {
                    data: Some(image.data.as_str().into()),
                    picture: Picture {
                        digest: Some(image.digest.clone()),
                        ..picture_of(&image)
                    },
                    digest: image.digest.clone(),
                    src: image.src.clone(),
                }),
            },
        };
        self.read_images
            .borrow_mut()
            .insert(id.to_owned(), Some(ready.clone()));
        self.drafts.set_images(&self.key, |now| {
            now.iter()
                .map(|one| {
                    if one.id == id {
                        ready.clone()
                    } else {
                        one.clone()
                    }
                })
                .collect()
        });
    }

    /// Files are being added, named `names`: each shows at once as one being measured, up to the room the message has.
    /// Gives the id of each chip made, in order.
    pub fn begin_files(&self, names: &[String]) -> Vec<String> {
        let room = (MESSAGE_FILES_COUNT as usize).saturating_sub(self.waiting_files().len());
        if names.len() > room {
            self.set_note(Some(files::too_many()));
        }
        let reading: Vec<WaitingFile> = names
            .iter()
            .take(room)
            .map(|name| WaitingFile {
                id: self.drafts.next_image_id(),
                name: name.clone(),
                ready: None,
            })
            .collect();
        let ids = reading.iter().map(|one| one.id.clone()).collect();
        self.drafts
            .set_files(&self.key, |now| [now.to_vec(), reading].concat());
        ids
    }

    /// The file chip `id`, named `name`, was measured by the host: `None` where it couldn't be asked at all (the line is
    /// `unread`, or says it was unreadable). One the host refused goes, and the line says why.
    pub fn file_read(
        &self,
        id: &str,
        name: &str,
        attached: Option<Attached>,
        unread: Option<String>,
    ) {
        match attached {
            Some(Attached::Ok {
                grant,
                name,
                folder,
                bytes,
                entries,
            }) => {
                let ready = WaitingFile {
                    id: id.to_owned(),
                    name: name.clone(),
                    ready: Some(ready_of(&grant, &name, folder, bytes, entries)),
                };
                self.read_files
                    .borrow_mut()
                    .insert(id.to_owned(), Some(ready.clone()));
                self.drafts.set_files(&self.key, |now| {
                    now.iter()
                        .map(|one| {
                            if one.id == id {
                                ready.clone()
                            } else {
                                one.clone()
                            }
                        })
                        .collect()
                });
            }
            other => {
                let note = match other {
                    Some(Attached::Refused { name, why }) => refused_text(&name, why),
                    _ => unread.unwrap_or_else(|| words().app.conversation.files.unreadable(name)),
                };
                self.set_note(Some(note));
                self.read_files.borrow_mut().insert(id.to_owned(), None);
                self.drafts.set_files(&self.key, |now| {
                    now.iter().filter(|one| one.id != id).cloned().collect()
                });
            }
        }
    }

    /// Takes an image off, as a step Undo puts back where it was.
    pub fn remove_image(&self, id: &str) {
        self.set_note(None);
        let (drafts, key) = (self.drafts.clone(), self.key.clone());
        let (list, set) = (
            {
                let (drafts, key) = (drafts.clone(), key.clone());
                Rc::new(move || drafts.draft_of(&key).images) as Rc<dyn Fn() -> Vec<Waiting>>
            },
            Rc::new(move |change: Change<Waiting>| {
                drafts.set_images(&key, change);
            }) as Rc<dyn Fn(Change<Waiting>)>,
        );
        take_off(&self.drafts, &self.key, list, set, &self.read_images, id);
    }

    /// Takes a file off, as a step Undo puts back where it was.
    pub fn remove_file(&self, id: &str) {
        self.set_note(None);
        let (drafts, key) = (self.drafts.clone(), self.key.clone());
        let (list, set) = (
            {
                let (drafts, key) = (drafts.clone(), key.clone());
                Rc::new(move || drafts.draft_of(&key).files) as Rc<dyn Fn() -> Vec<WaitingFile>>
            },
            Rc::new(move |change: Change<WaitingFile>| {
                drafts.set_files(&key, change);
            }) as Rc<dyn Fn(Change<WaitingFile>)>,
        );
        take_off(&self.drafts, &self.key, list, set, &self.read_files, id);
    }

    /// What goes with a message now; none where it can't go yet, with the composer saying why.
    pub fn take(&self, receiver: &Receiver, reading_crop: bool) -> Option<Outgoing> {
        let draft = self.drafts.draft_of(&self.key);
        let (waiting, files) = (&draft.images, &draft.files);
        let images = &words().app.conversation.images;
        if !waiting.is_empty() && receiver.takes == Some(false) {
            return None;
        }
        // More than a message carries, as after one given back beside others added meanwhile: none is dropped, and the
        // person picks.
        if waiting.len() > MESSAGE_IMAGES_COUNT {
            self.set_note(Some(crate::shared::items::images::too_many()));
            return None;
        }
        if files.len() > MESSAGE_FILES_COUNT as usize {
            self.set_note(Some(files::too_many()));
            return None;
        }
        if reading_crop || waiting.iter().any(Chip::reading) {
            self.set_note(Some(images.still_reading.to_owned()));
            return None;
        }
        if files.iter().any(Chip::reading) {
            self.set_note(Some(
                words().app.conversation.files.still_reading.to_owned(),
            ));
            return None;
        }
        // Each by the name it shows under, which its picture carries too.
        let ready: Vec<(ReadyImage, Picture)> = waiting
            .iter()
            .filter_map(|one| {
                let ready = one.ready.clone()?;
                let picture = Picture {
                    name: Some(one.name.clone()),
                    ..ready.picture.clone()
                };
                Some((ready, picture))
            })
            .collect();
        let ready_files: Vec<&ReadyFile> =
            files.iter().filter_map(|one| one.ready.as_ref()).collect();
        // Drawn from its own bytes in the thread, the moment it is sent.
        for (one, _) in &ready {
            if one.data.is_some() {
                self.previews.borrow_mut().remember(&one.digest, &one.src);
            }
        }
        Some(Outgoing {
            sent: ready
                .iter()
                .map(|(one, picture)| {
                    sent_of(
                        one.data.as_deref(),
                        &one.digest,
                        picture.name.as_deref().unwrap_or_default(),
                    )
                })
                .collect(),
            pictures: ready.into_iter().map(|(_, picture)| picture).collect(),
            files: ready_files.iter().map(|one| one.sent.clone()).collect(),
            attached: ready_files.iter().map(|one| one.attached.clone()).collect(),
            dictated: draft.dictated,
            ..Default::default()
        })
    }

    /// Takes every image and file off, once its message is sent, and forgets what Undo would have put back.
    pub fn clear(&self) {
        self.set_note(None);
        self.drafts.set_images(&self.key, |_| Vec::new());
        self.drafts.set_files(&self.key, |_| Vec::new());
        // Sent: what was taken off before can't come back into the next message.
        self.drafts.history(&self.key).clear();
    }

    /// Puts back what went with a message Althar didn't take, before any added since, bytes and all, to send again.
    pub fn give_back(&self, outgoing: &Outgoing) {
        let given: Vec<Waiting> = outgoing
            .pictures
            .iter()
            .enumerate()
            .filter_map(|(index, picture)| {
                let digest = picture.digest.clone()?;
                let data = match outgoing.sent.get(index)? {
                    SentImage::Data { data, .. } => Some(data.clone()),
                    SentImage::Digest { .. } => None,
                };
                let src = match &data {
                    None => self
                        .previews
                        .borrow()
                        .preview_of(&digest)
                        .map_or_else(|| picture_url(&digest, true), str::to_owned),
                    Some(data) => format!("data:{};base64,{data}", picture.media_type),
                };
                Some(Waiting {
                    id: self.drafts.next_image_id(),
                    name: picture
                        .name
                        .clone()
                        .unwrap_or_else(|| words().app.conversation.images.pasted.to_owned()),
                    ready: Some(ReadyImage {
                        data: data.map(Into::into),
                        picture: picture.clone(),
                        digest,
                        src,
                    }),
                })
            })
            .collect();
        self.drafts
            .set_images(&self.key, |now| [given, now.to_vec()].concat());
        let files: Vec<WaitingFile> = outgoing
            .attached
            .iter()
            .enumerate()
            .filter_map(|(index, attached)| {
                let sent = outgoing.files.get(index)?.clone();
                Some(WaitingFile {
                    id: self.drafts.next_image_id(),
                    name: attached.name.clone(),
                    ready: Some(ReadyFile {
                        sent,
                        attached: attached.clone(),
                    }),
                })
            })
            .collect();
        self.drafts
            .set_files(&self.key, |now| [files, now.to_vec()].concat());
        // Its words came back in the composer: so did their being dictated.
        if outgoing.dictated {
            self.drafts.set_dictated(&self.key, true);
        }
    }

    /// Whether a queued message's images and files fit beside those waiting, to take it back to edit; saying why not
    /// where they don't.
    pub fn fits(&self, said: &Said) -> bool {
        let kept = said
            .pictures
            .iter()
            .filter(|picture| picture.digest.is_some())
            .count();
        if self.waiting().len() + kept > MESSAGE_IMAGES_COUNT {
            self.set_note(Some(crate::shared::items::images::no_room()));
            return false;
        }
        if self.waiting_files().len() + said.files.len() > MESSAGE_FILES_COUNT as usize {
            self.set_note(Some(files::no_room()));
            return false;
        }
        true
    }

    /// Puts back the images and files of a message taken back from the queue, after any already there; gives how to take
    /// exactly those off again, leaving any added or removed since as they are, as where the lead had the message
    /// already.
    pub fn restore(&self, said: &Said) -> Rc<dyn Fn()> {
        // Kept by the store, they go again by their digests; the files by the copies Althar made of them.
        let pictures: Vec<Waiting> = said
            .pictures
            .iter()
            .filter(|picture| picture.digest.is_some())
            .enumerate()
            .map(|(index, picture)| {
                let digest = picture.digest.clone().unwrap_or_default();
                Waiting {
                    id: self.drafts.next_image_id(),
                    name: picture.name.clone().unwrap_or_else(|| {
                        words().app.conversation.images.image((index + 1) as f64)
                    }),
                    ready: Some(ReadyImage {
                        data: None,
                        picture: picture.clone(),
                        src: self
                            .previews
                            .borrow()
                            .preview_of(&digest)
                            .map_or_else(|| picture_url(&digest, true), str::to_owned),
                        digest,
                    }),
                }
            })
            .collect();
        let files: Vec<WaitingFile> = said
            .files
            .iter()
            .map(|attached| WaitingFile {
                id: self.drafts.next_image_id(),
                name: attached.name.clone(),
                ready: Some(ReadyFile {
                    sent: SentFile::Kept(althar_contract::SentFileKept {
                        kept: attached.id.clone(),
                        ..Default::default()
                    }),
                    attached: attached.clone(),
                }),
            })
            .collect();
        let put: std::collections::BTreeSet<String> = pictures
            .iter()
            .map(|one| one.id.clone())
            .chain(files.iter().map(|one| one.id.clone()))
            .collect();
        self.drafts
            .set_images(&self.key, |now| [now.to_vec(), pictures].concat());
        self.drafts
            .set_files(&self.key, |now| [now.to_vec(), files].concat());
        let (drafts, key) = (self.drafts.clone(), self.key.clone());
        Rc::new(move || {
            drafts.set_images(&key, |now| {
                now.iter()
                    .filter(|one| !put.contains(&one.id))
                    .cloned()
                    .collect()
            });
            drafts.set_files(&key, |now| {
                now.iter()
                    .filter(|one| !put.contains(&one.id))
                    .cloned()
                    .collect()
            });
        })
    }
}

/// Takes one off a draft's list, as a step Undo puts back where it was, as it was. The step holds it, so it goes once the
/// history does: as its message is sent, or the step falls past those kept.
fn take_off<T: Chip>(
    drafts: &Drafts,
    key: &str,
    list: Rc<dyn Fn() -> Vec<T>>,
    set: Rc<dyn Fn(Change<T>)>,
    read_as: &ReadAs<T>,
    id: &str,
) {
    let now = list();
    let Some(at) = now.iter().position(|one| one.id() == id) else {
        return;
    };
    // Those before it, for it to come back after, whatever else comes and goes meanwhile.
    let before: Vec<String> = now[..at].iter().map(|one| one.id().to_owned()).collect();
    let gone = Rc::new(RefCell::new(now[at].clone()));
    let off = {
        let (list, set, gone, id) = (list.clone(), set.clone(), gone.clone(), id.to_owned());
        Rc::new(move || {
            let Some(there) = list().into_iter().find(|one| one.id() == id) else {
                return false;
            };
            *gone.borrow_mut() = there;
            let id = id.clone();
            set(Box::new(move |all| {
                all.iter().filter(|one| one.id() != id).cloned().collect()
            }));
            true
        })
    };
    off();
    let read_as = read_as.clone();
    let undo = {
        let (set, gone, off_id) = (set, gone, id.to_owned());
        move || {
            // Still read as it went: it comes back as read, or not at all where its reading failed since.
            let kept = gone.borrow().clone();
            let back = if kept.reading() {
                match read_as.borrow().get(&off_id) {
                    Some(read) => read.clone(),
                    None => Some(kept),
                }
            } else {
                Some(kept)
            };
            let Some(back) = back else { return false };
            let before = before.clone();
            set(Box::new(move |all| {
                put_back(all, &back, &before, |one| one.id())
            }));
            true
        }
    };
    let redo = {
        let off = off.clone();
        move || off()
    };
    drafts.history(key).push(Step {
        undo: Rc::new(undo),
        redo: Rc::new(redo),
    });
}
