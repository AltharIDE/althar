//! `thread/You`: what you said: a short bubble on the right, with the links you pasted unfurled in it, and above it
//! what you sent with it.
//!
//! An image's Download over its chip is the reading parts' `SavePicture`, which `althar-kit-reads` gives
//! as a part of its own: until it does, a chip offers none.

use std::rc::Rc;

use althar_kit::{
    control,
    css::{El, Module, State, el},
    dom::Rhythm,
    forced::{self, Kind},
    foundations::{
        Icon, IconName,
        picture::{Picture, addressed},
        vocabulary::{AttachmentKind, Delivery},
    },
    motion::message_motion::message,
    observe::ObservePart as _,
    primitives::{LinkButton, Pressable, Spinner, SpinnerSize},
};
use althar_kit_reads::{
    lightbox::{natural_size, svg_of},
    save_picture::SavePicture,
    shell::{ImageRef, ShownFile, thread_shell},
};
use althar_words::words;
use gpui_kit::StyledImage as _;
use gpui_kit::{
    AnyElement, App, ElementId, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::part::{IntoEl, lazy, within_share};

static STYLES: Module = Module::new("thread/You/You.module.css");

/// Something you attached to a message.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageAttachment {
    pub id: SharedString,
    pub kind: AttachmentKind,
    pub name: SharedString,
    #[serde(default)]
    pub meta: Option<SharedString>,
    /// False for one that has nowhere to open: its chip is still.
    #[serde(default)]
    pub opens: Option<bool>,
    /// An image's own: what it shows, in words, and where it is.
    #[serde(default)]
    pub alt: Option<SharedString>,
    #[serde(default)]
    pub src: Option<SharedString>,
    /// Where its full-size original is, to save it, where `src` is a copy of the window's own.
    pub original: Option<SharedString>,
    #[serde(default)]
    pub thumb: Option<SharedString>,
    #[serde(default)]
    pub width: Option<f32>,
    #[serde(default)]
    pub height: Option<f32>,
}

impl MessageAttachment {
    /// An image attachment as the shell opens it.
    fn image(&self) -> ImageRef {
        ImageRef {
            name: self.name.clone(),
            meta: self.meta.clone(),
            alt: self.alt.clone(),
            src: self.src.clone(),
            original: self.original.clone(),
            thumb: self.thumb.clone(),
            width: self.width,
            height: self.height,
            ..ImageRef::default()
        }
    }
}

type FileOf = fn(&MessageAttachment) -> ShownFile;
type OnOpen = Rc<dyn Fn(&MessageAttachment, &mut Window, &mut App)>;
type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type Fill = Box<dyn FnOnce(El) -> El>;

/// What you said.
#[derive(IntoElement)]
pub struct You {
    id: ElementId,
    moves: Option<SharedString>,
    focus: Option<FocusHandle>,
    said: Option<Fill>,
    at: Option<SharedString>,
    attach: Vec<MessageAttachment>,
    on_open_attachment: Option<OnOpen>,
    file_of: Option<FileOf>,
    delivery: Delivery,
    unfurl: Vec<AnyElement>,
    comments: Option<AnyElement>,
    on_undo: Option<Then>,
    on_send_again: Option<Then>,
}

impl You {
    /// Can be given focus, as the message a search found is; no Tab stops at it.
    pub fn focus(mut self, focus: FocusHandle) -> You {
        self.focus = Some(focus);
        self
    }

    /// What it moves by between the composer's queue and the thread (the web's `data-move`), in a
    /// [`MessageMotion`](althar_kit::motion::message_motion::MessageMotion).
    pub fn moves(mut self, key: impl Into<SharedString>) -> You {
        self.moves = Some(key.into());
        self
    }

    pub fn new(id: impl Into<ElementId>) -> You {
        You {
            id: id.into(),
            said: None,
            at: None,
            attach: Vec::new(),
            on_open_attachment: None,
            file_of: None,
            moves: None,
            focus: None,
            delivery: Delivery::Delivered,
            unfurl: Vec::new(),
            comments: None,
            on_undo: None,
            on_send_again: None,
        }
    }

    /// The words you said. Empty, there is no bubble of words.
    pub fn said(mut self, said: impl Into<SharedString>) -> You {
        let said: SharedString = said.into();
        self.said = (!said.is_empty()).then(|| Box::new(move |p: El| p.text(said)) as Fill);
        self
    }

    /// What you said, where it is more than words: the paragraph, to fill.
    pub fn said_with(mut self, fill: impl FnOnce(El) -> El + 'static) -> You {
        self.said = Some(Box::new(fill));
        self
    }

    /// When you sent it. Shown once it is delivered.
    pub fn at(mut self, at: impl Into<SharedString>) -> You {
        self.at = Some(at.into());
        self
    }

    pub fn attach(mut self, attach: Vec<MessageAttachment>) -> You {
        self.attach = attach;
        self
    }

    /// The file each of its files is, which opens beside the thread, with the shell's `open_file`, where that is one.
    pub fn file_of(mut self, file: fn(&MessageAttachment) -> ShownFile) -> You {
        self.file_of = Some(file);
        self
    }

    /// Open a file or pasted text. Images open with the shell's `open_image`. Without it, file chips do not open.
    pub fn on_open_attachment(
        mut self,
        on: impl Fn(&MessageAttachment, &mut Window, &mut App) + 'static,
    ) -> You {
        self.on_open_attachment = Some(Rc::new(on));
        self
    }

    /// Where it stands with the agent. Delivered by default.
    pub fn delivery(mut self, delivery: Delivery) -> You {
        self.delivery = delivery;
        self
    }

    /// The links you pasted, unfurled in the bubble under what you said, each a row of its own.
    pub fn unfurl(mut self, links: impl IntoIterator<Item = impl IntoElement>) -> You {
        (self.unfurl).extend(links.into_iter().map(IntoElement::into_any_element));
        self
    }

    /// What you said of lines of the diff, each with its code, in the bubble after your words.
    pub fn comments(mut self, comments: impl IntoElement) -> You {
        self.comments = Some(comments.into_any_element());
        self
    }

    /// Restores this turn's files and conversation. Offered only for a delivered, checkpointed message.
    pub fn on_undo(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> You {
        self.on_undo = Some(Rc::new(on));
        self
    }

    /// Starts its agent again to read it, or tries its turn again.
    pub fn on_send_again(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> You {
        self.on_send_again = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for You {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.into_el(window, cx)
    }
}

impl IntoEl for You {
    fn into_el(self, window: &mut Window, cx: &mut App) -> El {
        let t = words().kit.thread.you;
        let id = self.id.clone();
        let queued = self.delivery == Delivery::Queued;
        if let Some(focus) = &self.focus {
            althar_kit::text::selection::words_in(focus, cx);
        }
        // Found by a search, it has the focus, and shows it where a key took the person there.
        let ringed = (self.focus.as_ref())
            .is_some_and(|focus| focus.is_focused(window) && control::focus_shows(window));
        let you = el(&STYLES, if queued { "you queued" } else { "you" })
            .tag("article")
            .when(ringed, |you| you.state(State::FocusVisible, true))
            .attr("data-rhythm", Rhythm::You.name())
            .when(!queued, |you| you.attr("data-thread-prompt", ""))
            .on(div()
                .id(id.clone())
                .role(Role::Article)
                .aria_label(if queued { t.you_queued } else { t.you })
                .when_some(self.focus, |you, focus| {
                    you.track_focus(&focus.tab_stop(false))
                }));
        let mut you = match self.moves {
            Some(key) => (you.attr("data-move", key.clone()))
                .finish(move |you| message(&key, you, |item| item)),
            None => you.observed(),
        };

        if !self.attach.is_empty() {
            let set: Rc<[MessageAttachment]> = self.attach.into();
            let mut attach =
                within_share(el(&STYLES, "attach"), (id.clone(), "attach"), None, false);
            for (at, one) in set.iter().enumerate() {
                attach = attach.element(Chip {
                    id: (id.clone(), SharedString::from(format!("attach-{at}"))).into(),
                    a: one.clone(),
                    set: set.clone(),
                    on_open: self.on_open_attachment.clone(),
                    file_of: self.file_of,
                });
            }
            you = you.child(attach);
        }

        // Images sent with nothing written have no bubble of words.
        if self.said.is_some() || !self.unfurl.is_empty() || self.comments.is_some() {
            // As wide as the bubble may be where it holds comments, which take the width they can for the code.
            let fills = self.comments.is_some();
            let mut body = within_share(
                el(&STYLES, "body"),
                (id.clone(), "body"),
                queued.then_some("body"),
                fills,
            );
            if let Some(fill) = self.said {
                body = body.child(fill(
                    el(&STYLES, "said").tag("p").attr("data-thread-preview", ""),
                ));
            }
            if !self.unfurl.is_empty() {
                let links = self.unfurl.into_iter();
                body = body.child(links.fold(el(&STYLES, "unfurl"), |all, link| all.element(link)));
            }
            if let Some(comments) = self.comments {
                body = body.child(el(&STYLES, "comments").element(comments));
            }
            you = you.child(body);
        }

        let mut at = el(&STYLES, "at").tag("span").when(queued, |at| {
            // Its own key: what comes in after a beat is kept from frame to frame by it.
            at.id((id.clone(), "at"))
                .on(div().id((id.clone(), "at")))
                .finish(|at| at.part("at").into_any_element())
        });
        if let (Some(on_undo), Delivery::Delivered) = (self.on_undo, self.delivery) {
            let undo: ElementId = (id.clone(), "undo").into();
            at = at.child(el(&STYLES, "undo").style("display", "inline-flex").styling(
                LinkButton::new(undo, t.undo).on_click(move |_, window, cx| on_undo(window, cx)),
            ));
        }
        let again = |label: &'static str, on: Option<Then>, at: El| match on {
            Some(on) => {
                let again: ElementId = (id.clone(), "again").into();
                at.element(lazy(move |_, _| {
                    LinkButton::new(again, label).on_click(move |_, window, cx| on(window, cx))
                }))
            }
            None => at,
        };
        let problem = |words: &'static str| {
            el(&STYLES, "notSent")
                .tag("span")
                .glyph(Icon::new(IconName::Problem).size(11.))
                .text(words)
        };
        at = match self.delivery {
            Delivery::NotSent => {
                let at = at.child(problem(t.not_sent));
                again(t.send_again, self.on_send_again, at)
            }
            Delivery::Held => {
                let at = at.child(problem(t.held));
                again(t.try_again, self.on_send_again, at)
            }
            Delivery::Queued => at
                .glyph(Icon::new(IconName::Clock).size(11.))
                .text(t.queued),
            Delivery::Interrupting => at
                .element(Spinner::new((id.clone(), "interrupting")).size(SpinnerSize::Small))
                .text(t.interrupting),
            Delivery::Delivered => match self.at {
                Some(when) => at.text(when),
                None => at,
            },
        };
        you.child(at)
    }
}

/// How far from the chip's own shape a picture may be and still fill it: a strip or a tall shot fits whole instead.
const FILLS_WIDE: f32 = 2.4;
const FILLS_TALL: f32 = 1.;

/// Whether a picture of this shape is drawn whole in its chip rather than filling it.
pub fn whole(width: Option<f32>, height: Option<f32>) -> bool {
    match (width, height) {
        (Some(width), Some(height)) if height > 0. => {
            let ratio = width / height;
            ratio > FILLS_WIDE || ratio < FILLS_TALL
        }
        _ => false,
    }
}

/// One attachment's chip. An image opens with the shell's `open_image`, with the message's other images a key away;
/// a file opens wherever the consumer sends it. Without either, the chip is still.
#[derive(IntoElement)]
struct Chip {
    id: ElementId,
    a: MessageAttachment,
    set: Rc<[MessageAttachment]>,
    on_open: Option<OnOpen>,
    file_of: Option<FileOf>,
}

impl RenderOnce for Chip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = words().kit.thread.you;
        let Chip {
            id,
            a,
            set,
            on_open,
            file_of,
        } = self;
        // A file opens beside the thread, where it says which it is and there is somewhere to.
        let on_open = on_open.or_else(|| {
            let (file, open) = file_of.zip(thread_shell().open_file.clone())?;
            Some(Rc::new(
                move |one: &MessageAttachment, window: &mut Window, cx: &mut App| {
                    open(file(one), window, cx);
                },
            ) as OnOpen)
        });
        match a.kind {
            AttachmentKind::Image => {
                let shell = thread_shell();
                let body = |chip: El| {
                    chip.child(thumb(&a))
                        .child(el(&STYLES, "name").tag("span").text(a.name.clone()))
                };
                let held = el(&STYLES, "held").tag("span");
                let save = SavePicture::new((id.clone(), "save"), a.image()).into_el(window, cx);
                let held = match shell.open_image.clone() {
                    Some(open) => {
                        let label: SharedString = t.view(&a.name).into();
                        let forced = forced::take(Kind::new("button").attr("aria-label", &label));
                        let mut pressable = Pressable::new(id.clone(), label, forced);
                        let (image, images) = (
                            a.image(),
                            set.iter()
                                .filter(|one| one.kind == AttachmentKind::Image)
                                .map(MessageAttachment::image)
                                .collect::<Vec<_>>(),
                        );
                        pressable.on_click = Some(Rc::new(move |_, window, cx| {
                            open(image.clone(), Some(images.clone()), window, cx)
                        }));
                        let (root, pointer) = pressable.build(window, cx);
                        held.child(body(
                            el(&STYLES, "chip image")
                                .tag("button")
                                .id(id)
                                .pointer(pointer)
                                .on(root)
                                .observed(),
                        ))
                    }
                    None => held.child(body(
                        el(&STYLES, "chip image still")
                            .tag("span")
                            .on(div()
                                .id(id)
                                .role(Role::Image)
                                .aria_label(a.alt.clone().unwrap_or(a.name.clone())))
                            .observed(),
                    )),
                };
                match save {
                    Some(save) => held.child(save),
                    None => held,
                }
            }
            AttachmentKind::File | AttachmentKind::Folder | AttachmentKind::Paste => {
                let paste = a.kind == AttachmentKind::Paste;
                let icon = match a.kind {
                    AttachmentKind::Paste => IconName::List,
                    AttachmentKind::Folder => IconName::Folder,
                    _ => IconName::File,
                };
                let body = |chip: El| {
                    let mut main = el(&STYLES, "main")
                        .tag("span")
                        .child(el(&STYLES, "name").tag("span").text(a.name.clone()));
                    if let Some(meta) = a.meta.clone().filter(|meta| !meta.is_empty()) {
                        main = main.child(el(&STYLES, "meta").tag("span").text(meta));
                    }
                    chip.child(
                        el(&STYLES, "icon")
                            .tag("span")
                            .glyph(Icon::new(icon).size(13.)),
                    )
                    .child(main)
                };
                match on_open.filter(|_| a.opens != Some(false)) {
                    None => body(el(&STYLES, "chip still").tag("span")),
                    Some(on_open) => {
                        let label: SharedString = if paste {
                            t.show_paste(&a.name).into()
                        } else {
                            t.open(&a.name).into()
                        };
                        let forced = forced::take(Kind::new("button").attr("aria-label", &label));
                        let mut pressable = Pressable::new(id.clone(), label, forced);
                        let opened = a.clone();
                        pressable.on_click =
                            Some(Rc::new(move |_, window, cx| on_open(&opened, window, cx)));
                        let (root, pointer) = pressable.build(window, cx);
                        body(
                            el(&STYLES, "chip")
                                .tag("button")
                                .id(id)
                                .pointer(pointer)
                                .on(root)
                                .observed(),
                        )
                        .child(
                            el(&STYLES, "go")
                                .tag("svg")
                                .styling(Icon::new(IconName::External).size(11.)),
                        )
                    }
                }
            }
        }
    }
}

/// An image's picture in its chip: filling it where it is about the chip's shape, whole where cropping it would
/// leave only its middle, and the picture icon where it doesn't load.
///
/// `object-fit` is the browser's; here the picture is laid by hand. Its box is as wide as the chip and as tall as its
/// own shape makes it at that width, or as its place is where that is taller: past its place it goes on under the
/// name, to the chip's edge. It covers that box from its middle, or stands whole inside `.thumb[data-whole]`'s padding.
fn thumb(a: &MessageAttachment) -> El {
    let shown = a.thumb.as_ref().or(a.src.as_ref());
    let svg = shown.and_then(|src| svg_of(src));
    let area = el(&STYLES, "imageArea").tag("span");
    let whole = whole(a.width, a.height);
    let room = if whole { ROOM } else { 0. };
    let shot = shown.and_then(|src| addressed(src));
    let natural = match (&shot, &svg) {
        (None, Some(svg)) => natural_size(svg),
        _ => a.width.zip(a.height),
    }
    .filter(|(width, height)| *width > 0. && *height > 0.);
    let tall = boxed(natural, room);
    // The chip clips it to its own corners, the upper ones.
    let round = if whole { 0. } else { CORNER };
    let picture = match (shot, svg) {
        (Some(shot), _) => shot
            .absolute()
            .left(px(room))
            .top(px(room))
            .w(px(AREA.0 - room * 2.))
            .h(px(tall - room * 2.))
            .rounded_t(px(round))
            .object_fit(match whole {
                true => gpui_kit::ObjectFit::Contain,
                false => gpui_kit::ObjectFit::Cover,
            })
            .into_any_element(),
        (None, Some(svg)) => {
            let (across, down) = laid(natural, (AREA.0, tall), room, whole);
            // What covers a taller place than its own shape makes is cut at its sides, and its corners with them.
            let round = if across > AREA.0 { 0. } else { round };
            div()
                .absolute()
                .left(px(0.))
                .top(px(0.))
                .w(px(AREA.0))
                .h(px(tall))
                .overflow_hidden()
                .child(
                    div()
                        .absolute()
                        .left(px((AREA.0 - across) / 2.))
                        .top(px((tall - down) / 2.))
                        .w(px(across))
                        .h(px(down))
                        .child(Picture::new(svg).image().corners(gpui_kit::Corners {
                            top_left: px(round),
                            top_right: px(round),
                            ..Default::default()
                        })),
                )
                .into_any_element()
        }
        (None, None) => return area.glyph(Icon::new(IconName::Image).size(16.)),
    };
    area.attr("data-drawn", "true").child(
        el(&STYLES, "thumb")
            .tag("img")
            .when(whole, |thumb| thumb.attr("data-whole", "true"))
            .style("position", "relative")
            .element(picture),
    )
}

/// The picture's place, `.image`'s width by `.imageArea`'s height; `.thumb[data-whole]`'s padding; `.chip`'s corners.
const AREA: (f32, f32) = (120., 68.);
const ROOM: f32 = 6.;
const CORNER: f32 = 10.;

/// How tall the picture's box is: as its own shape makes it at the chip's width, `room` round it, and no less than its
/// place.
fn boxed(natural: Option<(f32, f32)>, room: f32) -> f32 {
    natural.map_or(AREA.1, |(width, height)| {
        ((AREA.0 - room * 2.) * height / width + room * 2.).max(AREA.1)
    })
}

/// How large the picture is drawn in a box `across` by `down`, `room` round it: whole, or covering it.
fn laid(
    natural: Option<(f32, f32)>,
    (across, down): (f32, f32),
    room: f32,
    whole: bool,
) -> (f32, f32) {
    let (across, down) = (across - room * 2., down - room * 2.);
    let Some((width, height)) = natural else {
        return (across, down);
    };
    let (wide, high) = (across / width, down / height);
    let scale = if whole {
        wide.min(high)
    } else {
        wide.max(high)
    };
    (width * scale, height * scale)
}

#[cfg(test)]
mod tests {
    use super::{ROOM, boxed, laid, whole};

    #[test]
    fn a_picture_about_the_chips_shape_fills_it() {
        assert!(!whole(Some(1440.), Some(900.)));
    }

    #[test]
    fn a_picture_is_as_tall_as_its_shape_makes_it_and_no_less_than_its_place() {
        // A screenshot goes on under the name; a wide one covers its place, cut at its sides.
        assert_eq!(boxed(Some((1440., 900.)), 0.), 75.);
        assert_eq!(
            laid(Some((1440., 900.)), (120., 75.), 0., false),
            (120., 75.)
        );
        assert_eq!(boxed(Some((200., 100.)), 0.), 68.);
        assert_eq!(
            laid(Some((200., 100.)), (120., 68.), 0., false),
            (136., 68.)
        );
        // A strip stands whole in the middle of its place, its shape kept.
        assert_eq!(boxed(Some((540., 90.)), ROOM), 68.);
        assert_eq!(
            laid(Some((540., 90.)), (120., 68.), ROOM, true),
            (108., 18.)
        );
    }

    #[test]
    fn a_strip_or_a_tall_shot_is_drawn_whole() {
        assert!(whole(Some(677.), Some(91.)));
        assert!(whole(Some(400.), Some(900.)));
    }

    #[test]
    fn a_picture_of_no_known_size_fills_it() {
        assert!(!whole(None, None));
        assert!(!whole(Some(100.), Some(0.)));
    }
}
