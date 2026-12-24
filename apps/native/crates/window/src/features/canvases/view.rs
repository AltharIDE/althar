//! A canvas beside a conversation, drawn (`CanvasHost.tsx`): the kit's `CanvasPanel`, its versions stepped with `[` and
//! `]`, its comments gathered in the conversation's draft, and what is on it by its kind: a document and a diagram in
//! Althar's own Markdown, a drawing and a picture as pictures, a page, boards and a file in its viewer in the app's web
//! content.
//!
//! Words of a document are selected in it, and a comment written then is on them.

use std::rc::Rc;
use std::sync::Arc;

use althar_client::HERE;
use althar_contract::{CanvasKind, CanvasSummary, CanvasVersionFacts};
use althar_kit::observe::Observe as _;
use althar_kit::text::{Selection, selectable};
use althar_kit_browser::{CommentBox, CommentBoxProps, PageBox, Room};
use althar_kit_reads::markdown::{Markdown, MarkdownSize};
use althar_kit_thread::canvas_panel::{
    CanvasPagePlace, CanvasPanel, CanvasPanelChip, CanvasPanelComment, CanvasPanelProps,
    CanvasPicture, CanvasRoom,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, FocusHandle, Image, ImageFormat,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Pixels, Render, Role,
    SMOOTH_SVG_SCALE_FACTOR, SharedString, Size, StatefulInteractiveElement as _, Styled as _,
    Subscription, Task, WeakEntity, Window, canvas, div, img, prelude::FluentBuilder as _, px,
    size,
};

use super::actions::{self, DownloadFormat, Downloading};
use super::artifacts::Then;
use super::model::{
    BoardsKey, CanvasModel, Drawn, OpenCanvas, Passage, keep_shown, number_of, on_board, pins_of,
    shown_before,
};
use super::passage::passage_in;
use super::save::SaveModel;
use crate::features::browser::host::{
    self, CanvasAt, CanvasDownload, CanvasNews, CanvasPlace, CanvasPointed, Chip, FileAt,
};
use crate::shared::composer::comments::{CommentOn, Comments, GatheredComment, Hearing};
use crate::shared::composer::picked::sized;
use crate::shared::files::shown::name_of;
use crate::shared::files::viewing::{Source, pieces_of, read_whole};
use crate::views::live::{Live, scope};
use crate::views::typed;

/// The conversation's draft, where comments on the canvas wait for the person's message.
#[derive(Clone)]
pub struct CanvasDraft {
    pub comments: Comments,
    pub key: String,
}

/// The room round a picture (`.picture`'s padding).
const ROUND: Pixels = px(20.);

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// The view a page or boards are drawn in, for the version it was made for.
struct Placed {
    at: CanvasAt,
    /// None where this computer can't draw it.
    place: Option<CanvasPlace>,
}

/// A picture's bytes, for the version it was read for.
struct Pictured {
    version: u32,
    /// None while it is read; an error where it can't be.
    image: Option<Result<Arc<Image>, ()>>,
    _reading: Task<()>,
}

/// A file in the viewer, for the version it was made for.
struct Filed {
    version: u32,
    /// None where this computer can't draw it.
    view: Option<AnyView>,
    /// It is still read, from a workspace elsewhere.
    reading: bool,
    _read: Task<()>,
    /// Reads what its page wants of it, for as long as it shows it.
    _pieces: Option<Task<()>>,
}

/// A comment being written on a part of a board.
struct Writing {
    pointed: Box<CanvasPointed>,
    /// The comment waiting in the draft that it changes, by its id and its note; none where it is a new one.
    comment: Option<(String, String)>,
    /// The version the part was pointed at on, and its title: the comment is on it, whatever shows by then.
    on: (u32, String),
}

pub struct CanvasScreen {
    model: CanvasModel,
    writing: Option<Writing>,
    /// The sent comment whose pin was last pressed, to bring into view in the list, and how many times one was.
    brought: Option<(String, u32)>,
    /// The part a pin's comment is on, being found again.
    finding: Task<()>,
    /// The room a board's view has, as it was last laid out.
    page_room: Room,
    draft: Option<CanvasDraft>,
    placed: Option<Placed>,
    pictured: Option<Pictured>,
    filed: Option<Filed>,
    /// The room a picture has, as it was last laid out.
    room: Option<Size<Pixels>>,
    /// The version whose view said it is drawn.
    drawn: Option<u32>,
    /// How many times a comment on all of it was asked for from its view's chip.
    comment_asked: u32,
    /// The chip its own view draws was pressed: acted on as the panel is drawn, which has the window.
    pressed: Option<Pressed>,
    /// What is selected in a document, the version it is of, and what of it a comment would be on: the last there was
    /// too, since pressing Comment may let go of it.
    selecting: Entity<Selection>,
    selecting_in: Option<u32>,
    passage: Option<Passage>,
    last_passage: Option<Passage>,
    focus: FocusHandle,
    on_close: Act,
    on_artifact: Option<Act>,
    /// In the artifact's own room, what its head offers.
    own: Option<InRoom>,
    _hearing: Option<Hearing>,
    _telling: Task<()>,
    _observing: Subscription,
}

/// What an artifact's own room has of it beside what is on it.
struct InRoom {
    then: Option<Then>,
    /// To the project's place for artifacts, in its settings.
    settings: Act,
    /// Its saving, once it is read.
    save: Option<Rc<SaveModel>>,
    downloading: Downloading,
    _download: Task<()>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pressed {
    Open,
    Close,
}

fn picture_format(entry: &str) -> Option<ImageFormat> {
    let extension = entry.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match extension.as_str() {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        "webp" => ImageFormat::Webp,
        "gif" => ImageFormat::Gif,
        "svg" => ImageFormat::Svg,
        "bmp" => ImageFormat::Bmp,
        _ => return None,
    })
}

impl CanvasScreen {
    /// A canvas beside a conversation, `on_close` as its Close is pressed; its comments wait in `draft`, where the
    /// conversation has one.
    pub fn new(
        live: Entity<Live>,
        open: OpenCanvas,
        draft: Option<CanvasDraft>,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
        cx: &mut Context<CanvasScreen>,
    ) -> CanvasScreen {
        let workspace = live.read(cx).workspace().clone();
        let (scope, telling) = scope(&workspace, cx);
        let model = CanvasModel::new(workspace, open, &scope);
        let changed = scope.clone();
        let hearing = draft
            .as_ref()
            .map(|draft| (draft.comments).subscribe(&draft.key, move || changed.changed()));
        let selecting = cx.new(|_| Selection::new());
        cx.observe(&selecting, |this, selecting, cx| {
            let selecting = selecting.read(cx);
            let passage = passage_in(&selecting.text(), &selecting.page());
            if passage != this.passage {
                if passage.is_some() {
                    this.last_passage = passage.clone();
                }
                this.passage = passage;
                cx.notify();
            }
        })
        .detach();
        CanvasScreen {
            selecting,
            selecting_in: None,
            passage: None,
            last_passage: None,
            model,
            writing: None,
            brought: None,
            finding: Task::ready(()),
            page_room: Room::default(),
            draft,
            placed: None,
            pictured: None,
            filed: None,
            room: None,
            drawn: None,
            comment_asked: 0,
            pressed: None,
            focus: cx.focus_handle(),
            on_close: Rc::new(on_close),
            on_artifact: None,
            own: None,
            _hearing: hearing,
            _telling: telling,
            _observing: cx.observe(&live, |_, _, cx| cx.notify()),
        }
    }

    /// Opens the artifact itself, as its name on the chip is pressed.
    pub fn on_artifact(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CanvasScreen {
        self.on_artifact = Some(Rc::new(on));
        self
    }

    /// In the artifact's own room ([`CanvasScreen::room`]): its head saves it, and downloads it, `then` open from the
    /// first where it was opened to; `settings` goes to the project's place for artifacts.
    pub fn in_room(
        mut self,
        then: Option<Then>,
        settings: impl Fn(&mut Window, &mut App) + 'static,
    ) -> CanvasScreen {
        self.own = Some(InRoom {
            then,
            settings: Rc::new(settings),
            save: None,
            downloading: Downloading::default(),
            _download: Task::ready(()),
        });
        self
    }

    /// Shows `version`, or follows the latest: its room was asked for it.
    pub fn go_to(&mut self, version: Option<u32>, cx: &mut Context<CanvasScreen>) {
        match version {
            Some(version) => self.model.show(version),
            None => self.model.follow(),
        }
        cx.notify();
    }

    /// Downloads the version shown, or puts away why the last download failed.
    fn download(&mut self, format: Option<DownloadFormat>, cx: &mut Context<CanvasScreen>) {
        let (summary, version) = (self.model.summary(), self.model.version());
        let words = self.model.text();
        let Some(room) = &mut self.own else { return };
        room.downloading = Downloading::default();
        cx.notify();
        let (Some(format), Some(summary), Some(version), Some(host)) =
            (format, summary, version, host::host(cx))
        else {
            return;
        };
        room.downloading.busy = true;
        let download = CanvasDownload {
            at: CanvasAt {
                project_id: summary.project_id,
                canvas_id: summary.id,
                version: number_of(&version),
                manifest: version.manifest,
                boards: false,
                chip: None,
            },
            name: summary.name,
            format,
            diagram: words.filter(|_| version.kind == CanvasKind::Mermaid),
        };
        let done = host.download(download, cx);
        room._download = cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(room) = &mut this.own {
                    room.downloading = Downloading {
                        busy: false,
                        failed: done.err().map(|why| (why, format)),
                    };
                    cx.notify();
                }
            });
        });
    }

    /// What its head offers of the version shown, before Comment.
    fn offers(
        &mut self,
        summary: &CanvasSummary,
        version: &CanvasVersionFacts,
        cx: &mut Context<CanvasScreen>,
    ) -> Vec<AnyElement> {
        let latest = self.model.latest();
        let downloads = host::host(cx).is_some_and(|host| host.downloads());
        let me = cx.weak_entity();
        let Some(room) = &mut self.own else {
            return Vec::new();
        };
        let model = (room.save).get_or_insert_with(|| {
            let open = room.then == Some(Then::Save);
            Rc::new(self.model.saving(summary, open))
        });
        let settings = room.settings.clone();
        let mut offers = vec![actions::save(model, summary, latest, move |window, cx| {
            settings(window, cx)
        })];
        if downloads {
            let on = Rc::new(
                move |format: Option<DownloadFormat>, _: &mut Window, cx: &mut App| {
                    let _ = me.update(cx, |this, cx| this.download(format, cx));
                },
            );
            let open = room.then == Some(Then::Download);
            offers.push(actions::download(version.kind, &room.downloading, open, on));
        }
        offers
    }

    pub fn model(&self) -> &CanvasModel {
        &self.model
    }

    /// Whether what is on the version shown is there to be looked at.
    pub fn is_drawn(&self) -> bool {
        let Some(version) = self.model.version().map(|version| number_of(&version)) else {
            return false;
        };
        match self.model.drawn() {
            Some(Drawn::Page | Drawn::Boards(_) | Drawn::File) => self.drawn == Some(version),
            Some(Drawn::Picture | Drawn::Svg(_)) => (self.pictured.as_ref())
                .is_some_and(|it| it.version == version && matches!(it.image, Some(Ok(_)))),
            Some(Drawn::Markdown(_)) => true,
            None => false,
        }
    }

    /// What the person wrote as they pressed Comment, on the words selected then or on all of it; what was selected is let
    /// go of, being the comment's now.
    fn comment(
        &mut self,
        note: &str,
        on: Option<&str>,
        cx: &mut Context<CanvasScreen>,
    ) -> Option<GatheredComment> {
        self.selecting
            .update(cx, |selecting, cx| selecting.clear(cx));
        let Some(text) = on else {
            return self.model.whole_comment(note);
        };
        let kept = self.last_passage.clone().filter(|kept| kept.text == text);
        let passage = kept.unwrap_or_else(|| Passage {
            text: text.to_owned(),
            heading: None,
        });
        self.model.passage_comment(note, &passage)
    }

    fn show(&mut self, version: u32, cx: &mut Context<CanvasScreen>) {
        self.model.show(version);
        cx.notify();
    }

    fn step(&mut self, by: i32, cx: &mut Context<CanvasScreen>) {
        self.model.step(by);
        cx.notify();
    }

    fn heard(&mut self, at: &CanvasAt, news: CanvasNews, cx: &mut Context<CanvasScreen>) {
        // What a view that has been let go of still says is of nothing here.
        if self.placed.as_ref().is_none_or(|placed| placed.at != *at) {
            return;
        }
        match news {
            CanvasNews::Drawn => self.drawn = Some(at.version),
            // Kept for the next time it shows; nothing here draws by it.
            CanvasNews::Shown(state) => return keep_shown(&at.canvas_id, &state),
            // Its comment opens, where there is a draft to keep it in.
            CanvasNews::Pointed(pointed) => match self.model.title_of(at.version) {
                Some(title) if self.draft.is_some() => {
                    self.writing = Some(Writing {
                        pointed,
                        comment: None,
                        on: (at.version, title),
                    });
                }
                _ => self.written(cx),
            },
            CanvasNews::Pin(n) => self.pinned(n, cx),
            CanvasNews::Key(key) => match key.as_str() {
                "escape" => self.written(cx),
                "older" => self.model.step(-1),
                "newer" => self.model.step(1),
                "comment" => self.comment_asked += 1,
                "open" => self.pressed = Some(Pressed::Open),
                "close" => self.pressed = Some(Pressed::Close),
                _ => {}
            },
        }
        cx.notify();
    }

    /// The comment is written, or set aside: its box goes, and the outline of what it is on.
    fn written(&mut self, cx: &mut Context<CanvasScreen>) {
        self.writing = None;
        if let Some(place) = self.placed.as_ref().and_then(|placed| placed.place.clone()) {
            place.hand.clear(cx);
        }
        cx.notify();
    }

    /// A pin pressed: a sent comment's shows it in the list under the canvas; one still in the draft opens again, where
    /// its part shows now, to change its words or take it away. It stays on the version, part and picture it was made on.
    fn pinned(&mut self, n: u32, cx: &mut Context<CanvasScreen>) {
        let drafts = (self.draft.as_ref())
            .map(|draft| draft.comments.comments_of(&draft.key))
            .unwrap_or_default();
        let sent = self.model.comments();
        let (_, numbers) = pins_of(&sent, &drafts, &self.model.open().canvas_id);
        let Some(mine) = drafts
            .into_iter()
            .find(|one| numbers.get(&one.id) == Some(&n))
        else {
            if let Some((id, _)) = numbers.into_iter().find(|(_, number)| *number == n) {
                let asked = self.brought.as_ref().map_or(0, |(_, asked)| *asked);
                self.brought = Some((id, asked + 1));
            }
            return;
        };
        let CommentOn::Canvas(spot) = &mine.on else {
            return;
        };
        let (Some(part), Some(place)) = (
            on_board(&spot.anchor),
            self.placed.as_ref().and_then(|placed| placed.place.clone()),
        ) else {
            return;
        };
        let on = (spot.version as u32, spot.title.clone());
        let found = place.hand.find(&part, cx);
        self.finding = cx.spawn(async move |this, cx| {
            let Some(pointed) = found.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.writing = Some(Writing {
                    pointed,
                    comment: Some((mine.id, mine.note)),
                    on,
                });
                cx.notify();
            });
        });
    }

    /// What was written on the part goes in the draft: a new comment with its picture, or an old one's words changed.
    fn write(&mut self, note: &str, cx: &mut Context<CanvasScreen>) {
        if let (Some(writing), Some(draft)) = (&self.writing, &self.draft) {
            if let Some((id, _)) = &writing.comment {
                draft.comments.rewrite(&draft.key, id, note, None);
            } else if let Some(on) =
                self.model
                    .part_comment(&writing.pointed.part, &writing.pointed.picked, &writing.on)
            {
                let crop = writing.pointed.crop.clone();
                draft
                    .comments
                    .save_page_comment(&draft.key, None, note, on, crop);
            }
        }
        self.written(cx);
    }

    /// Takes the comment being changed out of the draft.
    fn unwrite(&mut self, cx: &mut Context<CanvasScreen>) {
        if let (Some(writing), Some(draft)) = (&self.writing, &self.draft)
            && let Some((id, _)) = &writing.comment
        {
            draft.comments.drop_comment(&draft.key, id);
        }
        self.written(cx);
    }

    /// The comment being written on a part of a board, over the board: `n` is the number it will have.
    fn comment_box(&self, n: u32, cx: &mut Context<CanvasScreen>) -> Option<AnyElement> {
        let Writing {
            pointed, comment, ..
        } = self.writing.as_ref()?;
        let picked = &pointed.picked;
        let whole = picked.label == words().main.processes.overlay.whole_board;
        let element = if whole {
            &pointed.part.board
        } else {
            &picked.label
        };
        let id = comment.as_ref().map_or("new", |(id, _)| id);
        let me = cx.weak_entity();
        let (cancelled, removed) = (me.clone(), me.clone());
        let props = CommentBoxProps {
            at: PageBox {
                x: pointed.at.x as f32,
                y: pointed.at.y as f32,
                width: pointed.at.width as f32,
                height: pointed.at.height as f32,
            },
            room: self.page_room,
            n,
            element: element.clone().into(),
            size: sized(picked.rect.width, picked.rect.height).into(),
            default_value: comment
                .as_ref()
                .map(|(_, note)| note.clone())
                .unwrap_or_default(),
            existing: comment.is_some(),
        };
        let key = SharedString::from(format!("canvas-comment:{id}:{}", picked.selector));
        Some(
            CommentBox::new(key, props)
                .on_submit(move |note, _, cx| {
                    let _ = me.update(cx, |this, cx| this.write(&note, cx));
                })
                .on_cancel(move |_, cx| {
                    let _ = cancelled.update(cx, |this, cx| this.written(cx));
                })
                .on_remove(move |_, cx| {
                    let _ = removed.update(cx, |this, cx| this.unwrite(cx));
                })
                .into_any_element(),
        )
    }

    /// Keeps the size of the room a board's view has, for the box a comment is written in.
    fn measured_page(&self, cx: &mut Context<CanvasScreen>) -> impl IntoElement + use<> {
        let measured = cx.weak_entity();
        canvas(
            move |bounds, window, cx| {
                let room = Room {
                    width: bounds.size.width.into(),
                    height: bounds.size.height.into(),
                };
                let _ = measured.update(cx, |this, cx| {
                    if this.page_room != room {
                        let was = std::mem::replace(&mut this.page_room, room).width;
                        cx.notify();
                        althar_kit::css::measured_anew(Some(was), room.width, window);
                    }
                });
            },
            |_, (), _, _| (),
        )
        .absolute()
        .inset_0()
    }

    /// Where the keys were in a view that goes, as another version's takes its place, they stay the canvas's.
    fn keep_keys(&self, window: &mut Window, cx: &mut App) {
        if self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
    }

    /// The view of a page or of boards, made as its version first shows and let go with it.
    fn place(
        &mut self,
        at: CanvasAt,
        window: &mut Window,
        cx: &mut Context<CanvasScreen>,
    ) -> Option<CanvasPlace> {
        if self.placed.as_ref().is_none_or(|placed| placed.at != at) {
            if self.placed.is_some() {
                self.keep_keys(window, cx);
            }
            let me: WeakEntity<CanvasScreen> = cx.weak_entity();
            let of = at.clone();
            let hears = Rc::new(move |news: CanvasNews, cx: &mut App| {
                let _ = me.update(cx, |this, cx| this.heard(&of, news, cx));
            });
            // Boards show as they last did, at this version as at the one before it.
            let before = shown_before(&at.canvas_id);
            let place = host::host(cx).and_then(|host| host.canvas(at.clone(), before, hears, cx));
            // What was being written was on the view that goes.
            self.writing = None;
            self.placed = Some(Placed { at, place });
        }
        self.placed.as_ref()?.place.clone()
    }

    /// Where a version's file is read from where its workspace is another computer's, which has it: none for this one's,
    /// whose artifact store is here.
    fn away(&self, version: &CanvasVersionFacts) -> Option<Source> {
        (self.model.workspace().id != HERE).then(|| Source::Canvas {
            canvas_id: self.model.open().canvas_id.clone(),
            number: number_of(version),
        })
    }

    /// The version shown's file in the viewer, made as it first shows and let go with it.
    fn file(&mut self, cx: &mut Context<CanvasScreen>) -> Option<AnyView> {
        let version = self.model.version()?;
        let number = number_of(&version);
        if self
            .filed
            .as_ref()
            .is_none_or(|filed| filed.version != number)
        {
            let me = cx.weak_entity();
            let drawn = Rc::new(move |cx: &mut App| {
                let _ = me.update(cx, |this, cx| {
                    if this.filed.as_ref().is_some_and(|it| it.version == number) {
                        this.drawn = Some(number);
                        cx.notify();
                    }
                });
            });
            self.filed = Some(match self.away(&version) {
                None => {
                    let at = FileAt::Artifact {
                        manifest: version.manifest.clone(),
                        path: version.entry.clone(),
                    };
                    Filed {
                        version: number,
                        view: host::host(cx).and_then(|host| host.viewer(at, None, drawn, cx)),
                        reading: false,
                        _read: Task::ready(()),
                        _pieces: None,
                    }
                }
                Some(source) => {
                    let (workspace, entry) =
                        (self.model.workspace().clone(), version.entry.clone());
                    let reading = cx.spawn(async move |this, cx| {
                        let read = pieces_of(workspace, source, cx).await;
                        let _ = this.update(cx, |this, cx| {
                            let filed = this.filed.as_mut().filter(|it| it.version == number);
                            if let Some(filed) = filed {
                                filed.reading = false;
                                if let Ok((pieces, reading)) = read {
                                    let name = name_of(&entry).to_owned();
                                    let at = FileAt::Pieces { name, pieces };
                                    filed.view = host::host(cx)
                                        .and_then(|host| host.viewer(at, None, drawn, cx));
                                    filed._pieces = Some(reading);
                                }
                                cx.notify();
                            }
                        });
                    });
                    Filed {
                        version: number,
                        view: None,
                        reading: true,
                        _read: reading,
                        _pieces: None,
                    }
                }
            });
        }
        self.filed.as_ref()?.view.clone()
    }

    /// A picture of the version shown: a drawing's own words, or a file of the artifact store.
    fn picture(
        &mut self,
        drawn: &Drawn,
        window: &mut Window,
        cx: &mut Context<CanvasScreen>,
    ) -> Option<AnyElement> {
        let version = self.model.version()?;
        let number = number_of(&version);
        if self.pictured.as_ref().is_none_or(|it| it.version != number) {
            let (image, reading) = match (drawn, picture_format(&version.entry)) {
                (Drawn::Svg(svg), _) => (
                    Some(Ok(Arc::new(Image::from_bytes(
                        ImageFormat::Svg,
                        svg.clone().into_bytes(),
                    )))),
                    Task::ready(()),
                ),
                (_, Some(format)) => {
                    let away = self.away(&version);
                    let here = (away.is_none())
                        .then(|| host::host(cx))
                        .flatten()
                        .map(|host| host.canvas_file(&version.manifest, &version.entry, cx));
                    let workspace = self.model.workspace().clone();
                    let reading = cx.spawn(async move |this, cx| {
                        let bytes = match (here, away) {
                            (Some(here), _) => here.await,
                            (None, Some(away)) => read_whole(&workspace, &away, cx).await.ok(),
                            (None, None) => None,
                        };
                        let image = bytes
                            .map(|bytes| Arc::new(Image::from_bytes(format, bytes)))
                            .ok_or(());
                        let _ = this.update(cx, |this, cx| {
                            if let Some(it) =
                                this.pictured.as_mut().filter(|it| it.version == number)
                            {
                                it.image = Some(image);
                                cx.notify();
                            }
                        });
                    });
                    (None, reading)
                }
                (_, None) => (Some(Err(())), Task::ready(())),
            };
            self.pictured = Some(Pictured {
                version: number,
                image,
                _reading: reading,
            });
        }
        let image = self.pictured.as_ref()?.image.clone()?.ok()?;
        let title = SharedString::from(version.title.clone());
        // At its own size, or its room's where that is smaller (`max-width` and `max-height: 100%`, which a box as large
        // as what it holds can't say here): its room is as it was laid out last.
        // A drawing is made twice as large, for its lines to be smooth.
        let made = if image.format() == ImageFormat::Svg {
            SMOOTH_SVG_SCALE_FACTOR
        } else {
            1.
        };
        let own = (image.clone().use_render_image(window, cx))
            .map(|drawn| (drawn.size(0)).map(|side| (i32::from(side) as f32 / made).max(1.)));
        let picture = match (own, self.room) {
            (Some(own), Some(room)) => {
                let fit = (f32::from(room.width) / own.width)
                    .min(f32::from(room.height) / own.height)
                    .min(1.);
                img(image).w(px(own.width * fit)).h(px(own.height * fit))
            }
            // Not decoded, or nowhere to be yet.
            _ => img(image).size_0(),
        };
        let measured = cx.weak_entity();
        Some(
            div()
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .child(
                    canvas(
                        move |bounds, window, cx| {
                            let room = size(
                                (bounds.size.width - ROUND * 2.).max(px(1.)),
                                (bounds.size.height - ROUND * 2.).max(px(1.)),
                            );
                            let _ = measured.update(cx, |this, cx| {
                                if this.room.replace(room) != Some(room) {
                                    cx.notify();
                                    window.refresh_before_shown();
                                }
                            });
                        },
                        |_, (), _, _| (),
                    )
                    .absolute()
                    .inset_0(),
                )
                .child(CanvasPicture::new(
                    div()
                        .id("canvas-picture")
                        .role(Role::Image)
                        .aria_label(title)
                        .child(picture)
                        .observe(),
                ))
                .into_any_element(),
        )
    }

    /// Whether the picture of the version shown can't be read.
    fn unreadable(&self) -> bool {
        (self.pictured.as_ref()).is_some_and(|it| matches!(it.image, Some(Err(()))))
    }

    /// Its keys, from anywhere on the panel but a field: `[` and `]` step its versions, and boards take their tools and
    /// zoom as their ground does.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<CanvasScreen>) {
        let held = &event.keystroke.modifiers;
        if held.platform || held.control || held.alt || typed(window) {
            return;
        }
        match event.keystroke.key.as_str() {
            "[" => self.step(-1, cx),
            "]" => self.step(1, cx),
            key => {
                let boards = (self.placed.as_ref())
                    .filter(|placed| placed.at.boards)
                    .and_then(|placed| placed.place.clone());
                let (Some(place), Some(asked)) = (boards, BoardsKey::of(key, held.shift)) else {
                    return;
                };
                place.hand.asked(asked, cx);
            }
        }
        cx.stop_propagation();
    }
}

impl CanvasScreen {
    /// In its artifact's own room: its versions and what its head offers, for the end of the room's one row, and what is
    /// on it, edge to edge.
    pub fn room(&mut self, window: &mut Window, cx: &mut Context<CanvasScreen>) -> CanvasRoom {
        let CanvasRoom { actions, panel } = self.panel(window, cx).in_room(window, cx);
        CanvasRoom {
            actions,
            panel: self.keyed(panel, cx).into_any_element(),
        }
    }

    /// Its keys, round what draws it.
    fn keyed(&self, panel: AnyElement, cx: &mut Context<CanvasScreen>) -> impl IntoElement + use<> {
        div()
            .id("canvas")
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(panel)
    }

    fn panel(&mut self, window: &mut Window, cx: &mut Context<CanvasScreen>) -> CanvasPanel {
        self.model.refresh();
        match self.pressed.take() {
            Some(Pressed::Close) => {
                let close = self.on_close.clone();
                window.defer(cx, move |window, cx| close(window, cx));
            }
            Some(Pressed::Open) => {
                if let Some(open) = self.on_artifact.clone() {
                    window.defer(cx, move |window, cx| open(window, cx));
                }
            }
            None => {}
        }
        let (summary, version) = (self.model.summary(), self.model.version());
        let drawn = self.model.drawn();
        let sent = self.model.comments();
        let drafts = (self.draft.as_ref())
            .map(|draft| draft.comments.comments_of(&draft.key))
            .unwrap_or_default();
        let boards = matches!(drawn, Some(Drawn::Boards(_)));
        let (pins, numbers) = pins_of(&sent, &drafts, &self.model.open().canvas_id);
        let commentable = self.draft.is_some() && version.is_some();

        // A page or boards in a view of the app's; what the last kind needed goes with it.
        let placed = match (&drawn, &summary, &version) {
            (Some(Drawn::Page | Drawn::Boards(_)), Some(summary), Some(version)) => {
                let at = CanvasAt {
                    project_id: summary.project_id.clone(),
                    canvas_id: summary.id.clone(),
                    version: number_of(version),
                    manifest: version.manifest.clone(),
                    boards,
                    chip: (boards && self.own.is_none()).then(|| Chip {
                        title: version.title.clone(),
                        comment: commentable,
                    }),
                };
                self.place(at, window, cx)
            }
            _ => {
                if self.placed.take().is_some() {
                    self.keep_keys(window, cx);
                }
                None
            }
        };
        if let Some(place) = placed.as_ref().filter(|_| boards) {
            place.hand.pins(&pins, cx);
        }
        let picture = match &drawn {
            Some(on @ (Drawn::Picture | Drawn::Svg(_))) => self.picture(on, window, cx),
            _ => {
                self.pictured = None;
                None
            }
        };
        let file = if drawn == Some(Drawn::File) {
            self.file(cx)
        } else {
            self.filed = None;
            None
        };
        if self.is_drawn() {
            self.model.see();
        }

        // Another version's words are others: what was selected goes with those it was in.
        let shown = version.as_ref().map(number_of);
        if std::mem::replace(&mut self.selecting_in, shown) != shown
            && self.passage.take().is_some()
        {
            self.selecting
                .update(cx, |selecting, cx| selecting.clear(cx));
        }
        // Only a document's words are a passage: a diagram's are its drawing's.
        let document = (version.as_ref()).is_some_and(|it| it.kind == CanvasKind::Markdown);

        let words = words().kit.thread.canvas_panel;
        let failed = self.model.failed().or_else(|| {
            let web = matches!(drawn, Some(Drawn::Page | Drawn::Boards(_))) && placed.is_none();
            let reading = self.filed.as_ref().is_some_and(|it| it.reading);
            let unshown = drawn == Some(Drawn::File) && file.is_none() && !reading;
            (web || self.unreadable() || unshown).then(|| words.failed.to_owned())
        });
        let unshown = failed.is_some();
        let props = CanvasPanelProps {
            name: (summary.as_ref()).map_or_else(Default::default, |it| it.name.clone().into()),
            title: (version.as_ref()).map_or_else(Default::default, |it| it.title.clone().into()),
            version: version.as_ref().map_or(1, number_of),
            latest: self.model.latest(),
            newer: self.model.newer(),
            selected: (self.passage.as_ref())
                .filter(|_| document)
                .map(|passage| passage.text.clone().into()),
            comment_asked: self.comment_asked,
            comments: (sent.iter())
                .map(|one| CanvasPanelComment {
                    id: one.id.clone().into(),
                    version: one.version,
                    body: one.body.clone().into(),
                    place: one.place.clone().into(),
                    answered: one.answered,
                    answer: one.answer.clone().map(Into::into),
                    n: boards.then(|| numbers.get(&one.id).copied()).flatten(),
                })
                .collect(),
            chip: self.own.is_none().then(|| CanvasPanelChip {
                drawn_by_view: boards && failed.is_none(),
                apart: drawn == Some(Drawn::File),
            }),
            fill: matches!(
                drawn,
                Some(Drawn::Page | Drawn::Boards(_) | Drawn::File | Drawn::Picture | Drawn::Svg(_))
            ),
            loading: failed.is_none()
                && (self.model.loading() || self.filed.as_ref().is_some_and(|it| it.reading)),
            error: failed.map(Into::into),
            ..CanvasPanelProps::default()
        };
        let closed = self.on_close.clone();
        let mut panel = CanvasPanel::new("canvas-panel", props, move |window, cx| {
            closed(window, cx);
        })
        .on_version(cx.processor(|this, version: u32, _, cx| this.show(version, cx)));
        if let Some(open) = self.on_artifact.clone() {
            panel = panel.on_chip_open(move |window, cx| open(window, cx));
        }
        if let Some(draft) = self.draft.clone().filter(|_| commentable) {
            let me = cx.weak_entity();
            panel = panel.on_comment(move |note, on, _, cx| {
                let comment = me
                    .update(cx, |this, cx| this.comment(&note, on.as_deref(), cx))
                    .ok()
                    .flatten();
                if let Some(comment) = comment {
                    draft.comments.gather(&draft.key, comment);
                }
            });
        }
        if let Some(place) = placed.clone().filter(|_| boards) {
            panel = panel.on_comment_pick(move |id, _, cx| {
                let part = (sent.iter())
                    .find(|one| one.id == id)
                    .and_then(|one| on_board(&one.anchor));
                if let Some(part) = part {
                    place.hand.find(&part, cx).detach();
                }
            });
        }
        if let Some((id, asked)) = &self.brought {
            panel = panel.bring_into_view(id.clone(), *asked);
        }
        // The number a new comment will have, or the one it has.
        let n = (self.writing.as_ref())
            .and_then(|writing| writing.comment.as_ref())
            .and_then(|(id, _)| numbers.get(id).copied())
            .unwrap_or(numbers.len() as u32 + 1);
        let comment_box = self.comment_box(n, cx).filter(|_| boards);
        let page_room = boards.then(|| self.measured_page(cx));
        if self.own.is_some() {
            if let Some(place) = placed.clone() {
                panel = panel.on_reload(move |_, cx| place.hand.reload(cx));
            }
            if let (Some(summary), Some(version), false) = (&summary, &version, unshown) {
                for offer in self.offers(summary, version, cx) {
                    panel = panel.extra(offer);
                }
            }
        }
        let canvas_id = self.model.open().canvas_id.clone();
        let on = match (drawn, placed) {
            (Some(Drawn::Markdown(source)), _) => {
                let words = Markdown::new("canvas-words", source).size(MarkdownSize::Panel);
                Some(match document {
                    true => selectable(&self.selecting, words).into_any_element(),
                    false => words.into_any_element(),
                })
            }
            (_, Some(place)) => Some(
                CanvasPagePlace::new("canvas-page", canvas_id)
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .child(place.view)
                            .children(page_room)
                            // Over the view, from its corner.
                            .children(comment_box.map(|it| div().absolute().inset_0().child(it))),
                    )
                    .into_any_element(),
            ),
            (Some(Drawn::File), _) => {
                file.map(|file| div().size_full().child(file).into_any_element())
            }
            _ => picture,
        };
        panel.when_some(on, |panel, on| panel.child(on))
    }
}

impl Render for CanvasScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<CanvasScreen>) -> impl IntoElement {
        let panel = self.panel(window, cx).into_any_element();
        self.keyed(panel, cx)
    }
}
