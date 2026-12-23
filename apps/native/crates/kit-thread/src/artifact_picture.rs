//! `thread/Canvas/ArtifactPicture`: an artifact in the thread that started it (ADR-104): the artifact itself, as
//! large as the conversation, as a picture, with a caption that says what it is and where it stands, and the ways to
//! it: Beside opens it beside the conversation, Open takes the person to it in its room, where they talk to it. While
//! its chat draws the first version, the picture is the room's own drawing, small. A later version arrives where it
//! started as a picture of its own, saying so; the earlier fold to a line that points on.
//!
//! Not yet as the web's:
//! - the title's `title` (its whole name as a tooltip, where it is cut) is not shown;
//! - the well's height is worked out here from the picture's width, measured as it is drawn (so from the frame after
//!   the first): Taffy takes a box with a ratio and a `max-height` as narrow as that height allows, where CSS keeps
//!   its `width: 100%` and lets the ratio go; and the engine doesn't read `aspect-ratio: auto`, which the well with
//!   nothing to show sets, so the ratio is dropped inline there;
//! - a picture that says no size of its own (an SVG with a `viewBox` alone) is as wide as the well lets it and as
//!   tall as its shape makes that, which a browser works out from the document and the engine's `<img>` doesn't: its
//!   width and ratio are set inline, from its `viewBox`;
//! - the web's `text` override is not carried.

use std::{cell::Cell, rc::Rc, sync::Arc};

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{
        Icon, IconName,
        picture::{Picture, addressed, read},
    },
    primitives::{Button, ButtonSize, ButtonVariant, LiveDot, Pressable},
};
use althar_kit_reads::{
    lightbox::{natural_size, svg_of},
    shell::CanvasKind,
};
use althar_words::words;
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ObjectFit, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window, canvas,
    div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::artifact_drawing::{ArtifactDrawing, ArtifactDrawingScale};

static STYLES: Module = Module::new("thread/Canvas/ArtifactPicture.module.css");

/// Each kind's glyph, where there is no picture of it to show.
fn glyph_of(kind: CanvasKind) -> IconName {
    match kind {
        CanvasKind::Markdown | CanvasKind::File => IconName::File,
        CanvasKind::Mermaid | CanvasKind::Svg => IconName::Canvas,
        CanvasKind::Picture => IconName::Image,
        CanvasKind::Html => IconName::Globe,
        CanvasKind::Boards => IconName::Boards,
    }
}

/// A later version has come since, below.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Folded {
    pub latest: f64,
}

/// What a story's JSON gives an artifact's picture.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ArtifactPictureProps {
    pub title: SharedString,
    /// Its latest version; none while its chat draws the first.
    pub version: Option<f64>,
    /// Its chat is at work: on the first version, or on the next.
    pub drawing: bool,
    /// Its chat asks the person something before anything is drawn.
    pub asks: bool,
    /// When its latest version came: 2m ago.
    pub when: Option<SharedString>,
    /// A picture of its latest version as drawn; without one, its kind's glyph.
    pub picture: Option<SharedString>,
    pub kind: CanvasKind,
    /// What its latest version changed, in its chat's line.
    pub note: Option<SharedString>,
    /// This picture is of a version that came later than the artifact started: it says so over it.
    pub arrived: Option<f64>,
    /// A later version has come since, below: this one folds to a line.
    pub folded: Option<Folded>,
}

impl Default for ArtifactPictureProps {
    fn default() -> ArtifactPictureProps {
        ArtifactPictureProps {
            title: SharedString::default(),
            version: None,
            drawing: false,
            asks: false,
            when: None,
            picture: None,
            kind: CanvasKind::Boards,
            note: None,
            arrived: None,
            folded: None,
        }
    }
}

/// What stands in the picture's well.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Well {
    /// Its chat draws the first version: the room's drawing, small.
    First,
    /// A picture of its latest version.
    Picture,
    /// No picture of it to show: its kind's glyph.
    Glyph,
}

impl ArtifactPictureProps {
    /// It folds to a line: a later version came, and this one was drawn.
    fn folds(&self) -> Option<(f64, Folded)> {
        self.version.zip(self.folded)
    }

    fn well(&self) -> Well {
        match (self.version, &self.picture) {
            (None, _) => Well::First,
            (Some(_), Some(_)) => Well::Picture,
            (Some(_), None) => Well::Glyph,
        }
    }

    /// How tall its well is in a picture `width` wide, as `.well` says it: 16:9 and at most 340 px; while its chat
    /// draws the first, a third as tall as it is wide, between 140 and 240 px; with nothing to show, a strip of its
    /// own height.
    fn well_height(&self, width: f32) -> Option<f32> {
        match self.well() {
            Well::First => Some((width / 3.).clamp(140., 240.)),
            Well::Picture => Some((width * 9. / 16.).min(340.)),
            Well::Glyph => None,
        }
    }

    /// The note under its caption: what its latest version changed, once there is one.
    fn noted(&self) -> Option<SharedString> {
        self.note
            .clone()
            .filter(|note| !note.is_empty() && self.version.is_some())
    }
}

/// Where it stands, as its caption says it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Standing {
    /// Its chat is at work.
    Live(String),
    /// Its chat asks before anything is drawn.
    Asks(String),
    /// Its version and when, or that it isn't drawn.
    Version(String),
}

/// An SVG document's shape, as its root's `viewBox` says it: its width and height.
fn view_box(svg: &str) -> Option<(f32, f32)> {
    let root = &svg[svg.find("<svg")?..];
    let root = &root[..root.find('>')?];
    let at = root.find("viewBox=\"")? + "viewBox=\"".len();
    let value = &root[at..];
    let mut parts = value[..value.find('"')?]
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .map(str::parse::<f32>);
    let (_, _, width, height) = (
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    );
    (width > 0. && height > 0.).then_some((width, height))
}

/// The well's padding, on every side.
const PADDING: f32 = 12.;

/// How large a picture shows in a well `width` by `height`: its own size, or the most of it that fits, at its shape
/// (`.image`'s `max-width`, `max-height` and `object-fit: contain`).
fn fitted((wide, tall): (f32, f32), width: f32, height: f32) -> (f32, f32) {
    let (most, highest) = (width - 2. * PADDING, height - 2. * PADDING);
    let by = 1f32.min(most / wide).min(highest / tall);
    (wide * by, tall * by)
}

/// The picture at an address of Althar's own, in its well: nothing until it is read, as an `<img>` has no size till then.
fn shot(image: El, src: &str, width: Option<f32>, height: Option<f32>, cx: &App) -> El {
    let Some(shown) = addressed(src) else {
        return image;
    };
    let own = read(src, cx).map(|read| {
        let size = read.size(0);
        (size.width.0 as f32, size.height.0 as f32)
    });
    let sized = (own.filter(|(wide, tall)| *wide > 0. && *tall > 0.))
        .zip(width.zip(height))
        .map(|(own, (width, height))| fitted(own, width, height));
    match sized {
        Some((wide, tall)) => image
            .style("width", format!("{wide}px"))
            .style("height", format!("{tall}px"))
            .element(
                shown
                    .size_full()
                    .rounded(px(6.))
                    .object_fit(ObjectFit::Fill),
            ),
        None => image
            .style("box-shadow", "none")
            .element(shown.size(px(1.))),
    }
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// An artifact in the thread that started it.
#[derive(IntoElement)]
pub struct ArtifactPicture {
    id: ElementId,
    props: ArtifactPictureProps,
    on_beside: Option<Then>,
    on_open: Option<Then>,
}

impl ArtifactPicture {
    pub fn new(id: impl Into<ElementId>, props: ArtifactPictureProps) -> ArtifactPicture {
        ArtifactPicture {
            id: id.into(),
            props,
            on_beside: None,
            on_open: None,
        }
    }

    /// Opens it beside the conversation; absent while there is nothing drawn to open there.
    pub fn on_beside(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ArtifactPicture {
        self.on_beside = Some(Rc::new(on));
        self
    }

    /// Takes the person to it, in its room.
    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ArtifactPicture {
        self.on_open = Some(Rc::new(on));
        self
    }
}

fn standing(props: &ArtifactPictureProps) -> Standing {
    let t = words().kit.thread.artifact_picture;
    match (props.drawing, props.version) {
        (true, None) => Standing::Live(t.drawing.to_owned()),
        (true, Some(version)) => Standing::Live(t.drawing_next(version + 1.)),
        (false, None) if props.asks => Standing::Asks(t.asks.to_owned()),
        (false, None) => Standing::Version(t.not_drawn.to_owned()),
        (false, Some(version)) => Standing::Version(t.version(version, props.when.as_deref())),
    }
}

fn icon(name: IconName, size: f32) -> El {
    El::new().tag("svg").styling(Icon::new(name).size(size))
}

impl RenderOnce for ArtifactPicture {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let ArtifactPicture {
            id,
            props,
            on_beside,
            on_open,
        } = self;
        let t = words().kit.thread.artifact_picture;
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
        // Its picture and its folded line open it beside the conversation, or in its room where they can't.
        let near = on_beside.clone().or(on_open.clone());
        let press = |what: &str,
                     class: &'static str,
                     name: SharedString,
                     window: &mut Window,
                     cx: &mut App| {
            let press = child(what);
            let near = near.clone();
            let (host, pointer) = Pressable {
                on_click: near.map(|near| {
                    Rc::new(
                        move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                            near(window, cx)
                        },
                    ) as _
                }),
                ..Pressable::new(
                    press.clone(),
                    name,
                    forced::take(Kind::new("button").attr("class", class)),
                )
            }
            .build(window, cx);
            el(&STYLES, class)
                .tag("button")
                .id(press)
                .pointer(pointer)
                .on(host)
                .observed()
        };

        if let Some((version, folded)) = props.folds() {
            let said = t.version(version, None);
            let name: SharedString = format!("{} {said}", props.title).into();
            return el(&STYLES, "folded")
                .child(
                    el(&STYLES, "foldedTile")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .child(icon(IconName::Boards, 12.)),
                )
                .child(
                    press("name", "foldedName", name, window, cx)
                        .child(
                            el(&STYLES, "foldedTitle")
                                .tag("span")
                                .text(props.title.clone()),
                        )
                        .text(format!(" {said}")),
                )
                .child(
                    el(&STYLES, "foldedOn")
                        .tag("span")
                        .text(t.below(folded.latest)),
                );
        }

        let well = props.well();
        let first = well == Well::First;
        // How wide it is, as it was last drawn.
        let wide: Rc<Cell<Option<f32>>> = window
            .use_keyed_state((id.clone(), "wide"), cx, |_, _| Rc::new(Cell::new(None)))
            .read(cx)
            .clone();
        let wide_now = wide.get();
        let height = wide_now.and_then(|width| props.well_height(width));
        let measure = canvas(
            move |bounds, window, _| {
                let width = f32::from(bounds.size.width);
                if wide.get() != Some(width) {
                    wide.set(Some(width));
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .w_full();
        let mut frame = press(
            "well",
            "well",
            t.open_named(&props.title).into(),
            window,
            cx,
        );
        frame = match (height, well) {
            (Some(height), _) => frame
                .style("aspect-ratio", "initial")
                .style("height", format!("{height}px")),
            (None, Well::Glyph) => frame.style("aspect-ratio", "initial"),
            (None, _) => frame,
        };
        frame = match well {
            // Moving only while its chat works: stopped, or asking, it stands still.
            Well::First => frame.attr("data-first", "true").element(
                ArtifactDrawing::new(child("drawing"), ArtifactDrawingScale::Card)
                    .still(!props.drawing),
            ),
            Well::Picture => {
                let image = el(&STYLES, "image").tag("img");
                frame.child(match props.picture.as_deref().and_then(svg_of) {
                    Some(svg) => {
                        // With no size of its own, as wide as the well lets it, at its shape.
                        let shape = match natural_size(&svg) {
                            Some(_) => None,
                            None => view_box(&svg),
                        };
                        image
                            .when_some(shape, |image, (width, height)| {
                                image
                                    .style("width", "100%")
                                    .style("aspect-ratio", format!("{width} / {height}"))
                                    .style("max-height", "none")
                            })
                            .element(Picture::new(svg))
                    }
                    None => match props.picture.as_deref() {
                        Some(src) => shot(image, src, wide_now, height, cx),
                        None => image,
                    },
                })
            }
            Well::Glyph => frame.attr("data-empty", "true").child(
                el(&STYLES, "glyph")
                    .tag("span")
                    .child(icon(glyph_of(props.kind), 28.)),
            ),
        };

        let mut actions = el(&STYLES, "actions").tag("span");
        if let (Some(beside), false) = (on_beside, first) {
            actions = actions.element(
                Button::new(child("beside"), t.beside)
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Quiet)
                    .icon(IconName::Beside)
                    .on_click(move |_, window, cx| beside(window, cx)),
            );
        }
        let mut open = Button::new(child("open"), t.open)
            .size(ButtonSize::Small)
            .variant(ButtonVariant::Quiet);
        if let Some(on) = on_open {
            open = open.on_click(move |_, window, cx| on(window, cx));
        }
        actions = actions.element(open);

        let caption = el(&STYLES, "caption")
            .tag("figcaption")
            .child(icon(IconName::Boards, 13.))
            .child(
                el(&STYLES, "title")
                    .tag("span")
                    .attr("title", props.title.clone())
                    .text(props.title.clone()),
            )
            .child(match standing(&props) {
                Standing::Live(said) => el(&STYLES, "live")
                    .tag("span")
                    .element(LiveDot::new(child("live")))
                    .text(said),
                Standing::Asks(said) => el(&STYLES, "asks").tag("span").text(said),
                Standing::Version(said) => el(&STYLES, "version").tag("span").text(said),
            })
            .child(actions);

        el(&STYLES, "picture")
            .tag("figure")
            .on(div().id(child("figure")).role(Role::Figure))
            .observed()
            .when_some(props.arrived, |picture, arrived| {
                picture.child(
                    el(&STYLES, "arrived")
                        .tag("span")
                        .child(icon(IconName::Boards, 12.))
                        .text(t.arrived(arrived)),
                )
            })
            .child(frame)
            .child(caption)
            .when_some(props.noted(), |picture, note| {
                picture.child(el(&STYLES, "note").tag("p").text(note))
            })
            .style("position", "relative")
            .element(measure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture smaller than its well keeps its size; a larger one takes the most of it that fits, at its shape.
    #[test]
    fn a_picture_fits_its_well_at_its_shape() {
        assert_eq!(fitted((200., 100.), 624., 340.), (200., 100.));
        assert_eq!(fitted((1200., 600.), 624., 340.), (600., 300.));
        assert_eq!(fitted((632., 1264.), 624., 340.), (158., 316.));
    }

    const TITLE: &str = "App Store and Play screenshots";

    fn picture(json: &str) -> ArtifactPictureProps {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn draws_while_its_chat_draws_the_first_version() {
        let props = picture(&format!(
            r#"{{ "title": "{TITLE}", "version": null, "drawing": true }}"#
        ));
        assert_eq!(standing(&props), Standing::Live("Drawing".to_owned()));
        assert_eq!(props.well(), Well::First);
        assert_eq!(props.folds(), None);
    }

    #[test]
    fn shows_its_latest_version_and_says_when() {
        let props = picture(&format!(
            r#"{{ "title": "{TITLE}", "version": 2, "drawing": false, "when": "1m ago", "picture": "data:,",
                 "note": "Headlines" }}"#
        ));
        assert_eq!(
            standing(&props),
            Standing::Version("v2 · 1m ago".to_owned())
        );
        assert_eq!(props.noted().as_deref(), Some("Headlines"));
        assert_eq!(props.well(), Well::Picture);
        assert_eq!(
            words().kit.thread.artifact_picture.open_named(TITLE),
            format!("Open {TITLE}")
        );
    }

    #[test]
    fn says_it_isnt_drawn_where_its_chat_stopped_before_the_first_version_or_that_it_asks() {
        let stopped = picture(&format!(
            r#"{{ "title": "{TITLE}", "version": null, "drawing": false, "note": "Nothing yet" }}"#
        ));
        assert_eq!(
            standing(&stopped),
            Standing::Version("Not drawn yet".to_owned())
        );
        // nothing drawn: no note of what a version changed
        assert_eq!(stopped.noted(), None);
        let asks = ArtifactPictureProps {
            asks: true,
            ..stopped
        };
        assert_eq!(standing(&asks), Standing::Asks("Asks you".to_owned()));
    }

    #[test]
    fn says_the_next_version_is_coming_while_its_chat_works_and_a_later_one_arrived() {
        let props = picture(&format!(
            r#"{{ "title": "{TITLE}", "version": 2, "drawing": true, "arrived": 2, "picture": null,
                 "kind": "markdown" }}"#
        ));
        assert_eq!(standing(&props), Standing::Live("Drawing v3".to_owned()));
        assert_eq!(props.well(), Well::Glyph);
        assert_eq!(glyph_of(props.kind), IconName::File);
        assert_eq!(
            words().kit.thread.artifact_picture.arrived(2.),
            "Its chat drew v2"
        );
    }

    #[test]
    fn folds_to_a_line_once_a_later_version_came() {
        let props = picture(&format!(
            r#"{{ "title": "{TITLE}", "version": 1, "drawing": false, "folded": {{ "latest": 2 }} }}"#
        ));
        let (version, folded) = props.folds().expect("folded");
        let t = words().kit.thread.artifact_picture;
        assert_eq!(t.version(version, None), "v1");
        assert_eq!(t.below(folded.latest), "v2 below");
        // Not while nothing is drawn: the first version's drawing stays a picture.
        let first = ArtifactPictureProps {
            version: None,
            ..props
        };
        assert_eq!(first.folds(), None);
    }

    #[test]
    fn keeps_its_well_as_tall_as_its_width_asks() {
        let drawn = picture(r#"{ "title": "A", "version": 1, "picture": "data:," }"#);
        assert_eq!(drawn.well_height(700.), Some(340.));
        assert_eq!(drawn.well_height(320.), Some(180.));
        let first = picture(r#"{ "title": "A", "version": null, "drawing": true }"#);
        assert_eq!(first.well_height(700.), Some(700. / 3.));
        assert_eq!(first.well_height(300.), Some(140.));
        assert_eq!(first.well_height(900.), Some(240.));
        let none = picture(r#"{ "title": "A", "version": 1 }"#);
        assert_eq!(none.well_height(700.), None);
    }

    #[test]
    fn reads_a_pictures_shape_from_its_view_box() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 280"><rect/></svg>"#;
        assert_eq!(view_box(svg), Some((480., 280.)));
        assert_eq!(natural_size(svg), None);
        assert_eq!(view_box(r#"<svg viewBox="0,0,16,9"/>"#), Some((16., 9.)));
        assert_eq!(
            view_box(r#"<svg width="4" height="4"><rect viewBox="0 0 1 1"/></svg>"#),
            None
        );
        assert_eq!(view_box(r#"<svg viewBox="0 0 0 9">"#), None);
    }

    #[test]
    fn shows_boards_glyph_where_no_kind_is_given() {
        assert_eq!(ArtifactPictureProps::default().kind, CanvasKind::Boards);
        assert_eq!(glyph_of(CanvasKind::Boards), IconName::Boards);
        assert_eq!(glyph_of(CanvasKind::Html), IconName::Globe);
        assert_eq!(glyph_of(CanvasKind::Picture), IconName::Image);
        assert_eq!(glyph_of(CanvasKind::Svg), IconName::Canvas);
    }
}
