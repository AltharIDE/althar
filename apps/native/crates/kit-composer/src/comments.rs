//! `composer/Comments`: comments the person made on something beside the conversation, waiting in the composer to go
//! with what they write (ADR-100): today a spot on a page, pointed at; a line of the diff can be one too (DEV-175).
//!
//! Each is a [`CommentChip`] among the person's own attachments, with a picture of the spot small, its number and what
//! they said; pointed at, its [`CommentCard`] says the rest, as the lead will get it; pressed, it opens again where it
//! was made; ✕ takes it off.
//!
//! Where the web leans on CSS the engine doesn't draw, it is done by hand here: a picture is placed at its top left, scaled to cover its box
//! (`object-fit: cover; object-position: left top`), by the size the comment gives it. The web's `text` prop, which
//! overrides the chip's words, is not ported: the words are the kit's.

use std::{cell::RefCell, rc::Rc, sync::Arc};

use althar_kit::{
    ActiveTheme,
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::IconName,
    observe::{Observe as _, ObservePart as _},
    primitives::{
        HoverCard, IconButton, IconButtonSize, KeyValues, OpenWith, Placement, Pressable,
    },
    theme::colour,
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, MouseButton, ObjectFit,
    RenderOnce, SharedString, Styled as _, StyledImage as _, Window, div, img,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

static STYLES: Module = Module::new("composer/Comments/Comments.module.css");

/// How a fact of what a comment is on is shown on its card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FactKind {
    #[default]
    Words,
    Code,
    /// Drawn as a swatch beside its value.
    Colour,
    Quote,
}

/// One fact of what a comment is on, as its card lists it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CommentFact {
    pub label: SharedString,
    pub value: SharedString,
    pub kind: Option<FactKind>,
}

/// A picture of the spot, with its size in pixels.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CommentCrop {
    pub src: SharedString,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ComposerComment {
    pub id: SharedString,
    /// Its number, as its pin on the page has it.
    pub n: u32,
    /// What the person said.
    pub note: SharedString,
    /// Where it is, at a glance: `span.needs`.
    pub place: SharedString,
    /// Availability of the original spot or its crop.
    pub status: Option<SharedString>,
    pub crop: Option<CommentCrop>,
    /// What its card lists, in order.
    pub facts: Vec<CommentFact>,
}

/// What a story's JSON gives a chip or a card, beside its handlers.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CommentChipProps {
    pub comment: ComposerComment,
}

type On = Rc<dyn Fn(&mut Window, &mut App)>;

/// A comment waiting in the composer: its crop small, its number and words, the place it is on; its card on hover.
#[derive(IntoElement)]
pub struct CommentChip {
    id: ElementId,
    comment: ComposerComment,
    /// The chip's name: its number and words, and its status where it has one.
    name: SharedString,
    /// The open button's states as a `States` cell forces them, taken as it is made.
    forced: althar_kit::forced::Forced,
    on_open: Option<On>,
    on_remove: Option<IconButton>,
    /// What the composer does once it is taken off.
    then_removed: Rc<RefCell<Option<On>>>,
}

impl CommentChip {
    pub fn new(id: impl Into<ElementId>, comment: ComposerComment) -> CommentChip {
        let t = words().kit.composer.comment_chip;
        let name: SharedString = [
            Some(t.open(comment.n as f64, &comment.note)),
            comment.status.as_ref().map(|status| status.to_string()),
        ]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
        .into();
        CommentChip {
            id: id.into(),
            forced: forced::take(Kind::new("button").attr("aria-label", &name)),
            name,
            comment,
            on_open: None,
            on_remove: None,
            then_removed: Rc::default(),
        }
    }

    /// What it moves by among what is attached: its comment's id.
    pub(crate) fn key(&self) -> SharedString {
        self.comment.id.clone()
    }

    /// Does `then` once it is taken off, after the consumer has.
    pub(crate) fn then_removed(
        self,
        then: impl Fn(&mut Window, &mut App) + 'static,
    ) -> CommentChip {
        *self.then_removed.borrow_mut() = Some(Rc::new(then));
        self
    }

    /// The chip as it stood, to fade where it was once it is taken off: nothing in it answers.
    pub(crate) fn still(&self) -> impl Fn(&mut Window, &mut App) -> AnyElement + 'static {
        let (id, comment) = (self.id.clone(), self.comment.clone());
        let (opens, removes) = (self.on_open.is_some(), self.on_remove.is_some());
        move |_, _| {
            let mut chip = CommentChip::new((id.clone(), "still"), comment.clone());
            if opens {
                chip = chip.on_open(|_, _| {});
            }
            if removes {
                chip = chip.on_remove(|_, _| {});
            }
            chip.into_any_element()
        }
    }

    /// Opens it again where it was made, to change it. Without it, the chip is only read.
    pub fn on_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CommentChip {
        self.on_open = Some(Rc::new(on));
        self
    }

    /// Takes it off. Without it, no ✕.
    pub fn on_remove(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CommentChip {
        // Made now, so a `States` cell forcing the chip's parts finds it after the open button, as the page has them.
        let t = words().kit.composer.comment_chip;
        let then = self.then_removed.clone();
        self.on_remove = Some(
            IconButton::new(
                (self.id.clone(), "remove"),
                IconName::Close,
                t.remove(self.comment.n as f64),
            )
            .size(IconButtonSize::Small)
            .on_click(move |_, window, cx| {
                on(window, cx);
                let then = then.borrow().clone();
                if let Some(then) = then {
                    then(window, cx);
                }
            }),
        );
        self
    }
}

impl RenderOnce for CommentChip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let comment = self.comment;
        // `.chip:has(.open:active)`: the open button is made inside the hover card, where the chip's `:has()` doesn't
        // see its press, so the button says it here and the chip scales by the module's own declaration, set inline.
        // A press forced on a story's cell is known as the chip is made; the pointer's, the frame after it lands.
        let held = window.use_keyed_state((id.clone(), "held"), cx, |_, _| false);
        let pressed = self.forced.pressed || *held.read(cx);
        let open = {
            let (id, comment, name, forced, on_open) = (
                id.clone(),
                comment.clone(),
                self.name.clone(),
                self.forced,
                self.on_open.clone(),
            );
            OpenWith(Box::new(move |opening| {
                let button = ChipButton {
                    id: (id, "open").into(),
                    name,
                    comment,
                    focus: opening.focus,
                    description: opening.description,
                    forced,
                    held: held.clone(),
                    on_open,
                };
                (button.into_any_element(), true)
            }))
        };
        let card_words = card_words(&comment);
        // `.remove`, the IconButton's class. It sits over the open button, which would hear its press too, so it keeps
        // the press to itself.
        let remove = self.on_remove.map(|button| {
            el(&STYLES, "remove")
                .on_div(
                    div()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                )
                .element(button)
        });

        el(&STYLES, "chip")
            .tag("span")
            .id(id.clone())
            .when(pressed, |chip| {
                chip.style("transform", "scale(var(--scale-press))")
            })
            // It moves by its own transform: named for the motion capture as the web names it, by its class.
            .on(div().id((id.clone(), "chip")))
            .finish(|chip| chip.part("chip").into_any_element())
            .element(
                HoverCard::new(
                    (id.clone(), "card"),
                    open,
                    CommentCard::new(comment).into_any_element(),
                    card_words,
                )
                .placement(Placement::Above)
                .width(316.),
            )
            .when_some(remove, |chip, remove| chip.child(remove))
    }
}

/// The chip's own button: `.open`, its thumb and its words in it.
#[derive(IntoElement)]
struct ChipButton {
    id: ElementId,
    name: SharedString,
    comment: ComposerComment,
    focus: gpui_kit::FocusHandle,
    description: Option<SharedString>,
    forced: althar_kit::forced::Forced,
    /// Whether it is held down, for its chip.
    held: gpui_kit::Entity<bool>,
    on_open: Option<On>,
}

impl RenderOnce for ChipButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let on_open = self.on_open;
        let (root, pointer) = Pressable {
            focus: Some(self.focus),
            description: self.description,
            on_click: on_open.map(|on| {
                Rc::new(move |_: &_, window: &mut Window, cx: &mut App| on(window, cx))
                    as althar_kit::primitives::ClickHandler
            }),
            ..Pressable::new(self.id.clone(), self.name, self.forced)
        }
        .build(window, cx);
        if *self.held.read(cx) != pointer.held {
            self.held.update(cx, |held, _| *held = pointer.held);
            window.refresh();
        }
        let comment = self.comment;
        let thumb = el(&STYLES, "thumb")
            .tag("span")
            .attr("aria-hidden", "true")
            .when_some(comment.crop.clone(), |thumb, crop| {
                thumb.child(El::new().tag("img").element(cover(&crop, THUMB, THUMB)))
            })
            .when(comment.crop.is_none(), |thumb| {
                thumb.child(el(&STYLES, "n").tag("span").text(comment.n.to_string()))
            });
        el(&STYLES, "open")
            .tag("button")
            .attr("type", "button")
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .finish(|button| button.observe().into_any_element())
            .child(thumb)
            .child(
                el(&STYLES, "words")
                    .tag("span")
                    .child(
                        el(&STYLES, "note")
                            .tag("span")
                            .text(format!("{}. {}", comment.n, comment.note)),
                    )
                    .child(match &comment.status {
                        None => el(&STYLES, "place").tag("span").text(comment.place.clone()),
                        Some(status) => el(&STYLES, "status").tag("span").text(status.clone()),
                    }),
            )
    }
}

/// `.thumb { width: 30px; height: 30px }`.
const THUMB: f32 = 30.;

/// What `object-fit: cover; object-position: left top` makes of a picture in a box `width` by `height`: drawn at the
/// scale that covers it, from its top left corner, what is past the box cut by the box's `overflow: hidden`.
fn cover(crop: &CommentCrop, width: f32, height: f32) -> AnyElement {
    let scale = if crop.width > 0. && crop.height > 0. {
        (width / crop.width).max(height / crop.height)
    } else {
        1.
    };
    let Some(picture) = drawn(&crop.src) else {
        return El::new().into_any_element();
    };
    picture
        .absolute()
        .top_0()
        .left_0()
        .w(px(crop.width * scale))
        .h(px(crop.height * scale))
        .object_fit(ObjectFit::Fill)
        .into_any_element()
}

/// A crop as it is drawn: an address the app serves, or a story's.
fn drawn(src: &str) -> Option<gpui_kit::Img> {
    althar_kit::foundations::picture::addressed(src).or_else(|| svg_data(src).map(img))
}

/// An image a `data:` URL holds in SVG, as the stories give one. Another kind of source is the consumer's to read and
/// give as one of these until the app hands images over.
fn svg_data(src: &str) -> Option<Arc<gpui_kit::Image>> {
    let rest = src.strip_prefix("data:image/svg+xml")?;
    let (head, body) = rest.split_once(',')?;
    if head.ends_with(";base64") {
        return None;
    }
    let bytes = body.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (
            bytes[at],
            bytes.get(at + 1).copied().and_then(hex),
            bytes.get(at + 2).copied().and_then(hex),
        ) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            (byte, _, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    Some(Arc::new(gpui_kit::Image::from_bytes(
        gpui_kit::ImageFormat::Svg,
        out,
    )))
}

/// The card's words as a browser reads them for the chip's description: what was said, its status, each fact.
fn card_words(comment: &ComposerComment) -> SharedString {
    let t = words().kit.composer.comment_chip;
    let mut parts = vec![comment.n.to_string(), comment.note.to_string()];
    parts.extend(comment.status.iter().map(|status| status.to_string()));
    for fact in &comment.facts {
        parts.push(fact.label.to_string());
        parts.push(match fact.kind.unwrap_or_default() {
            FactKind::Quote => t.quoted(&fact.value),
            _ => fact.value.to_string(),
        });
    }
    parts.join(" ").into()
}

/// The corners of the card's crop, as `.crop` has them: an `<img>`'s own on the web, the picture's in it here.
const CROP_CORNER: f32 = 6.;

/// What a comment is on, as the lead gets it: the spot as cropped, what was said, and every fact of it.
#[derive(IntoElement)]
pub struct CommentCard {
    comment: ComposerComment,
}

impl CommentCard {
    pub fn new(comment: ComposerComment) -> CommentCard {
        CommentCard { comment }
    }
}

impl RenderOnce for CommentCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().tokens;
        let comment = self.comment;
        let facts = KeyValues::new(
            comment
                .facts
                .iter()
                .map(|fact| (fact.label.clone(), fact_value(fact).into_any_element())),
        )
        .key_width(78.)
        // `.facts { font-size: 12px; color: var(--t-2) }`.
        .text_size(px(12.))
        .text_color(colour(theme.t_2));
        el(&STYLES, "card")
            .tag("span")
            .when_some(comment.crop.clone(), |card, crop| {
                card.child(
                    el(&STYLES, "crop")
                        .tag("img")
                        .style("aspect-ratio", format!("{} / {}", crop.width, crop.height))
                        .element(match drawn(&crop.src) {
                            Some(picture) => picture
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .rounded(px(CROP_CORNER))
                                .object_fit(ObjectFit::Fill)
                                .into_any_element(),
                            None => El::new().into_any_element(),
                        }),
                )
            })
            .child(
                el(&STYLES, "said")
                    .tag("span")
                    .child(el(&STYLES, "n").tag("span").text(comment.n.to_string()))
                    .child(El::new().tag("span").text(comment.note.clone())),
            )
            .when_some(comment.status.clone(), |card, status| {
                card.child(el(&STYLES, "status").tag("span").text(status))
            })
            .child(El::new().element(facts))
    }
}

/// One fact's value, as its kind shows it.
fn fact_value(fact: &CommentFact) -> El {
    let t = words().kit.composer.comment_chip;
    match fact.kind.unwrap_or_default() {
        FactKind::Code => el(&STYLES, "code").tag("code").text(fact.value.clone()),
        // On a line of its own, as the `<dd>` holds it: it stands there by its swatch's foot, which is what makes the line
        // taller than its words at some scales.
        FactKind::Colour => El::new().child(
            el(&STYLES, "colour")
                .tag("span")
                .child(
                    el(&STYLES, "swatch")
                        .tag("span")
                        .style("background", fact.value.clone()),
                )
                .child(el(&STYLES, "code").tag("code").text(fact.value.clone())),
        ),
        FactKind::Quote => el(&STYLES, "quote").tag("span").text(t.quoted(&fact.value)),
        FactKind::Words => El::new().tag("span").text(fact.value.clone()),
    }
}

#[cfg(test)]
mod tests {
    //! The chip and its card: what `Comments.stories.tsx` plays (the chip is named by its number, its words and where
    //! it stands; pressed, it opens; ✕ takes it off), and what its card says of each fact.

    use gpui_kit::accesskit::Role;

    use super::*;
    use crate::harness::{Count, app, click, inside, lines, open as draw, with_role};

    fn comment() -> ComposerComment {
        serde_json::from_value(serde_json::json!({
            "id": "c1", "n": 1, "note": "Say what happened.", "place": "div.banner",
            "facts": [
                { "label": "Element", "value": "div.banner", "kind": "code" },
                { "label": "Text", "value": "Something went wrong.", "kind": "quote" },
                { "label": "Colour", "value": "#26262b", "kind": "colour" },
                { "label": "Size", "value": "592 × 56" }
            ]
        }))
        .unwrap()
    }

    #[test]
    fn it_is_named_by_its_number_and_words_and_says_where_it_is() {
        let mut app = app();
        let cx = draw(&mut app, |_, _| {
            CommentChip::new("chip", comment()).into_any_element()
        });
        let buttons = with_role(Role::Button, cx);
        assert_eq!(buttons.len(), 1);
        assert_eq!(
            buttons[0].node.label(),
            Some("Comment 1: Say what happened.")
        );
        let painted = lines(cx);
        assert!(painted.iter().any(|line| line == "1. Say what happened."));
        assert!(painted.iter().any(|line| line == "div.banner"));
    }

    #[test]
    fn its_status_says_where_its_place_would_and_names_it_too() {
        let mut app = app();
        let cx = draw(&mut app, |_, _| {
            let mut gone = comment();
            gone.status = Some("The page has changed".into());
            CommentChip::new("chip", gone).into_any_element()
        });
        let buttons = with_role(Role::Button, cx);
        assert_eq!(
            buttons[0].node.label(),
            Some("Comment 1: Say what happened. · The page has changed")
        );
        let painted = lines(cx);
        assert!(painted.iter().any(|line| line == "The page has changed"));
        assert!(!painted.iter().any(|line| line == "div.banner"));
    }

    #[test]
    fn only_read_it_has_no_way_off_and_pressed_it_opens() {
        let mut app = app();
        let (opened, removed) = (Count::default(), Count::default());
        let cx = draw(&mut app, {
            let (opened, removed) = (opened.clone(), removed.clone());
            move |_, _| {
                let (opened, removed) = (opened.clone(), removed.clone());
                CommentChip::new("chip", comment())
                    .on_open(move |_, _| opened.bump())
                    .on_remove(move |_, _| removed.bump())
                    .into_any_element()
            }
        });
        let buttons = with_role(Role::Button, cx);
        let names: Vec<_> = buttons
            .iter()
            .map(|node| node.node.label().unwrap_or_default().to_string())
            .collect();
        assert_eq!(names, ["Comment 1: Say what happened.", "Remove comment 1"]);
        click(inside(60., 28.), cx);
        assert_eq!((opened.get(), removed.get()), (1, 0));
        let at = buttons[1].bounds.center();
        click(at, cx);
        assert_eq!((opened.get(), removed.get()), (1, 1));

        let mut app = crate::harness::app();
        let cx = draw(&mut app, |_, _| {
            CommentChip::new("chip", comment()).into_any_element()
        });
        assert_eq!(with_role(Role::Button, cx).len(), 1);
    }

    #[test]
    fn its_card_lists_every_fact_each_as_its_kind_shows_it() {
        let mut app = app();
        let cx = draw(&mut app, |_, _| {
            CommentCard::new(comment()).into_any_element()
        });
        let painted = lines(cx);
        for words in [
            "Say what happened.",
            "Element",
            "div.banner",
            "“Something went wrong.”",
            "#26262b",
            "592 × 56",
        ] {
            assert!(
                painted.iter().any(|line| line == words),
                "{words} in {painted:?}"
            );
        }
    }
}
