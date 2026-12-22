//! A project's Artifacts, drawn (`ArtifactsView.tsx`, `ArtifactRoom.tsx`): all of them, as cards or a table; or the one
//! open, which takes the view as a design tool shows a design with its conversation: its own row on top, in the project's
//! place, its chat in a column on the left, and its canvas filling the rest.

use std::cell::Cell;
use std::rc::Rc;

use althar_contract::{CanvasKind, CanvasSavedState, CanvasSummary};
use althar_kit::css::{El, Module, el};
use althar_kit::primitives::{ResizeHandle, ResizeHandleProps};
use althar_kit_chrome::back_crumb::BackCrumb;
use althar_kit_chrome::title_bar::{Lights, TitleBar, TitleBarProps};
use althar_kit_screens::artifacts::{
    ArtifactRow, ArtifactSaved, Artifacts, ArtifactsFilter, ArtifactsLayout, ArtifactsProps,
    SaveState,
};
use althar_kit_thread::artifact_drawing::{ArtifactDrawing, ArtifactDrawingScale};
use althar_kit_thread::artifact_head::{
    ArtifactHead, ArtifactHeadArtifact, ArtifactHeadProps, artifact_head_text,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    Task, Window, div,
};
use jiff::Timestamp;

use super::artifacts::{ArtifactsModel, OpenArtifact, Shown, Then, by_of, is_new};
use super::first_words::FirstWords;
use super::model::OpenCanvas;
use super::view::{CanvasDraft, CanvasScreen};
use crate::features::project::talk::TalkModel;
use crate::features::task::screen::{ArtifactRoom, TaskScreen};
use crate::model::Scope;
use crate::navigation::{At as Where, Place, place::ProjectSearch};
use crate::shared::code::bench::{ARTIFACT_CHAT, BenchWidth};
use crate::shared::composer::comments::Comments;
use crate::shared::composer::drafts::draft_key;
use crate::shared::conversation::live_thread::Composing;
use crate::shared::items::images::{picture_url, still_url};
use crate::shared::thread::view::canvas_kind;
use crate::shared::window::preferences::PreferenceStore;
use crate::shared::words::ago;
use crate::state::Saved;
use crate::views::Goes;
use crate::views::live::{Live, scope};

static STYLES: Module = Module::new("renderer/features/canvases/ArtifactRoom.module.css");

thread_local! {
    /// How the view was last left, cards or the table and what Filter kept: coming back, it shows as it was.
    static LEFT: Cell<(ArtifactsLayout, ArtifactsFilter)> = Cell::default();
}

/// A canvas as its card and row show it: who made its latest version, and when, apart, so they line up down the list.
fn row_of(canvas: &CanvasSummary, now: Timestamp) -> ArtifactRow {
    let latest = &canvas.latest;
    ArtifactRow {
        id: canvas.id.clone().into(),
        name: canvas.name.clone().into(),
        title: latest.title.clone().into(),
        kind: canvas_kind(latest.kind.as_str(), Some(&latest.entry)),
        version: latest.number.get(),
        by: by_of(canvas).into(),
        when: ago(&latest.at, now).into(),
        at: latest.at.clone().into(),
        open_comments: canvas.open_comments.get(),
        fresh: is_new(canvas),
        // A picture is its own; the rest show a drawing of their kind until a picture of them as drawn is kept.
        picture: match latest.kind {
            CanvasKind::Picture => Some(picture_url(&latest.entry_sha256, true).into()),
            CanvasKind::Html | CanvasKind::Boards => still_url(&latest.manifest).map(Into::into),
            _ => None,
        },
        saved: canvas.saved.as_ref().map(|saved| ArtifactSaved {
            repository: saved.repository.clone().into(),
            path: saved.path.clone().into(),
            state: match saved.state {
                CanvasSavedState::Saving => SaveState::Saving,
                CanvasSavedState::Failed => SaveState::Failed,
                _ => SaveState::Saved,
            },
        }),
        drawing: false,
        stalled: false,
    }
}

/// One its own chat is drawing the first version of.
fn drawing_row_of(one: &althar_contract::ArtifactDrawing, now: Timestamp) -> ArtifactRow {
    ArtifactRow {
        id: one.task_id.clone().into(),
        name: SharedString::default(),
        title: one.title.clone().into(),
        kind: althar_kit_reads::shell::CanvasKind::Boards,
        version: 0.,
        by: SharedString::default(),
        when: ago(&one.started_at, now).into(),
        at: one.started_at.clone().into(),
        open_comments: 0.,
        picture: None,
        saved: None,
        drawing: true,
        stalled: one.working == Some(false),
        fresh: false,
    }
}

/// What the open artifact's room holds, for as long as it is open.
#[derive(Default)]
struct RoomOf {
    /// The artifact it is of ([`Shown::id`]).
    id: String,
    canvas: Option<OnCanvas>,
    /// Its own chat, by its thread.
    chat: Option<(String, Entity<TaskScreen>)>,
    /// Its composer before that starts.
    first: Option<Entity<FirstWords>>,
}

struct OnCanvas {
    open: OpenArtifact,
    screen: Entity<CanvasScreen>,
}

pub struct ArtifactsScreen {
    model: ArtifactsModel,
    live: Entity<Live>,
    goes: Goes,
    saved: Saved,
    preferences: Rc<PreferenceStore>,
    /// The coordinator's conversation: whoever its composer picks answers in an artifact's chat started here.
    talk: Option<Rc<TalkModel>>,
    comments: Comments,
    room: Option<RoomOf>,
    /// The chat's width beside the artifact.
    width: BenchWidth,
    shown: bool,
    _telling: Task<()>,
}

impl ArtifactsScreen {
    pub fn new(
        project_id: &str,
        live: Entity<Live>,
        goes: Goes,
        saved: Saved,
        preferences: Rc<PreferenceStore>,
        cx: &mut Context<ArtifactsScreen>,
    ) -> ArtifactsScreen {
        let workspace = live.read(cx).workspace().clone();
        let (scope, telling): (Scope, _) = scope(&workspace, cx);
        ArtifactsScreen {
            model: ArtifactsModel::new(workspace, project_id, &scope),
            comments: Composing::of(&saved, &scope).comments,
            width: BenchWidth::new(saved.clone(), ARTIFACT_CHAT, 1280., &scope),
            live,
            goes,
            saved,
            preferences,
            talk: None,
            room: None,
            shown: false,
            _telling: telling,
        }
    }

    pub fn model(&self) -> &ArtifactsModel {
        &self.model
    }

    /// An artifact is open: its own row stands in place of the project's.
    pub fn is_open(&self) -> bool {
        self.model.is_open()
    }

    pub fn follow(&mut self, talk: Option<Rc<TalkModel>>, cx: &mut App) {
        if let Some(first) = self.room.as_ref().and_then(|room| room.first.as_ref()) {
            let talk = talk.clone();
            first.update(cx, |first, _| first.set_talk(talk));
        }
        self.talk = talk;
    }

    /// The project shows, so its header's dot is right; `here`, on this view.
    pub fn set_shown(&mut self, read: bool, here: bool, cx: &mut Context<ArtifactsScreen>) {
        self.model.set_shown(read);
        if self.shown == here {
            return;
        }
        self.shown = here;
        if let Some((_, chat)) = self.room.as_ref().and_then(|room| room.chat.as_ref()) {
            chat.update(cx, |chat, cx| chat.set_shown(here, cx));
        }
        if !here {
            // Left, the artifact open closes with the view, as its page goes on the web.
            self.model.open(None);
            self.room = None;
        }
        cx.notify();
    }

    /// Back to every artifact, from the one open: whether there was one.
    pub fn back(&mut self, cx: &mut Context<ArtifactsScreen>) -> bool {
        let was = self.model.is_open();
        self.model.open(None);
        if was {
            cx.notify();
        }
        was
    }

    fn go(&self, id: &str, version: Option<u32>, then: Option<Then>) {
        self.model.open(Some(OpenArtifact {
            id: id.to_owned(),
            version,
            then,
        }));
    }

    /// The room of what is open, made as it is first drawn: its canvas, and its chat or the composer before it.
    fn enter(&mut self, shown: &Shown, cx: &mut Context<ArtifactsScreen>) {
        let id = shown.id().to_owned();
        let room = self.room.take().filter(|room| {
            // One drawing its first version was opened by its chat's task: its canvas arrived, the same chat goes on.
            room.id == id || shown.open.id == room.id
        });
        let mut room = room.unwrap_or_default();
        room.id = id.clone();
        let draft = draft_key::artifact(&id);
        let me = cx.weak_entity();
        match &shown.summary {
            Some(summary) => {
                let kept = room.canvas.take().filter(|canvas| {
                    canvas.screen.read(cx).model().open().canvas_id == summary.id
                        && canvas.open.then == shown.open.then
                });
                room.canvas = Some(match kept {
                    Some(mut canvas) => {
                        if canvas.open != shown.open {
                            canvas.open = shown.open.clone();
                            let version = shown.open.version;
                            canvas
                                .screen
                                .update(cx, |canvas, cx| canvas.go_to(version, cx));
                        }
                        canvas
                    }
                    None => OnCanvas {
                        open: shown.open.clone(),
                        screen: self.canvas(summary, &shown.open, &draft, cx),
                    },
                });
            }
            None => room.canvas = None,
        }
        let waiting = (shown.summary.as_ref())
            .and_then(|summary| self.model.queued(&summary.id))
            .is_some();
        match shown.chat.as_ref().filter(|_| !waiting) {
            Some(chat) => {
                let opened = shown.summary.as_ref().map(|summary| summary.id.clone());
                let kept = room
                    .chat
                    .take()
                    .filter(|(thread, _)| *thread == chat.thread_id);
                let chat = match kept {
                    Some(kept) => kept,
                    None => {
                        let on_canvas = Rc::new(move |canvas: &str, version, cx: &mut App| {
                            let _ = me.update(cx, |this, _| this.go(canvas, version, None));
                        });
                        let (live, goes) = (self.live.clone(), self.goes.clone());
                        let (saved, preferences) = (self.saved.clone(), self.preferences.clone());
                        let (thread, shows) = (chat.thread_id.clone(), self.shown);
                        let room = ArtifactRoom {
                            opened: opened.clone(),
                            on_canvas,
                        };
                        let screen = cx.new(|cx| {
                            let mut chat = TaskScreen::of_artifact(
                                thread,
                                draft,
                                room,
                                live,
                                goes,
                                saved,
                                &preferences,
                                cx,
                            );
                            chat.set_shown(shows, cx);
                            chat
                        });
                        // Read, or found it can't be: its composer takes over from the first.
                        cx.observe(&screen, |this: &mut ArtifactsScreen, chat, cx| {
                            if this.waits_for(&chat) && chat.read(cx).ready() {
                                cx.notify();
                            }
                        })
                        .detach();
                        (chat.thread_id.clone(), screen)
                    }
                };
                chat.1
                    .update(cx, |chat, cx| chat.set_opened(opened.as_deref(), cx));
                // What is written meanwhile, and the caret, go on in the first until the chat can take both.
                if let Some(first) = room.first.take_if(|_| chat.1.read(cx).ready())
                    && first.read(cx).writing()
                {
                    chat.1.update(cx, |chat, cx| chat.take_keys(cx));
                }
                room.chat = Some(chat);
            }
            None => {
                room.chat = None;
                if room.first.is_none() {
                    let (model, talk) = (self.model.clone(), self.talk.clone());
                    let (saved, goes) = (self.saved.clone(), self.goes.clone());
                    room.first = Some(
                        cx.new(|cx| FirstWords::new(model, &id, draft, talk, saved, goes, cx)),
                    );
                }
            }
        }
        self.room = Some(room);
    }

    /// The composer before `chat` still stands in its place.
    fn waits_for(&self, chat: &Entity<TaskScreen>) -> bool {
        self.room.as_ref().is_some_and(|room| {
            room.first.is_some() && room.chat.as_ref().is_some_and(|(_, one)| one == chat)
        })
    }

    fn canvas(
        &self,
        summary: &CanvasSummary,
        open: &OpenArtifact,
        draft: &str,
        cx: &mut Context<ArtifactsScreen>,
    ) -> Entity<CanvasScreen> {
        let (live, goes) = (self.live.clone(), self.goes.clone());
        let on = OpenCanvas {
            canvas_id: summary.id.clone(),
            version: open.version,
            follow: open.version.is_none(),
        };
        let draft = CanvasDraft {
            comments: self.comments.clone(),
            key: draft.to_owned(),
        };
        let me = cx.weak_entity();
        let settings = Place::on(
            self.model.workspace().id.clone(),
            Where::Project {
                project_id: self.model.project_id().to_owned(),
                search: ProjectSearch {
                    room: Some("settings".into()),
                    section: Some("code".into()),
                    automation: None,
                },
            },
        );
        let then = open.then;
        cx.new(|cx| {
            let close = move |_: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |this, cx| this.back(cx));
            };
            CanvasScreen::new(live, on, Some(draft), close, cx)
                .in_room(then, move |_, cx| goes.go(settings.clone(), cx))
        })
    }

    fn list(&self, cx: &mut Context<ArtifactsScreen>) -> Artifacts {
        let now = Timestamp::now();
        let (layout, filter) = LEFT.get();
        let (canvases, drawing) = (self.model.canvases(), self.model.drawing());
        let drawn = drawing.iter().map(|one| drawing_row_of(one, now));
        let props = ArtifactsProps {
            canvases: drawn
                .chain(canvases.iter().map(|one| row_of(one, now)))
                .collect(),
            layout: Some(layout),
            filter: Some(filter),
            loading: self.model.loading(),
            unanswered: self.model.unanswered(),
            error: self.model.error().map(Into::into),
        };
        let me = cx.weak_entity();
        let on = |then: fn(&mut ArtifactsScreen, &str, &mut Context<ArtifactsScreen>)| {
            let me = me.clone();
            move |row: &ArtifactRow, _: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |this, cx| then(this, &row.id, cx));
            }
        };
        Artifacts::new("artifacts", props)
            .on_open(on(|this, id, _| this.go(id, None, None)))
            .on_save_to(on(|this, id, _| this.go(id, None, Some(Then::Save))))
            .on_download(on(|this, id, _| this.go(id, None, Some(Then::Download))))
            .on_seen(on(|this, id, _| this.model.see(id)))
            .on_delete(on(|this, id, cx| {
                // One still being drawn has kept nothing.
                if this.model.canvases().iter().any(|one| one.id == id)
                    && let Some(host) = crate::features::browser::host::host(cx)
                {
                    host.forget_canvas(this.model.project_id(), id, cx);
                }
                this.model.remove(id);
            }))
            .on_layout(|layout, _, _| LEFT.set((layout, LEFT.get().1)))
            .on_filter(|filter, _, _| LEFT.set((LEFT.get().0, filter)))
    }

    /// Its one top row, in place of the project's: the artifact's, with its canvas's versions and actions at the end.
    fn head(
        &self,
        shown: &Shown,
        actions: Option<AnyElement>,
        cx: &mut Context<ArtifactsScreen>,
    ) -> ArtifactHead {
        let drawing = self.model.drawing();
        let canvases = self.model.canvases();
        let still = drawing.iter().map(|one| ArtifactHeadArtifact {
            id: one.task_id.clone().into(),
            title: one.title.clone().into(),
            drawing: true,
            stalled: one.working == Some(false),
        });
        let props = ArtifactHeadProps {
            current: shown.id().to_owned().into(),
            title: shown.title().into(),
            by: (shown.summary.as_ref()).map(|summary| by_of(summary).into()),
            artifacts: still
                .chain(canvases.iter().map(|one| ArtifactHeadArtifact {
                    id: one.id.clone().into(),
                    title: one.latest.title.clone().into(),
                    drawing: false,
                    stalled: false,
                }))
                .collect(),
        };
        let (backs, picks) = (cx.weak_entity(), cx.weak_entity());
        let back = BackCrumb::new("artifact-back", artifact_head_text().back, move |_, cx| {
            let _ = backs.update(cx, |this, cx| this.back(cx));
        })
        .kbd(words().app.projects.artifact_room.back_key);
        let bar = move |parts: Vec<AnyElement>| {
            let props = TitleBarProps {
                lights: Lights::None,
                controls: None,
            };
            let bar = TitleBar::new("artifact-bar", props);
            let bar = parts.into_iter().fold(bar, TitleBar::child);
            let end = el(&STYLES, "actions").tag("span");
            let actions = match actions {
                Some(actions) => end.element(actions),
                None => end,
            };
            bar.end(actions).into_any_element()
        };
        ArtifactHead::new("artifact-head", props, back, bar).on_pick(move |id, _, cx| {
            let _ = picks.update(cx, |this, _| this.go(&id, None, None));
        })
    }

    /// The edge of its chat, dragged: the width is the chat's own, and the artifact keeps the most of the window.
    fn edge(&self, width: f32, cx: &mut Context<ArtifactsScreen>) -> ResizeHandle {
        let me = cx.weak_entity();
        let hears = |then: fn(&BenchWidth, f64)| {
            let me = me.clone();
            move |width: f32, _: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |this, _| then(&this.width, f64::from(width)));
            }
        };
        let resets = me.clone();
        ResizeHandle::new(
            "artifact-chat-edge",
            ResizeHandleProps {
                value: width,
                min: self.width.min() as f32,
                max: self.width.max(None) as f32,
                label: words().app.projects.artifact_room.width.into(),
                ..ResizeHandleProps::default()
            },
        )
        .on_change(hears(BenchWidth::set))
        .on_commit(hears(BenchWidth::keep))
        .on_reset(move |_, cx| {
            let _ = resets.update(cx, |this, _| this.width.reset());
        })
    }

    fn draw_room(
        &mut self,
        shown: &Shown,
        window: &mut Window,
        cx: &mut Context<ArtifactsScreen>,
    ) -> AnyElement {
        self.enter(shown, cx);
        let text = &words().app.projects.artifact_room;
        self.width
            .resized(f64::from(f32::from(window.viewport_size().width)));
        let width = self.width.width(None) as f32;
        let room = self.room.as_ref().expect("the room just entered");
        let screen = room.canvas.as_ref().map(|canvas| canvas.screen.clone());
        let chat = match (&room.first, &room.chat) {
            (Some(first), _) => Some(first.clone().into_any_element()),
            (None, chat) => (chat.as_ref()).map(|(_, chat)| chat.clone().into_any_element()),
        };
        let (actions, panel) = match screen {
            Some(screen) => {
                let drawn = screen.update(cx, |screen, cx| screen.room(window, cx));
                (
                    Some(drawn.actions.into_any_element()),
                    drawn.panel.into_any_element(),
                )
            }
            // One whose chat stopped before publishing isn't busy, and says so.
            None if shown
                .drawn
                .as_ref()
                .is_some_and(|drawn| drawn.working == Some(false)) =>
            {
                (
                    None,
                    el(&STYLES, "drawing undrawn")
                        .child(El::new().tag("span").text(text.undrawn))
                        .into_any_element(),
                )
            }
            None => {
                let first = ArtifactDrawing::new("first-version", ArtifactDrawingScale::Room)
                    .title(shown.title())
                    .kicker(text.drawing);
                (
                    None,
                    el(&STYLES, "drawing").element(first).into_any_element(),
                )
            }
        };
        let chat = el(&STYLES, "chat")
            .tag("section")
            .style("width", format!("{width}px"))
            .on(div()
                .id("artifact-chat")
                .role(Role::Region)
                .aria_label(text.chat))
            .observed()
            .element(div().flex_1().min_h_0().children(chat))
            .child(el(&STYLES, "handle").styling(self.edge(width, cx)));
        el(&STYLES, "room")
            .element(self.head(shown, actions, cx))
            .child(
                el(&STYLES, "body")
                    .child(chat)
                    .child(el(&STYLES, "canvas").element(panel)),
            )
            .into_any_element()
    }
}

impl Render for ArtifactsScreen {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut Context<ArtifactsScreen>,
    ) -> impl IntoElement {
        let shown = self.model.shown();
        let view = self.list(cx);
        let view = match &shown {
            Some(shown) => view.open(self.draw_room(shown, window, cx)),
            None => {
                self.room = None;
                view
            }
        };
        div().size_full().child(view)
    }
}
