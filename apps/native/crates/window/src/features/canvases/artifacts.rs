//! A project's Artifacts (`ArtifactsView.tsx`, `ArtifactRoom.tsx`), without how they are drawn: its canvases and the
//! artifacts whose own chat is drawing their first version, the one open, marking one seen, deleting one; and the open
//! one's own chat (ADR-104, "Talking to an artifact"). An artifact no one has talked to has none yet: it starts as the
//! person shows they mean to talk, so it is ready by the time they send. Words sent before it is ready wait, and go to that
//! artifact's chat as it is, whether the person stayed, went to another artifact, or left them all.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use althar_client::reads::{Again, Watch, keys};
use althar_client::{Press, Read, ReadKey, Workspace, command_id};
use althar_contract::{
    AbandonTaskPayload, ArtifactChat, ArtifactDrawing, CanvasByRole, CanvasDetail, CanvasSummary,
    DeleteCanvasPayload, Lane, ListArtifactsDrawingPayload, PlanStep, SeeCanvasPayload, calls,
};
use althar_words::words;
use futures_lite::future::{BoxedLocal, FutureExt};
use serde_json::json;

use super::model::canvas;
use super::opening::{Asks, on_asked, take_asked};
use crate::features::project::asides_model::Start;
use crate::model::{Scope, State};
use crate::shared::composer::drafts::Drafts;
use crate::shared::conversation::composer::Message;
use crate::shared::conversation::model::{command, with_outgoing};

/// The artifacts whose own chat is drawing their first version (`['artifactsDrawing', projectId]`).
pub fn artifacts_drawing(project_id: &str) -> Read<Vec<ArtifactDrawing>> {
    Read::call::<calls::ListArtifactsDrawing>(
        ReadKey::new("artifactsDrawing").of(project_id.to_owned()),
        ListArtifactsDrawingPayload {
            project_id: project_id.to_owned(),
            ..Default::default()
        },
    )
}

/// Who made a canvas's latest version, as its room and its card say it; empty for its own chat, which goes without saying.
pub fn by_of(summary: &CanvasSummary) -> String {
    let text = &words().app.projects.artifact_room;
    match &summary.latest.by.role {
        CanvasByRole::Coordinator => text.by_coordinator.to_owned(),
        CanvasByRole::Chat => String::new(),
        _ => text.by_lead(
            summary
                .latest
                .by
                .task_title
                .as_deref()
                .unwrap_or(text.a_task),
        ),
    }
}

/// Its latest version is new to the person, never seen where the runtime doesn't say.
pub fn is_new(summary: &CanvasSummary) -> bool {
    !summary.archived && summary.latest.number.get() > summary.seen.map_or(0., |seen| seen.get())
}

/// Sees a canvas up to a version, at once in every place the window shows it, unless that is seen already; the runtime
/// catches up behind, and a refusal reads it again.
pub fn see_canvas(workspace: &Rc<Workspace>, scope: &Scope, summary: &CanvasSummary, number: u32) {
    if (summary.seen).is_some_and(|seen| seen.get() >= f64::from(number)) {
        return;
    }
    let (one, list) = (
        canvas(&summary.id).key,
        keys::canvases(&summary.project_id).key,
    );
    let reads = workspace.reads().clone();
    let id = summary.id.clone();
    let seen = move |canvas: &CanvasSummary| {
        let mut canvas = canvas.clone();
        if canvas.id == id {
            canvas.seen = Some(f64::from(number).into());
        }
        canvas
    };
    reads.set::<CanvasDetail>(&one, |detail| {
        detail.map(|detail| CanvasDetail {
            summary: seen(&detail.summary),
            ..detail.clone()
        })
    });
    if reads.has(&list) {
        reads
            .set::<Vec<CanvasSummary>>(&list, |all| all.map(|all| all.iter().map(&seen).collect()));
    }
    let told = workspace.press(Press::<calls::SeeCanvas>::new(
        |command_id| SeeCanvasPayload {
            canvas_id: summary.id.clone(),
            command_id: command_id.to_owned(),
            version: f64::from(number).into(),
            ..Default::default()
        },
        |_| Vec::new(),
    ));
    scope.detach(async move {
        if told.await.is_err() {
            for key in [one, list] {
                reads.invalidate(&key, Again::Shown, Lane::Background);
            }
        }
    });
}

/// What an artifact was opened from its card's ⋯ to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    Save,
    Download,
}

/// The artifact open: a canvas by its id, or one still drawing its first version by its chat's task; at a version, or the
/// latest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenArtifact {
    pub id: String,
    pub version: Option<u32>,
    /// Opened to be saved to a repository or downloaded, from its card's ⋯.
    pub then: Option<Then>,
}

impl OpenArtifact {
    pub fn latest(id: impl Into<String>) -> OpenArtifact {
        OpenArtifact {
            id: id.into(),
            version: None,
            then: None,
        }
    }
}

/// The artifact open, as it was last read.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub open: OpenArtifact,
    pub summary: Option<CanvasSummary>,
    /// Its first version still being drawn, or not drawn after all.
    pub drawn: Option<ArtifactDrawing>,
    /// Its own chat, where it has one.
    pub chat: Option<ArtifactChat>,
}

impl Shown {
    /// What the drafts of its composer are kept by: the canvas, or its chat's task while it draws its first version.
    pub fn id(&self) -> &str {
        self.summary
            .as_ref()
            .map_or(&self.open.id, |summary| &summary.id)
    }

    pub fn title(&self) -> String {
        match (&self.summary, &self.drawn) {
            (Some(summary), _) => summary.latest.title.clone(),
            (None, Some(drawn)) => drawn.title.clone(),
            (None, None) => String::new(),
        }
    }
}

/// Words sent before the chat was ready, with the artifact they were sent to.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Queued {
    canvas_id: String,
    words: String,
}

struct Inner {
    workspace: Rc<Workspace>,
    project_id: String,
    list: Watch<Vec<CanvasSummary>>,
    drawing: Watch<Vec<ArtifactDrawing>>,
    open: State<Option<OpenArtifact>>,
    /// Why the last delete didn't go through.
    gone: State<Option<String>>,
    /// The chats started here, by their canvas, until the canvas's own read names them.
    started: State<HashMap<String, ArtifactChat>>,
    /// Those starting.
    starting: RefCell<HashMap<String, (String, Rc<Start>)>>,
    /// Why the chat couldn't start, or the words couldn't go, by the artifact.
    failed: State<HashMap<String, String>>,
    queued: State<Option<Queued>>,
    scope: Scope,
}

/// Clones are the same.
#[derive(Clone)]
pub struct ArtifactsModel {
    inner: Rc<Inner>,
    _asks: Rc<Asks>,
}

impl ArtifactsModel {
    pub fn new(workspace: Rc<Workspace>, project_id: &str, scope: &Scope) -> ArtifactsModel {
        let told = || {
            let scope = scope.clone();
            move || scope.changed()
        };
        let reads = workspace.reads();
        let inner = Rc::new(Inner {
            list: reads.watch(&keys::canvases(project_id), false, told()),
            drawing: reads.watch(&artifacts_drawing(project_id), false, told()),
            project_id: project_id.to_owned(),
            open: State::new(None, scope),
            gone: State::new(None, scope),
            started: State::new(HashMap::new(), scope),
            starting: RefCell::default(),
            failed: State::new(HashMap::new(), scope),
            queued: State::new(None, scope),
            scope: scope.clone(),
            workspace,
        });
        // One asked to open from beside a conversation opens as itself, at once.
        let asks = {
            let inner = Rc::downgrade(&inner);
            on_asked(move || {
                if let Some(inner) = inner.upgrade() {
                    inner.take();
                }
            })
        };
        inner.take();
        ArtifactsModel {
            inner,
            _asks: Rc::new(asks),
        }
    }

    pub fn set_shown(&self, shown: bool) {
        self.inner.list.set_shown(shown);
        self.inner.drawing.set_shown(shown);
    }

    pub fn project_id(&self) -> &str {
        &self.inner.project_id
    }

    pub fn workspace(&self) -> &Rc<Workspace> {
        &self.inner.workspace
    }

    pub fn canvases(&self) -> Rc<Vec<CanvasSummary>> {
        self.inner.list.data().unwrap_or_default()
    }

    pub fn drawing(&self) -> Rc<Vec<ArtifactDrawing>> {
        self.inner.drawing.data().unwrap_or_default()
    }

    /// A read hasn't answered: nothing says there are none.
    pub fn unanswered(&self) -> bool {
        self.inner.list.data().is_none() || self.inner.drawing.data().is_none()
    }

    /// Still being read: one still out, and none that failed.
    pub fn loading(&self) -> bool {
        let failed = self.inner.list.failed().is_some() || self.inner.drawing.failed().is_some();
        !failed && self.unanswered()
    }

    /// Why one couldn't be deleted, or they can't be read.
    pub fn error(&self) -> Option<String> {
        self.inner.gone.cloned().or_else(|| {
            let failed = (self.inner.list.failed()).or_else(|| self.inner.drawing.failed());
            failed.map(|failed| failed.words())
        })
    }

    pub fn open(&self, open: Option<OpenArtifact>) {
        self.inner.open.set(open);
    }

    pub fn is_open(&self) -> bool {
        self.inner.open.read(Option::is_some)
    }

    /// The artifact open. One drawing its first version is opened by its chat's task, and stays open as its canvas arrives.
    pub fn shown(&self) -> Option<Shown> {
        let open = self.inner.open.cloned()?;
        let canvases = self.canvases();
        let summary = (canvases.iter())
            .find(|one| one.id == open.id)
            .or_else(|| {
                let own = |one: &&CanvasSummary| {
                    (one.chat.as_ref()).is_some_and(|chat| chat.task_id == open.id)
                };
                canvases.iter().find(own)
            })
            .cloned();
        let drawn = match &summary {
            Some(_) => None,
            None => (self.drawing().iter())
                .find(|one| one.task_id == open.id)
                .cloned(),
        };
        let chat = match (&summary, &drawn) {
            (Some(summary), _) => (summary.chat.clone())
                .or_else(|| self.inner.started.read(|all| all.get(&summary.id).cloned())),
            (None, Some(drawn)) => Some(ArtifactChat {
                task_id: drawn.task_id.clone(),
                thread_id: drawn.thread_id.clone(),
                ..Default::default()
            }),
            (None, None) => None,
        };
        Some(Shown {
            open,
            summary,
            drawn,
            chat,
        })
    }

    /// Marks one seen, without opening it.
    pub fn see(&self, id: &str) {
        let canvases = self.canvases();
        if let Some(summary) = canvases.iter().find(|one| one.id == id) {
            let latest = summary.latest.number.get() as u32;
            see_canvas(&self.inner.workspace, &self.inner.scope, summary, latest);
        }
    }

    /// Deletes one: it leaves the list at once, and what couldn't be deleted comes back, with why. One still being drawn is
    /// only its chat: abandoning it takes it away.
    pub fn remove(&self, id: &str) {
        let inner = &self.inner;
        let workspace = &inner.workspace;
        let reads = workspace.reads().clone();
        inner.gone.set(None);
        let canvas = self.canvases().iter().any(|one| one.id == id);
        let (key, going) = if canvas {
            let key = keys::canvases(&inner.project_id).key;
            reads.set::<Vec<CanvasSummary>>(&key, |all| {
                all.map(|all| all.iter().filter(|one| one.id != id).cloned().collect())
            });
            let pressed = workspace.press(Press::<calls::DeleteCanvas>::new(
                |command_id| DeleteCanvasPayload {
                    canvas_id: id.to_owned(),
                    command_id: command_id.to_owned(),
                    ..Default::default()
                },
                |_| Vec::new(),
            ));
            (key, pressed)
        } else {
            let key = artifacts_drawing(&inner.project_id).key;
            reads.set::<Vec<ArtifactDrawing>>(&key, |all| {
                all.map(|all| {
                    all.iter()
                        .filter(|one| one.task_id != id)
                        .cloned()
                        .collect()
                })
            });
            let pressed = workspace.press(Press::<calls::AbandonTask>::new(
                |command_id| AbandonTaskPayload {
                    task_id: id.to_owned(),
                    command_id: command_id.to_owned(),
                    ..Default::default()
                },
                |_| Vec::new(),
            ));
            (key, pressed)
        };
        let gone = inner.gone.clone();
        inner.scope.detach(async move {
            if let Err(failed) = going.await {
                gone.set(Some(failed.words()));
                reads.invalidate(&key, Again::All, Lane::Immediate);
            }
        });
    }

    /// Why this artifact's chat couldn't start, or the words couldn't go.
    pub fn failed(&self, id: &str) -> Option<String> {
        self.inner.failed.read(|all| all.get(id).cloned())
    }

    /// The words sent to this artifact before its chat was ready.
    pub fn queued(&self, id: &str) -> Option<String> {
        self.inner.queued.read(|queued| {
            let queued = queued.as_ref().filter(|queued| queued.canvas_id == id)?;
            Some(queued.words.clone())
        })
    }

    fn say_failed(&self, canvas_id: &str, why: Option<String>) {
        self.inner.failed.update(|all| match why {
            Some(why) => all.insert(canvas_id.to_owned(), why),
            None => all.remove(canvas_id),
        });
    }

    /// The open artifact's chat: the one it has, or the one starting, or a new one started now on `lead`; its thread, or
    /// none where it can't start.
    pub fn start(&self, lead: Option<&PlanStep>) -> BoxedLocal<Option<String>> {
        let nowhere = || async { None }.boxed_local();
        let Some(shown) = self.shown() else {
            return nowhere();
        };
        if let Some(chat) = shown.chat {
            return async move { Some(chat.thread_id) }.boxed_local();
        }
        let Some((summary, lead)) = shown.summary.zip(lead) else {
            return nowhere();
        };
        let canvas_id = summary.id.clone();
        let going = self.inner.starting.borrow().get(&canvas_id).cloned();
        if let Some((_, start)) = going {
            return async move { start.thread().await }.boxed_local();
        }
        self.say_failed(&canvas_id, None);
        let task_id = format!("task_{}", command_id().trim_start_matches("cmd_"));
        let start = Rc::new(Start::default());
        (self.inner.starting.borrow_mut())
            .insert(canvas_id.clone(), (task_id.clone(), start.clone()));
        let payload = command::<calls::StartTask>(json!({
            "projectId": self.inner.project_id,
            "title": summary.latest.title,
            "steps": [lead],
            "chat": true,
            "artifact": { "canvasId": canvas_id },
            "taskId": task_id,
        }));
        let (model, landed) = (self.clone(), start.clone());
        self.inner.scope.detach(async move {
            let started = async {
                let calls = model.inner.workspace.calls().clone();
                calls.call::<calls::StartTask>(payload?).await
            }
            .await;
            let thread = match started {
                Ok(task) => {
                    // Read while the person writes: their first words open a ready conversation.
                    (model.inner.workspace.reads()).read_ahead(&keys::thread(&task.thread_id));
                    model.inner.started.update(|all| {
                        all.insert(
                            canvas_id.clone(),
                            ArtifactChat {
                                task_id: task.id.clone(),
                                thread_id: task.thread_id.clone(),
                                ..Default::default()
                            },
                        )
                    });
                    Some(task.thread_id.clone())
                }
                Err(failed) => {
                    let text = &words().app.projects.artifact_room;
                    model.say_failed(&canvas_id, Some(text.start_failed(&failed.words())));
                    None
                }
            };
            // Started or not, a new ask may start it again: the runtime answers with the same.
            model.inner.starting.borrow_mut().remove(&canvas_id);
            landed.land(thread);
        });
        async move { start.thread().await }.boxed_local()
    }

    /// Words sent before the chat is ready: they go to this artifact's own chat, with what went with them as Send was
    /// pressed, as it is ready; where it can't start or doesn't take them, all of it goes back where it was written.
    pub fn send_soon(
        &self,
        said: &str,
        message: Message,
        draft: &str,
        drafts: &Drafts,
        lead: Option<&PlanStep>,
    ) {
        // No artifact to talk to yet (its list not read): what went with the words stays in the composer, as they do.
        let Some(summary) = self.shown().and_then(|shown| shown.summary) else {
            return (message.back)();
        };
        let queued = Queued {
            canvas_id: summary.id,
            words: said.to_owned(),
        };
        self.say_failed(&queued.canvas_id, None);
        self.inner.queued.set(Some(queued.clone()));
        drafts.set_text(draft, |_| String::new());
        let starting = self.start(lead);
        let (model, drafts, draft) = (self.clone(), drafts.clone(), draft.to_owned());
        self.inner.scope.detach(async move {
            let text = &words().app.projects.artifact_room;
            let went = match starting.await {
                // Why is said already.
                None => Err(None),
                Some(thread) => {
                    let payload = with_outgoing(
                        json!({
                            "threadId": thread,
                            "body": message.words,
                            "disposition": "after_current",
                        }),
                        &message.outgoing,
                    );
                    let calls = model.inner.workspace.calls().clone();
                    async {
                        calls
                            .call::<calls::Send>(command::<calls::Send>(payload)?)
                            .await
                    }
                    .await
                    .map_err(|failed| Some(text.send_failed(&failed.words())))
                }
            };
            match went {
                Ok(_) => (message.kept)(),
                Err(why) => {
                    drafts.set_text(&draft, |now| match now.trim().is_empty() {
                        true => queued.words.clone(),
                        false => format!("{}\n\n{now}", queued.words),
                    });
                    (message.back)();
                    if why.is_some() {
                        model.say_failed(&queued.canvas_id, why);
                    }
                }
            }
            (model.inner.queued).update_if(|now| {
                let mine = now.as_ref() == Some(&queued);
                if mine {
                    *now = None;
                }
                mine
            });
        });
    }
}

impl Inner {
    fn take(&self) {
        if let Some(asked) = take_asked(&self.workspace.id, &self.project_id) {
            self.open.set(Some(OpenArtifact::latest(asked)));
        }
    }
}
