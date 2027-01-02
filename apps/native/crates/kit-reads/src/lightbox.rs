//! `thread/Lightbox`: images at full size, over everything, and the picture a reference draws (`ImageView`).
//!
//! A modal dialog: focus stays inside it while it is open, Escape or a press outside closes it, and focus goes back to
//! what had it. With a set, the arrow keys and the buttons beside the name move between them, and the position is
//! said. A press or Z shows the picture at its actual size, scrolling where it is larger than the window.
//!
//! The frame's size is worked out here as Lightbox.module.css works it out (`.image`'s `min()` of the picture's own
//! width, the window's and the height the caption leaves, at the picture's shape): the engine reads neither
//! `aspect-ratio` nor `calc()` of a custom property times a length. The caption's height is measured as it is drawn,
//! as the web's observer measures it.

use std::{
    cell::RefCell,
    collections::HashSet,
    hash::{DefaultHasher, Hash as _, Hasher as _},
    rc::Rc,
    sync::Arc,
};

use althar_kit::{
    aria::{Aria, AriaExt as _, Live},
    css::{El, Module, el},
    foundations::{
        IconName,
        picture::{Picture, addressed, still},
    },
    motion::leave_behind::{Goes, modal_part},
    observe::{Observe as _, ObservePart as _},
    primitives::{
        ActionButton, ActionTone, InLayer, Layer, OnEscape, Tabbing as _, WithOverlay, after_frame,
        current_layer, loop_tab,
    },
};
use althar_tokens as tokens;
use althar_words::{
    types::{ImageViewText, LightboxText},
    words,
};
use gpui_kit::{
    AnyElement, App, ElementId, Entity, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, ObjectFit, ParentElement as _, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, WeakFocusHandle, Window,
    canvas, div, prelude::FluentBuilder as _, px,
};

use crate::{
    save_picture::{self, savable},
    shell::{ImageRef, ImageStatus, SavePicture},
};

static STYLES: Module = Module::new("thread/Lightbox/Lightbox.module.css");

thread_local! {
    /// The pictures drawn so far, each by its address's hash: one drawn again, anywhere, is there at once, as a browser
    /// that has it says before it is drawn (`img.complete`).
    static HAD: RefCell<HashSet<u64>> = RefCell::new(HashSet::new());
}

fn address(src: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    src.hash(&mut hasher);
    hasher.finish()
}

/// Forgets the pictures drawn so far, as a page opened anew has none.
pub fn forget_pictures() {
    HAD.take();
}

/// A `data:` address's bytes as text, where it carries an SVG document: percent-encoded or as it is.
pub fn svg_of(src: &str) -> Option<String> {
    let rest = src.strip_prefix("data:image/svg+xml")?;
    let (head, body) = rest.split_once(',')?;
    if head.contains(";base64") {
        return None;
    }
    let bytes = body.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' && at + 3 <= bytes.len() {
            let hex = std::str::from_utf8(&bytes[at + 1..at + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// An SVG document's own size, as its root's `width` and `height` say it: what a browser takes as its natural size.
pub fn natural_size(svg: &str) -> Option<(f32, f32)> {
    let root = &svg[svg.find("<svg")?..];
    let root = &root[..root.find('>')?];
    let attr = |name: &str| -> Option<f32> {
        let at = root.find(&format!(" {name}=\""))? + name.len() + 3;
        let value = &root[at..];
        value[..value.find('"')?]
            .trim_end_matches("px")
            .parse()
            .ok()
    };
    Some((attr("width")?, attr("height")?))
}

/// What a picture is drawn from: a document its address carries, or one the app serves by its address.
enum Drawn {
    Document(String),
    Shot(Box<gpui_kit::Img>),
}

/// How a picture sits in its box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    #[default]
    Contain,
    Cover,
}

/// An image as a reference draws it: the picture at its src, with its words as alt text, or the stand-in it carries;
/// still on its way, a box that breathes; not to be had, its name and why.
#[derive(IntoElement)]
pub struct ImageView {
    image: ImageRef,
    class: Option<(&'static Module, &'static str)>,
    /// Draws the smaller copy where there is one, as Shots does.
    thumb: bool,
    /// Its picture is there already; else it fades in as it is first drawn.
    loaded: bool,
    /// How it fills a frame of another shape: whole (`contain`), or covering it from its top (`cover`).
    fit: Fit,
    /// It fades in here though the picture is there already ([`ImageView::fades`]).
    fades: bool,
    /// Which it is of several; by its name alone, two of one name would fade as one.
    of: Option<ElementId>,
    text: ImageViewText,
}

impl ImageView {
    pub fn new(image: ImageRef) -> ImageView {
        ImageView {
            image,
            class: None,
            thumb: false,
            loaded: false,
            fit: Fit::Contain,
            fades: false,
            of: None,
            text: words().kit.thread.image_view,
        }
    }

    /// A class of the consumer's module on what it draws, as its `className`.
    pub fn class(mut self, module: &'static Module, class: &'static str) -> ImageView {
        self.class = Some((module, class));
        self
    }

    pub fn thumb(mut self, thumb: bool) -> ImageView {
        self.thumb = thumb;
        self
    }

    pub fn fit(mut self, fit: Fit) -> ImageView {
        self.fit = fit;
        self
    }

    /// Fades it in though its picture was drawn elsewhere: a lightbox measures itself as it opens, before the picture it
    /// holds is said to be there.
    pub fn fades(mut self) -> ImageView {
        self.fades = true;
        self
    }

    /// Which it is, where several are drawn together: what holds it, by its own id.
    pub fn of(mut self, id: impl Into<ElementId>) -> ImageView {
        self.of = Some(id.into());
        self
    }

    /// Whether its picture is there already: one that isn't fades in as it is first drawn.
    pub fn loaded(mut self, loaded: bool) -> ImageView {
        self.loaded = loaded;
        self
    }
}

impl ImageView {
    /// What it draws, as an element of the tree.
    pub fn el(self) -> El {
        let ImageView {
            image,
            class,
            thumb,
            loaded,
            fit,
            fades,
            of,
            text,
        } = self;
        let classed = |el: El| match class {
            Some((module, class)) => el.class(module, class),
            None => el,
        };
        let src = match thumb {
            true => image.thumb.clone().or(image.src.clone()),
            false => image.src.clone(),
        };
        let src = match image.animated {
            true => src.map(|src| image.poster.clone().unwrap_or(src)),
            false => src,
        };
        if image.status == Some(ImageStatus::Loading) {
            let id = SharedString::from(format!("waiting-{}", image.name));
            return classed(
                el(&STYLES, "waiting")
                    .tag("span")
                    .attr("data-state", "loading")
                    .attr("aria-hidden", "true")
                    .id(id.clone())
                    .on(div().id(id))
                    .finish(|waiting| waiting.part("waiting").into_any_element()),
            );
        }
        let failed = image.status == Some(ImageStatus::Failed);
        let shown = match (&src, failed) {
            // One that moves, with no poster of its own, is its first frame until the person plays it.
            (Some(src), false) => Some(
                match if image.animated {
                    still(src)
                } else {
                    addressed(src)
                } {
                    Some(shot) => Some(Drawn::Shot(Box::new(shot))),
                    None => svg_of(src).map(Drawn::Document),
                },
            ),
            _ => None,
        };
        match shown {
            Some(Some(drawn)) => {
                let alt = image.alt.clone().unwrap_or(image.name.clone());
                let id = SharedString::from(format!("img-{}", image.name));
                let id: ElementId = match of {
                    Some(of) => (of, id).into(),
                    None => id.into(),
                };
                let address = address(src.as_deref().unwrap_or_default());
                let had = !fades && HAD.with_borrow(|had| had.contains(&address));
                classed(
                    el(&STYLES, "img")
                        .tag("img")
                        .attr("src", src.clone().unwrap_or_default())
                        .when(fit == Fit::Cover, |img| img.class(&STYLES, "cover"))
                        .attr("data-state", "loaded")
                        .when_some(src.clone(), |img, src| img.attr("src", src.to_string()))
                        // A browser decodes it the frame it is drawn and fades it in over `--fast` from there, as
                        // `.img[data-state='loaded']`'s transition does: here, as one animation from its first frame.
                        .when(!loaded, |img| {
                            img.style("animation", "in var(--fast) var(--ease)")
                        })
                        .when(had, El::settled)
                        .id(id.clone())
                        .on(div().id(id).role(Role::Image).aria_label(alt))
                        .observed()
                        .map(|img| match drawn {
                            Drawn::Document(svg) => img.element(Picture::new(svg).image()),
                            Drawn::Shot(shot) => {
                                img.element(shot.size_full().object_fit(if fit == Fit::Cover {
                                    ObjectFit::Cover
                                } else {
                                    ObjectFit::Contain
                                }))
                            }
                        })
                        .element(
                            canvas(
                                |_, _, _| {},
                                move |_, _, _, _| {
                                    HAD.with_borrow_mut(|had| had.insert(address));
                                },
                            )
                            .absolute()
                            .size_0(),
                        ),
                )
            }
            _ if image.view.is_some() && !failed => {
                let view = image.view.clone().expect("a view");
                // a span around a block: what it holds is laid out in the frame, as an inline box split around
                // a block is
                classed(El::new().tag("span").style("display", "contents")).element(ViewOf(view))
            }
            // a src it couldn't draw has failed as a load fails
            _ => {
                let failed = failed || image.src.is_some();
                let mut none = classed(el(&STYLES, "none").tag("span"));
                if failed {
                    none = none.attr("data-state", "failed");
                }
                none = none.child(
                    El::new()
                        .tag("span")
                        .text(image.alt.clone().unwrap_or(image.name.clone())),
                );
                if failed {
                    none = none.child(el(&STYLES, "why").tag("span").text(text.failed));
                }
                none
            }
        }
    }
}

/// A stand-in a reference carries, made each frame.
#[derive(IntoElement)]
struct ViewOf(crate::shell::ImageView);

impl RenderOnce for ViewOf {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.0.make(window, cx)
    }
}

impl RenderOnce for ImageView {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.el()
    }
}

/// What a lightbox keeps across frames.
#[derive(Default)]
struct Kept {
    at: Option<usize>,
    /// The one at actual size, until another shows.
    actual: Option<SharedString>,
    /// The one it was showing, so actual size lasts for one showing.
    seen: Option<SharedString>,
    /// Those it showed before the one showing: a picture come back to is there already, as a browser has it.
    had: Vec<SharedString>,
    caption: Option<f32>,
    /// The animated one playing: motion is the person's to start.
    playing: Option<SharedString>,
    layer: Option<Layer>,
    /// What had the focus as it opened, given it back as it goes.
    opener: Option<WeakFocusHandle>,
    focused: bool,
    /// It moved to another while something in it had the focus, which may have gone with the one before.
    moved: bool,
}

/// Something done, told nothing more.
type Then = Rc<dyn Fn(&mut Window, &mut App)>;
/// Told which one shows.
type OnIndex = Rc<dyn Fn(usize, &mut Window, &mut App)>;
/// Told an image.
type OnImage = Rc<dyn Fn(&ImageRef, &mut Window, &mut App)>;

/// Images at full size, over everything. Mount it to open it.
#[derive(IntoElement)]
pub struct Lightbox {
    id: ElementId,
    images: Vec<ImageRef>,
    index: Option<usize>,
    default_index: usize,
    on_index_change: Option<OnIndex>,
    on_close: Then,
    on_open: Option<OnImage>,
    on_save: Option<SavePicture>,
    text: LightboxText,
}

impl Lightbox {
    pub fn new(
        id: impl Into<ElementId>,
        images: Vec<ImageRef>,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Lightbox {
        Lightbox {
            id: id.into(),
            images,
            index: None,
            default_index: 0,
            on_index_change: None,
            on_close: Rc::new(on_close),
            on_open: None,
            on_save: None,
            text: words().kit.thread.lightbox,
        }
    }

    /// Which one shows; with `on_index_change`, the parent drives it.
    pub fn index(mut self, index: usize) -> Lightbox {
        self.index = Some(index);
        self
    }

    /// Which one shows first, where the lightbox keeps it.
    pub fn default_index(mut self, index: usize) -> Lightbox {
        self.default_index = index;
        self
    }

    pub fn on_index_change(
        mut self,
        on: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Lightbox {
        self.on_index_change = Some(Rc::new(on));
        self
    }

    /// Saves the one showing, its full-size original, where the person chooses. Without it, there is no such button.
    pub fn on_save(mut self, save: SavePicture) -> Lightbox {
        self.on_save = Some(save);
        self
    }

    /// Opens the image in the system's viewer. Without it, there is no such button.
    pub fn on_open(mut self, on: impl Fn(&ImageRef, &mut Window, &mut App) + 'static) -> Lightbox {
        self.on_open = Some(Rc::new(on));
        self
    }
}

/// The frame's size, as `.image` works it out: the picture's own shape where its size is known (or at actual size),
/// else 16:9; never wider than the picture, the window less 80 px, or what the height left after the caption allows.
pub fn frame_size(
    viewport: (f32, f32),
    caption: f32,
    known: Option<(f32, f32)>,
    actual: bool,
) -> (f32, f32) {
    let (width, height) = viewport;
    let room = caption + 12. + (0.12 * height).min(80.);
    let tall = (height - room).max(120.);
    if let (Some((w, h)), true) = (known, actual) {
        return (w.min(width - 80.), h.min(tall));
    }
    let (w, ratio) = match known {
        Some((w, h)) if h > 0. => (w, w / h),
        _ => (1280., 16. / 9.),
    };
    // A length is a whole number of Chromium's layout units, 64ths of a pixel, cut down to one: the height the
    // ratio makes of the width is of the width so cut.
    let shown = (w.min(width - 80.).min(tall * ratio) * 64.).floor() / 64.;
    (shown, shown / ratio)
}

/// How wide and tall words are in the root's type (13 px Inter, its tracking): a line's box.
fn words_box(words: &str, window: &mut Window) -> (f32, f32) {
    let size = px(13.);
    let font = gpui_kit::font(althar_kit::fonts::Family::Sans.name());
    let run = gpui_kit::TextRun {
        len: words.len(),
        font,
        color: gpui_kit::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().layout_line(words, size, &[run], None);
    let tracking = althar_tokens::root::LETTER_SPACING * 13. * words.chars().count() as f32;
    (
        f32::from(line.width) + tracking,
        f32::from(line.ascent + line.descent),
    )
}

/// The dialog's box, kept as its layer's, where a press is inside it.
#[derive(IntoElement)]
struct Measure {
    child: AnyElement,
    layer: Option<Layer>,
}

impl RenderOnce for Measure {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let layer = self.layer;
        div().relative().child(self.child).child(
            canvas(
                {
                    let layer = layer.clone();
                    move |bounds, window, _| {
                        if let Some(layer) = &layer {
                            layer.set_bounds(window.paint_scale().map_bounds(bounds));
                        }
                    }
                },
                move |_, _, window, _| {
                    if let Some(layer) = &layer {
                        layer.listen(window);
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }
}

impl RenderOnce for Lightbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // All of it is over the page, as the web's is in a portal: no state forced on a story reaches its parts,
        // which are made here, before the layer that holds them is laid out.
        althar_kit::forced::outside(|| self.draw(window, cx))
    }
}

impl Lightbox {
    fn draw(self, window: &mut Window, cx: &mut App) -> WithOverlay {
        let Lightbox {
            id,
            images,
            index,
            default_index,
            on_index_change,
            on_close,
            on_open,
            on_save,
            text: t,
        } = self;
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
        let kept: Entity<Kept> = window.use_passing_state(child("kept"), cx, |window, cx| {
            // Closed by no longer being drawn: the focus goes back to what had it, unless what is drawn now took it.
            let me = cx.entity();
            window
                .observe_release(&me, cx, |kept: &mut Kept, window, cx| {
                    let taken = (window.focused(cx)).is_some_and(|focus| focus.is_rendered(window));
                    let opener = kept.opener.take().and_then(|opener| opener.upgrade());
                    if let Some(opener) = opener.filter(|_| !taken) {
                        opener.focus(window, cx);
                    }
                })
                .detach();
            Kept::default()
        });
        let saved = save_picture::saving(child("save"), window, cx);
        let count = images.len();
        if count == 0 {
            return WithOverlay::new(id.clone(), div().size(px(0.)), None, tokens::Z_DIALOG);
        }
        let at = index.unwrap_or_else(|| kept.read(cx).at.unwrap_or(default_index));
        let shown = at.min(count - 1);
        let image = images[shown].clone();
        let several = count > 1;
        let natural = image
            .src
            .as_deref()
            .and_then(svg_of)
            .and_then(|svg| natural_size(&svg));
        let upfront = image
            .width
            .zip(image.height)
            .filter(|(w, h)| *w > 0. && *h > 0.);
        let known = upfront.or(natural);
        // actual size lasts for one showing: another image, and back, starts fitted
        let key = image.src.clone().unwrap_or(image.name.clone());
        if kept.read(cx).seen.as_ref() != Some(&key) {
            kept.update(cx, |kept, _| {
                if let Some(was) = kept.seen.replace(key.clone())
                    && !kept.had.contains(&was)
                {
                    kept.had.push(was);
                }
                kept.actual = None;
                kept.playing = None;
            });
            saved.update(cx, |saved, _| saved.rest());
        }
        let zoomed = known.is_some() && kept.read(cx).actual.as_ref() == Some(&key);
        let viewport = window.viewport_size();
        let room = (f32::from(viewport.width), f32::from(viewport.height));
        let caption = kept.read(cx).caption.unwrap_or(40.);
        let shaped = if upfront.is_some() || zoomed {
            known
        } else {
            None
        };
        let (frame_w, frame_h) = frame_size(room, caption, shaped, zoomed);
        let figure_w = frame_w.max((568_f32).min(room.0 - 72.) - 8.);
        let name: SharedString = image.label.clone().unwrap_or(image.name.clone());

        // Moves to another, as the parent drives it or as it keeps it.
        let go: OnIndex = {
            let (kept, saved) = (kept.clone(), saved.clone());
            let on_index_change = on_index_change.clone();
            Rc::new(move |to, window, cx| {
                let focused = window.focused(cx).is_some();
                // another one showing starts fitted, still and unsaved, however soon it is moved from again
                kept.update(cx, |kept, _| {
                    kept.moved = focused;
                    kept.at = Some(to);
                    kept.actual = None;
                    kept.playing = None;
                });
                saved.update(cx, |saved, _| saved.rest());
                if let Some(on) = &on_index_change {
                    on(to, window, cx);
                }
                window.refresh();
            })
        };
        let zoom: Then = {
            let (kept, key) = (kept.clone(), key.clone());
            let can = known.is_some();
            Rc::new(move |window, cx| {
                if can {
                    kept.update(cx, |kept, _| {
                        kept.actual = match kept.actual.as_ref() == Some(&key) {
                            true => None,
                            false => Some(key.clone()),
                        }
                    });
                    window.refresh();
                }
            })
        };

        // The layer it opens in: Escape and a press outside close it.
        if kept.read(cx).layer.is_none() {
            let close = on_close.clone();
            let on_escape: OnEscape = Rc::new(move |_, window, cx| {
                close(window, cx);
                true
            });
            let layer = Layer::open(current_layer(), on_escape, window, cx);
            let opener = window.focused(cx).map(|focus| focus.downgrade());
            kept.update(cx, |kept, _| {
                (kept.layer, kept.opener) = (Some(layer), opener)
            });
        }
        let layer = kept.read(cx).layer.clone();
        if let Some(layer) = &layer {
            let close = on_close.clone();
            layer.on_outside(Rc::new(move |event, window, cx| {
                if event.button == MouseButton::Left && !event.modifiers.control {
                    close(window, cx);
                }
            }));
        }

        // The picture, in its frame.
        // Each picture fades in as it first comes; one come back to is complete before it is drawn, as the browser
        // that has it says (`img.complete`), and is simply there.
        let had = kept.read(cx).had.contains(&key);
        // An animated one is its poster until the person plays it: then its original, which moves.
        let playing = image.animated && kept.read(cx).playing.as_ref() == Some(&key);
        let picture = ImageView::new(ImageRef {
            animated: image.animated && !playing,
            ..image.clone()
        })
        .loaded(had || playing)
        .fades()
        .el();
        let measured = known.is_some() && upfront.is_none() && !zoomed;
        let picture = match (zoomed, measured, known) {
            (true, _, Some((w, h))) => picture
                .style("width", format!("{w}px"))
                .style("height", format!("{h}px")),
            (false, true, Some((w, h))) => {
                // `max-height: min(100%, …)` of a frame whose height comes of its shape reads as none in Chromium:
                // only its width holds it.
                let scale = 1_f32.min(frame_w / w);
                picture
                    .style("width", format!("{}px", w * scale))
                    .style("height", format!("{}px", h * scale))
                    // The frame has a height of its own here, which would squash a tall one to it.
                    .style("max-height", "none")
            }
            _ => picture,
        };
        let mut frame = el(&STYLES, "image")
            .style("width", format!("{frame_w}px"))
            .style("height", format!("{frame_h}px"))
            .when(known.is_some(), |frame| frame.attr("data-sized", ""))
            .when(measured, |frame| {
                // centred where it fits; one taller than the frame starts at its top, as Chromium's grid puts it
                let tall = known.is_some_and(|(w, h)| h * 1_f32.min(frame_w / w) > frame_h);
                frame
                    .attr("data-measured", "")
                    .when_some(known, |frame, (w, h)| {
                        frame
                            .style("--nw", w.to_string())
                            .style("--nh", h.to_string())
                    })
                    .style("display", "flex")
                    .style("align-items", if tall { "flex-start" } else { "center" })
                    .style("justify-content", "center")
            })
            .when(zoomed, |frame| frame.attr("data-actual", ""));
        let clicked = zoom.clone();
        frame = frame
            .on(div()
                .id(child("frame"))
                .on_click(move |_, window, cx| clicked(window, cx)))
            .child(picture);

        // Its caption: the name, cut after three lines, what is known of it, and what can be done.
        let mut facts = el(&STYLES, "facts");
        if let Some(meta) = &image.meta {
            facts = facts.child(el(&STYLES, "meta").tag("span").text(meta.clone()));
        }
        if several {
            facts = facts.child(
                el(&STYLES, "position")
                    .tag("span")
                    .text(t.position((shown + 1) as f64, count as f64)),
            );
        }
        let words_el = el(&STYLES, "words")
            .child(
                el(&STYLES, "name")
                    .tag("h2")
                    // Cut after three lines, so the whole of it is by the pointer.
                    .attr("title", name.clone())
                    .on(div()
                        .id(child("name"))
                        .role(Role::Heading)
                        .aria_level(2)
                        .aria_label(name.clone()))
                    .observed()
                    .attr("title", name.clone())
                    .text(name.clone()),
            )
            .child(facts);
        let mut actions = el(&STYLES, "actions").tag("span");
        if image.animated {
            let (kept, key) = (kept.clone(), key.clone());
            actions = actions.element(
                ActionButton::new(child("play"), if playing { t.pause } else { t.play })
                    .icon(if playing {
                        IconName::Pause
                    } else {
                        IconName::Play
                    })
                    .pressed(playing)
                    .tone(ActionTone::OnDark)
                    .on_click(move |_, window, cx| {
                        kept.update(cx, |kept, _| {
                            kept.playing = (!playing).then(|| key.clone());
                        });
                        window.refresh();
                    }),
            );
        }
        if several {
            let (back, on) = (go.clone(), go.clone());
            actions = actions
                .element(
                    ActionButton::icon_only(child("previous"), IconName::ChevronL, t.previous)
                        .tone(ActionTone::OnDark)
                        .on_click(move |_, window, cx| {
                            back((shown + count - 1) % count, window, cx)
                        }),
                )
                .element(
                    ActionButton::icon_only(child("next"), IconName::Chevron, t.next)
                        .tone(ActionTone::OnDark)
                        .on_click(move |_, window, cx| on((shown + 1) % count, window, cx)),
                );
        }
        if let Some(save) = on_save.filter(|_| savable(&image)) {
            let (icon, label) = (saved.read(cx).saving).looks(&words().kit.thread.save_picture);
            let (saved, image) = (saved.clone(), image.clone());
            actions = actions.element(
                ActionButton::new(child("save"), label)
                    .icon(icon)
                    .tone(ActionTone::OnDark)
                    .on_click(move |_, window, cx| {
                        save_picture::start(&saved, &save, image.clone(), window, cx);
                        window.refresh();
                    }),
            );
        }
        if let Some(open) = on_open {
            let image = image.clone();
            actions = actions.element(
                ActionButton::new(child("open"), t.open)
                    .icon(IconName::External)
                    .tone(ActionTone::OnDark)
                    .on_click(move |_, window, cx| open(&image, window, cx)),
            );
        }
        let close_focus = althar_kit::control::focus_handle(&child("close"), window, cx);
        let close = on_close.clone();
        actions = actions.element(
            ActionButton::new(child("close"), t.close)
                .icon(IconName::Close)
                .kbd(t.close_key)
                .tone(ActionTone::OnDark)
                .track_focus(&close_focus)
                .on_click(move |_, window, cx| close(window, cx)),
        );
        // The close button has focus as it opens, as its autoFocus gives it.
        if !kept.read(cx).focused {
            kept.update(cx, |kept, _| kept.focused = true);
            let focus = close_focus.clone();
            after_frame(window, cx, move |window, cx| focus.focus(window, cx));
        } else if kept.update(cx, |kept, _| std::mem::take(&mut kept.moved)) {
            // The button pressed may have gone with the picture it was for (Play): its focus is the dialog's then, as
            // Radix's gives it, or no key would be heard.
            let content = althar_kit::control::focus_handle(&child("content"), window, cx);
            after_frame(window, cx, move |window, cx| {
                if (window.focused(cx)).is_none_or(|on| !on.is_rendered(window)) {
                    content.focus(window, cx);
                }
            });
        }
        let told = kept.clone();
        let caption_el = el(&STYLES, "caption")
            .tag("figcaption")
            .child(words_el)
            .child(actions)
            .element(
                canvas(
                    move |bounds, window, cx| {
                        // as `offsetHeight` gives it, in whole pixels
                        let height = f32::from(bounds.size.height).round();
                        if told.read(cx).caption != Some(height) {
                            told.update(cx, |kept, _| kept.caption = Some(height));
                            window.refresh_before_shown();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );
        let figure = el(&STYLES, "figure")
            .tag("figure")
            .style("width", format!("{figure_w}px"))
            .child(frame)
            .child(caption_el);

        let content = althar_kit::control::focus_handle(&child("content"), window, cx);
        let keys = {
            let (go, zoom) = (go.clone(), zoom.clone());
            let kept_now = kept.clone();
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let key = &event.keystroke;
                if key.modifiers.platform || key.modifiers.control || key.modifiers.alt {
                    return;
                }
                // where it is now: a key heard before the next frame moves on from where the last one went
                let now = index
                    .unwrap_or_else(|| kept_now.read(cx).at.unwrap_or(shown))
                    .min(count - 1);
                let to = match key.key.as_str() {
                    "z" => {
                        zoom(window, cx);
                        return;
                    }
                    "right" if several => (now + 1) % count,
                    "left" if several => (now + count - 1) % count,
                    "home" if several => 0,
                    "end" if several => count - 1,
                    _ => return,
                };
                // Its own, so nothing scrolls by it.
                window.prevent_default();
                go(to, window, cx);
            }
        };
        let mut dialog = el(&STYLES, "dialog")
            .id(child("content"))
            .global("ch-root")
            .attr("data-fade", "")
            .style("position", "relative")
            .style("margin", "0")
            .style("width", format!("{}px", figure_w + 8.))
            .on(div()
                .id(child("content"))
                .role(Role::Dialog)
                .aria_label(name.clone())
                .track_focus(&content)
                // Tab goes round inside it: heard before the window's own.
                .on_tab(
                    {
                        let content = content.clone();
                        move |back, window, cx| {
                            loop_tab(&content, back, window, cx);
                        }
                    },
                    cx,
                )
                .on_key_down(keys))
            // A modal dialog: the page under it is hidden from the tree, as Radix hides it on the web.
            .finish(|dialog| {
                althar_kit::observe::say_part("dialog");
                althar_kit::aria::AriaExt::aria(
                    dialog,
                    althar_kit::aria::Aria {
                        covers: true,
                        ..Default::default()
                    },
                )
                .observe()
                .into_any_element()
            })
            .child(figure);
        // another one showing is said, by name and place
        if several {
            // Hidden but for a screen reader, where the web's visually hidden box is, taking no room: its words
            // painted in clear ink, since GPUI paints nothing of what is clipped away whole and records no box for
            // it. Its name is none, as the web's status has none.
            let said = t.moved(&name, (shown + 1) as f64, count as f64);
            let (width, height) = words_box(&said, window);
            dialog = dialog.element(
                div()
                    .id(child("moved"))
                    .role(Role::Status)
                    .w(px(width))
                    .h(px(height))
                    // in the flow after the figure, taking no room in it
                    .ml(px(-1.))
                    .mb(px(-height))
                    .whitespace_nowrap()
                    .text_color(gpui_kit::transparent_black())
                    .child(said)
                    .aria(Aria {
                        live: Some(Live::Polite),
                        ..Aria::default()
                    })
                    .observe(),
            );
        }

        let overlay = div()
            .id(child("overlay"))
            .absolute()
            .top_0()
            .left_0()
            .w(viewport.width)
            .h(viewport.height)
            .child(
                el(&STYLES, "overlay")
                    .attr("data-fade", "")
                    .id(child("scrim"))
                    .on(div().id(child("scrim")))
                    .finish({
                        let id = id.clone();
                        move |scrim| {
                            modal_part(id, Goes::fading("overlay"), scrim.part("overlay"))
                                .into_any_element()
                        }
                    })
                    .style("position", "absolute")
                    .style("top", "0")
                    .style("left", "0")
                    .style("width", "100%")
                    .style("height", "100%"),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Measure {
                        child: modal_part(id.clone(), Goes::fading("dialog"), dialog)
                            .into_any_element(),
                        layer: layer.clone(),
                    }),
            )
            .occlude();
        WithOverlay::new(
            id.clone(),
            // the page has nothing of it: it is all over the page, as the web's is in a portal
            div().size(px(0.)),
            Some(InLayer::new(layer, overlay).into_any_element()),
            tokens::Z_DIALOG,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_svg_a_data_address_carries() {
        let svg = svg_of("data:image/svg+xml;charset=utf-8,%3Csvg%20width%3D%2240%22%20height%3D%2220%22%3E%3C%2Fsvg%3E")
            .expect("a document");
        assert_eq!(svg, r#"<svg width="40" height="20"></svg>"#);
        assert_eq!(natural_size(&svg), Some((40., 20.)));
        assert_eq!(svg_of("data:image/png;base64,AAAA"), None);
    }

    #[test]
    fn a_frame_takes_the_room_the_caption_leaves() {
        // the gallery's 1440 × 900 in a 900 × 900 window: the window's width less 80, at its shape
        assert_eq!(
            frame_size((900., 900.), 40., Some((1440., 900.)), false),
            (820., 512.5)
        );
        // unknown, a 16:9 frame
        let (w, h) = frame_size((900., 900.), 40., None, false);
        assert!((w / h - 16. / 9.).abs() < 1e-4);
        // a tall picture is held to the height the caption leaves
        let (w, h) = frame_size((900., 900.), 40., Some((390., 1200.)), false);
        assert!((h - (900. - 40. - 12. - 80.)).abs() < 0.05 && w < 390.);
        // its width a whole number of 64ths of a pixel, cut down, and its height that width's: Portrait's
        // 250.89 × 771.97 where the height left is 772, as Chromium lays it out
        let (w, h) = frame_size((900., 900.), 36., Some((390., 1200.)), false);
        assert_eq!(w * 64., (w * 64.).floor());
        assert!((w - 250.89).abs() < 0.005, "{w}");
        assert!((h - 771.97).abs() < 0.005, "{h}");
        // at actual size, its own size within the window
        assert_eq!(
            frame_size((900., 900.), 40., Some((240., 120.)), true),
            (240., 120.)
        );
    }

    #[test]
    fn gives_a_tall_picture_the_height_its_caption_leaves() {
        let (_, small) = frame_size((900., 900.), 40., Some((390., 1200.)), false);
        let (_, big) = frame_size((900., 900.), 96., Some((390., 1200.)), false);
        // the window less the caption, its room and the most the window's share of it takes, under it by no more than
        // the layout unit the width is cut by makes of the height
        let unit = 1200. / 390. / 64. + 1e-3;
        assert!((big - (900. - 96. - 12. - 80.)).abs() < unit, "{big}");
        assert!((small - big - 56.).abs() < unit, "{small} {big}");
        // never less than 120 px tall, whatever the caption
        let (_, least) = frame_size((900., 300.), 400., Some((100., 1200.)), false);
        assert!(least >= 120. * 100. / 1200. - 1e-3);
    }

    #[test]
    fn reads_a_data_address_that_is_not_an_svg_document_as_none() {
        assert_eq!(svg_of("/a.png"), None);
        assert_eq!(svg_of("data:image/svg+xml;base64,PHN2Zz48L3N2Zz4="), None);
        // as it is, not percent-encoded
        assert_eq!(
            svg_of("data:image/svg+xml,<svg width=\"4\" height=\"2\"></svg>").as_deref(),
            Some("<svg width=\"4\" height=\"2\"></svg>")
        );
        assert_eq!(natural_size("<svg viewBox=\"0 0 4 2\"></svg>"), None);
        assert_eq!(
            natural_size("<svg width=\"12px\" height=\"6px\"></svg>"),
            Some((12., 6.))
        );
    }

    #[test]
    fn offers_a_save_on_a_picture_with_an_address_but_not_one_lost_or_still_coming() {
        let sent = ImageRef {
            name: "Screenshot.png".into(),
            src: Some("/a.png".into()),
            ..ImageRef::default()
        };
        assert!(savable(&sent));
        let failed = ImageRef {
            status: Some(ImageStatus::Failed),
            ..sent.clone()
        };
        let coming = ImageRef {
            status: Some(ImageStatus::Loading),
            ..sent.clone()
        };
        let addressless = ImageRef { src: None, ..sent };
        assert!(!savable(&failed));
        assert!(!savable(&coming));
        assert!(!savable(&addressless));
    }

    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        time::Duration,
    };

    use gpui_kit::{VisualTestContext, accesskit};

    use crate::harness::{after, app, click, keys, nodes, open};

    fn shot(label: &'static str) -> ImageRef {
        ImageRef {
            name: format!("{}.png", label.to_lowercase()).into(),
            label: Some(label.into()),
            ..ImageRef::default()
        }
    }

    /// The name of the dialog showing.
    fn showing(cx: &mut VisualTestContext) -> String {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == accesskit::Role::Dialog)
            .and_then(|node| node.node.label().map(str::to_owned))
            .expect("the lightbox")
    }

    fn button(name: &str, cx: &mut VisualTestContext) -> Option<althar_kit::observe::Node> {
        nodes(cx).into_iter().find(|node| {
            node.node.role() == accesskit::Role::Button && node.node.label() == Some(name)
        })
    }

    /// Once it has come and taken the focus.
    fn settle(cx: &mut VisualTestContext) {
        after(Duration::from_millis(300), cx);
        after(Duration::from_millis(300), cx);
    }

    /// It moves between shots with the arrows, round the ends, and with Home and End.
    #[test]
    fn the_arrows_move_between_shots_round_the_ends() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Lightbox::new(
                "shots",
                vec![shot("Before"), shot("After"), shot("Empty")],
                |_, _| {},
            )
            .into_any_element()
        });
        settle(cx);
        assert_eq!(showing(cx), "Before");
        keys("left", cx);
        assert_eq!(showing(cx), "Empty");
        keys("right", cx);
        assert_eq!(showing(cx), "Before");
        keys("end", cx);
        assert_eq!(showing(cx), "Empty");
        keys("home", cx);
        assert_eq!(showing(cx), "Before");
    }

    /// One image has no arrows, and the arrow keys do nothing.
    #[test]
    fn one_image_has_no_arrows() {
        let t = words().kit.thread.lightbox;
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Lightbox::new("shots", vec![shot("After")], |_, _| {}).into_any_element()
        });
        settle(cx);
        assert_eq!(showing(cx), "After");
        assert!(button(t.next, cx).is_none());
        assert!(
            !nodes(cx)
                .iter()
                .any(|node| node.node.role() == accesskit::Role::Status)
        );
        keys("right", cx);
        assert_eq!(showing(cx), "After");
    }

    /// Its parent can drive it: told which one is asked for, it shows the one its parent says.
    #[test]
    fn its_parent_can_drive_it() {
        let t = words().kit.thread.lightbox;
        let (at, seen) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
        let mut app = app();
        let cx = open(&mut app, {
            let (at, seen) = (at.clone(), seen.clone());
            move |_, _| {
                let (set, seen) = (at.clone(), seen.clone());
                Lightbox::new("shots", vec![shot("Before"), shot("After")], |_, _| {})
                    .index(at.get())
                    .on_index_change(move |next, window, _| {
                        seen.borrow_mut().push(next);
                        set.set(next);
                        window.refresh();
                    })
                    .into_any_element()
            }
        });
        settle(cx);
        let next = button(t.next, cx).expect("the way on").bounds.center();
        click(next, cx);
        settle(cx);
        assert_eq!(showing(cx), "After");
        assert_eq!(*seen.borrow(), [1]);
    }

    /// An index past the end is kept inside the set.
    #[test]
    fn an_index_past_the_end_stays_inside_the_set() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Lightbox::new("shots", vec![shot("Before"), shot("After")], |_, _| {})
                .index(9)
                .on_index_change(|_, _, _| {})
                .into_any_element()
        });
        settle(cx);
        assert_eq!(showing(cx), "After");
    }

    /// Escape closes it.
    #[test]
    fn escape_closes_it() {
        let closed = Rc::new(Cell::new(0));
        let mut app = app();
        let cx = open(&mut app, {
            let closed = closed.clone();
            move |_, _| {
                let closed = closed.clone();
                Lightbox::new("shots", vec![shot("After")], move |_, _| {
                    closed.set(closed.get() + 1)
                })
                .into_any_element()
            }
        });
        settle(cx);
        keys("escape", cx);
        assert_eq!(closed.get(), 1);
    }

    /// What an SVG document `width` wide is addressed by.
    fn drawing(width: u32) -> gpui_kit::SharedString {
        format!("data:image/svg+xml,<svg width=\"{width}\" height=\"20\"></svg>").into()
    }

    /// The address of the picture drawn.
    fn drawn(cx: &mut VisualTestContext) -> Option<String> {
        cx.update(|window, _| althar_kit::observe::dom(window))
            .into_iter()
            .filter(|element| element.tag.as_ref() == "img")
            .find_map(|element| {
                (element.attrs.iter())
                    .find(|(name, _)| name.as_ref() == "src")
                    .map(|(_, src)| src.to_string())
            })
    }

    fn click_on(name: &str, cx: &mut VisualTestContext) {
        let at = button(name, cx).expect(name).bounds.center();
        click(at, cx);
        after(Duration::from_millis(20), cx);
    }

    /// Its size known only as it came, a picture taller than its frame keeps its shape, and is cut at the frame's foot.
    #[test]
    fn a_tall_picture_measured_as_it_came_keeps_its_shape() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let tall = ImageRef {
                src: Some("data:image/svg+xml,<svg width=\"390\" height=\"1200\"></svg>".into()),
                width: Some(390.),
                height: None,
                ..shot("Tall")
            };
            Lightbox::new("shots", vec![tall], |_, _| {}).into_any_element()
        });
        settle(cx);
        let picture = cx
            .update(|window, _| althar_kit::observe::dom(window))
            .into_iter()
            .find(|element| element.tag.as_ref() == "img")
            .expect("its picture")
            .bounds
            .size;
        let shape = f32::from(picture.height) / f32::from(picture.width);
        assert!((shape - 1200. / 390.).abs() < 0.01, "{picture:?}");
    }

    #[test]
    fn it_opens_a_gif_paused_plays_it_on_request_and_stops_when_another_opens() {
        let t = words().kit.thread.lightbox;
        let (poster, moving) = (drawing(40), drawing(60));
        let mut app = app();
        let cx = open(&mut app, {
            let (poster, moving) = (poster.clone(), moving.clone());
            move |_, _| {
                let gif = ImageRef {
                    animated: true,
                    src: Some(moving.clone()),
                    thumb: Some(poster.clone()),
                    poster: Some(poster.clone()),
                    ..shot("Opening")
                };
                Lightbox::new("shots", vec![gif, shot("Before")], |_, _| {}).into_any_element()
            }
        });
        settle(cx);
        assert_eq!(drawn(cx).as_deref(), Some(&*poster));
        click_on(t.play, cx);
        assert_eq!(drawn(cx).as_deref(), Some(&*moving));
        click_on(t.pause, cx);
        assert_eq!(drawn(cx).as_deref(), Some(&*poster));
        click_on(t.play, cx);
        // Play had the focus, and the next has none: the keys are heard all the same.
        keys("right", cx);
        after(Duration::from_millis(20), cx);
        keys("left", cx);
        assert!(button(t.play, cx).is_some());
        assert_eq!(drawn(cx).as_deref(), Some(&*poster));
    }

    #[test]
    fn it_takes_focus_and_keeps_it_inside_while_open() {
        let behind: Rc<RefCell<Option<gpui_kit::FocusHandle>>> = Rc::default();
        let mut app = app();
        let cx = open(&mut app, {
            let behind = behind.clone();
            move |_, cx| {
                let handle = (behind.borrow_mut())
                    .get_or_insert_with(|| cx.focus_handle().tab_stop(true))
                    .clone();
                div()
                    .child(div().id("behind").size_4().track_focus(&handle))
                    .child(Lightbox::new(
                        "shots",
                        vec![shot("Before"), shot("After")],
                        |_, _| {},
                    ))
                    .into_any_element()
            }
        });
        settle(cx);
        for _ in 0..5 {
            cx.update(|window, cx| {
                let on = window.focused(cx).expect("a control of its own");
                assert!(Some(on) != *behind.borrow());
            });
            keys("tab", cx);
        }
        // The dialog hears its keys from wherever in it the focus went.
        assert_eq!(showing(cx), "Before");
        keys("right", cx);
        assert_eq!(showing(cx), "After");
    }

    #[test]
    fn it_gives_focus_back_to_what_had_it_as_it_closes() {
        let behind: Rc<RefCell<Option<gpui_kit::FocusHandle>>> = Rc::default();
        let shown = Rc::new(std::cell::Cell::new(false));
        let mut app = app();
        let cx = open(&mut app, {
            let (behind, shown) = (behind.clone(), shown.clone());
            move |_, cx| {
                let handle = (behind.borrow_mut())
                    .get_or_insert_with(|| cx.focus_handle().tab_stop(true))
                    .clone();
                let closes = shown.clone();
                div()
                    .child(div().id("behind").size_4().track_focus(&handle))
                    .children(shown.get().then(|| {
                        Lightbox::new("shots", vec![shot("Before")], move |window, _| {
                            closes.set(false);
                            window.refresh();
                        })
                    }))
                    .into_any_element()
            }
        });
        let picture = behind.borrow().clone().expect("drawn");
        cx.update(|window, cx| picture.focus(window, cx));
        shown.set(true);
        cx.update(|window, _| window.refresh());
        settle(cx);
        assert!(!cx.update(|window, _| picture.is_focused(window)));
        keys("escape", cx);
        settle(cx);
        assert!(!shown.get());
        assert!(cx.update(|window, _| picture.is_focused(window)));
    }

    /// Focus let go of (the window's own blur) is left so: only a control that went gives the dialog its focus.
    #[test]
    fn it_takes_no_focus_back_that_nothing_has() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Lightbox::new("shots", vec![shot("Before")], |_, _| {}).into_any_element()
        });
        settle(cx);
        cx.update(|window, cx| window.blur(cx));
        settle(cx);
        assert!(cx.update(|window, cx| window.focused(cx).is_none()));
    }

    #[test]
    fn it_saves_the_one_showing_and_a_late_answer_says_nothing_of_the_next() {
        use crate::shell::PictureSaved;

        let t = words().kit.thread.save_picture;
        let asked: Rc<RefCell<Vec<String>>> = Rc::default();
        let takes = Duration::from_millis(500);
        let mut app = app();
        let cx = open(&mut app, {
            let asked = asked.clone();
            move |_, _| {
                let asked = asked.clone();
                let addressed = |label| ImageRef {
                    src: Some(drawing(40)),
                    ..shot(label)
                };
                Lightbox::new(
                    "shots",
                    vec![addressed("Before"), addressed("After")],
                    |_, _| {},
                )
                .on_save(Rc::new(move |image, _, cx| {
                    asked.borrow_mut().push(image.name.to_string());
                    cx.spawn(async move |cx| {
                        cx.background_executor().timer(takes).await;
                        PictureSaved::Saved
                    })
                }))
                .into_any_element()
            }
        });
        settle(cx);
        // One kept says so for a moment, and is to download again after it.
        click_on(t.label, cx);
        assert!(button(t.busy, cx).is_some());
        after(takes, cx);
        assert!(button(t.saved, cx).is_some());
        after(save_picture::SAID, cx);
        assert!(button(t.label, cx).is_some());
        // Moved on from while its save is under way, it leaves the next at rest however that goes.
        click_on(t.label, cx);
        keys("right", cx);
        assert!(button(t.label, cx).is_some());
        after(takes, cx);
        assert!(button(t.label, cx).is_some());
        click_on(t.label, cx);
        assert_eq!(*asked.borrow(), ["before.png", "before.png", "after.png"]);
    }

    #[test]
    fn it_offers_no_download_without_a_save() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let image = ImageRef {
                src: Some(drawing(40)),
                ..shot("Before")
            };
            Lightbox::new("shots", vec![image], |_, _| {}).into_any_element()
        });
        settle(cx);
        assert!(button(words().kit.thread.save_picture.label, cx).is_none());
    }
}
