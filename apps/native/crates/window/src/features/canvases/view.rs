//! A canvas beside a conversation, drawn (`CanvasHost.tsx`): the kit's `CanvasPanel`, its versions stepped with `[` and
//! `]`, its comments gathered in the conversation's draft, and what is on it by its kind: a document and a diagram in
//! Althar's own Markdown, a drawing and a picture as pictures, a page and boards in the app's web content.
//!
//! Not here yet: a comment written on a part of a board or on the words selected in a document (the kit has no comment
//! box, and Markdown no selection), a file in the viewer, saving to a repository, downloading, and the artifact's room.

use std::rc::Rc;
use std::sync::Arc;

use althar_kit_reads::markdown::{Markdown, MarkdownSize};
use althar_kit_thread::canvas_panel::{
    CanvasPagePlace, CanvasPanel, CanvasPanelChip, CanvasPanelComment, CanvasPanelProps,
    CanvasPicture,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, Image, ImageFormat, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Pixels, Render, Role, SMOOTH_SVG_SCALE_FACTOR,
    SharedString, Size, StatefulInteractiveElement as _, Styled as _, Subscription, Task,
    WeakEntity, Window, canvas, div, img, prelude::FluentBuilder as _, px, size,
};

use super::model::{CanvasModel, Drawn, OpenCanvas, number_of, pins_of};
use crate::features::browser::host::{self, CanvasAt, CanvasNews, CanvasPlace, Chip};
use crate::shared::composer::comments::{Comments, Hearing};
use crate::views::live::{Live, scope};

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

pub struct CanvasScreen {
    model: CanvasModel,
    draft: Option<CanvasDraft>,
    placed: Option<Placed>,
    pictured: Option<Pictured>,
    /// The room a picture has, as it was last laid out.
    room: Option<Size<Pixels>>,
    /// The version whose view said it is drawn.
    drawn: Option<u32>,
    /// How many times a comment on all of it was asked for from its view's chip.
    comment_asked: u32,
    /// The chip its own view draws was pressed: acted on as the panel is drawn, which has the window.
    pressed: Option<Pressed>,
    focus: FocusHandle,
    on_close: Act,
    on_artifact: Option<Act>,
    _hearing: Option<Hearing>,
    _telling: Task<()>,
    _observing: Subscription,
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
        CanvasScreen {
            model,
            draft,
            placed: None,
            pictured: None,
            room: None,
            drawn: None,
            comment_asked: 0,
            pressed: None,
            focus: cx.focus_handle(),
            on_close: Rc::new(on_close),
            on_artifact: None,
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

    pub fn model(&self) -> &CanvasModel {
        &self.model
    }

    /// Whether what is on the version shown is there to be looked at.
    pub fn is_drawn(&self) -> bool {
        let Some(version) = self.model.version().map(|version| number_of(&version)) else {
            return false;
        };
        match self.model.drawn() {
            Some(Drawn::Page | Drawn::Boards(_)) => self.drawn == Some(version),
            Some(Drawn::Picture | Drawn::Svg(_)) => (self.pictured.as_ref())
                .is_some_and(|it| it.version == version && matches!(it.image, Some(Ok(_)))),
            Some(Drawn::Markdown(_) | Drawn::File) => true,
            None => false,
        }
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
            // No comment box in the kit yet: the outline goes again.
            CanvasNews::Pointed(_) => {
                if let Some(place) = self.placed.as_ref().and_then(|placed| placed.place.clone()) {
                    place.hand.clear(cx);
                }
            }
            CanvasNews::Pin(_) => {}
            CanvasNews::Key(key) => match key.as_str() {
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

    /// The view of a page or of boards, made as its version first shows and let go with it.
    fn place(&mut self, at: CanvasAt, cx: &mut Context<CanvasScreen>) -> Option<CanvasPlace> {
        if self.placed.as_ref().is_none_or(|placed| placed.at != at) {
            let me: WeakEntity<CanvasScreen> = cx.weak_entity();
            let of = at.clone();
            let hears = Rc::new(move |news: CanvasNews, cx: &mut App| {
                let _ = me.update(cx, |this, cx| this.heard(&of, news, cx));
            });
            let place = host::host(cx).and_then(|host| host.canvas(at.clone(), hears, cx));
            self.placed = Some(Placed { at, place });
        }
        self.placed.as_ref()?.place.clone()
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
                    let read = host::host(cx)
                        .map(|host| host.canvas_file(&version.manifest, &version.entry, cx));
                    let reading = cx.spawn(async move |this, cx| {
                        let bytes = match read {
                            Some(read) => read.await,
                            None => None,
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
                        move |bounds, _, cx| {
                            let room = size(
                                (bounds.size.width - ROUND * 2.).max(px(1.)),
                                (bounds.size.height - ROUND * 2.).max(px(1.)),
                            );
                            let _ = measured.update(cx, |this, cx| {
                                if this.room.replace(room) != Some(room) {
                                    cx.notify();
                                }
                            });
                        },
                        |_, (), _, _| (),
                    )
                    .absolute()
                    .inset_0(),
                )
                .child(CanvasPicture::new(
                    picture
                        .id("canvas-picture")
                        .role(Role::Image)
                        .aria_label(title),
                ))
                .into_any_element(),
        )
    }

    /// Whether the picture of the version shown can't be read.
    fn unreadable(&self) -> bool {
        (self.pictured.as_ref()).is_some_and(|it| matches!(it.image, Some(Err(()))))
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<CanvasScreen>) {
        let held = &event.keystroke.modifiers;
        if held.platform || held.control || held.alt {
            return;
        }
        match event.keystroke.key.as_str() {
            "[" => self.step(-1, cx),
            "]" => self.step(1, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for CanvasScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<CanvasScreen>) -> impl IntoElement {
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
                    boards: boards.then(|| Chip {
                        title: version.title.clone(),
                        comment: commentable,
                    }),
                };
                self.place(at, cx)
            }
            _ => {
                self.placed = None;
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
        if self.is_drawn() {
            self.model.see();
        }

        let words = words().kit.thread.canvas_panel;
        let failed = self.model.failed().or_else(|| {
            let web = matches!(drawn, Some(Drawn::Page | Drawn::Boards(_))) && placed.is_none();
            // A file has no viewer beside a conversation yet.
            (web || self.unreadable() || drawn == Some(Drawn::File))
                .then(|| words.failed.to_owned())
        });
        let props = CanvasPanelProps {
            name: (summary.as_ref()).map_or_else(Default::default, |it| it.name.clone().into()),
            title: (version.as_ref()).map_or_else(Default::default, |it| it.title.clone().into()),
            version: version.as_ref().map_or(1, number_of),
            latest: self.model.latest(),
            newer: self.model.newer(),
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
            chip: Some(CanvasPanelChip {
                drawn_by_view: boards && failed.is_none(),
                apart: drawn == Some(Drawn::File),
            }),
            fill: matches!(
                drawn,
                Some(Drawn::Page | Drawn::Boards(_) | Drawn::Picture | Drawn::Svg(_))
            ),
            loading: failed.is_none() && self.model.loading(),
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
            panel = panel.on_comment(move |note, _, _, cx| {
                let comment = me
                    .read_with(cx, |this, _| this.model.whole_comment(&note))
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
                    .and_then(|one| super::model::on_board(&one.anchor));
                if let Some(part) = part {
                    place.hand.find(&part, cx);
                }
            });
        }
        let canvas_id = self.model.open().canvas_id.clone();
        let on = match (drawn, placed) {
            (Some(Drawn::Markdown(source)), _) => Some(
                Markdown::new("canvas-words", source)
                    .size(MarkdownSize::Panel)
                    .into_any_element(),
            ),
            (_, Some(place)) => Some(
                CanvasPagePlace::new("canvas-page", canvas_id)
                    .child(div().absolute().inset_0().child(place.view))
                    .into_any_element(),
            ),
            _ => picture,
        };
        div()
            .id("canvas")
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(panel.when_some(on, |panel, on| panel.child(on)))
    }
}
