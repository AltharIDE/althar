//! `board/ArtifactTile`: an artifact's own chat on the board (ADR-104), once there is something of it to show: a tile
//! that is mostly the artifact itself, its latest version as a picture, where it stands on a chip, its title on a band
//! across its foot. In Needs you while its chat asks the person something, what it asks under it, with its choices,
//! answered on the tile; in Running while its chat works on the next version. Nothing on it moves: the board is
//! glanced at, not watched. Pressed, it opens the artifact.
//!
//! A picture is the `data:image/svg+xml` document the story gives, drawn in its box (`object-fit: contain`); other
//! sources draw nothing. A choice's press stops at the choice: it never opens the tile.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{
        Icon, IconName,
        picture::{Picture, addressed},
    },
    primitives::{LiveDot, Pressable},
};
use althar_words::words;
use gpui_kit::StyledImage as _;
use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
    prelude::FluentBuilder as _,
};

type Answer = Rc<dyn Fn(&str)>;

use crate::{Open, Shape, card, card_title};

static STYLES: Module = Module::new("board/ArtifactTile/ArtifactTile.module.css");

/// One choice of a question: what it answers with, and what it says.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub value: SharedString,
    pub label: SharedString,
}

/// What its chat asks: in words alone, or with choices answered on the tile.
#[derive(Clone)]
pub enum Question {
    Words(SharedString),
    Choices {
        text: SharedString,
        options: Vec<Choice>,
        /// Answers it with the choice pressed.
        on_answer: Answer,
    },
}

/// A tile for an artifact's chat.
#[derive(IntoElement)]
pub struct ArtifactTile {
    id: ElementId,
    title: SharedString,
    asks: bool,
    word: SharedString,
    picture: Option<SharedString>,
    question: Option<Question>,
    doing: Option<SharedString>,
    current: bool,
    on_open: Option<Open>,
    style: StyleRefinement,
}

impl ArtifactTile {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        asks: bool,
        word: impl Into<SharedString>,
    ) -> ArtifactTile {
        ArtifactTile {
            id: id.into(),
            title: title.into(),
            asks,
            word: word.into(),
            picture: None,
            question: None,
            doing: None,
            current: false,
            on_open: None,
            style: StyleRefinement::default(),
        }
    }

    /// A picture of its latest version as drawn (an inline SVG document); without one, the artifact's glyph.
    pub fn picture(mut self, picture: Option<SharedString>) -> ArtifactTile {
        self.picture = picture;
        self
    }

    pub fn question(mut self, question: Question) -> ArtifactTile {
        self.question = Some(question);
        self
    }

    /// What its chat is at, while it works.
    pub fn doing(mut self, doing: impl Into<SharedString>) -> ArtifactTile {
        self.doing = Some(doing.into());
        self
    }

    pub fn current(mut self, current: bool) -> ArtifactTile {
        self.current = current;
        self
    }

    pub fn on_open(mut self, open: impl Fn(&mut Window, &mut App) + 'static) -> ArtifactTile {
        self.on_open = Some(Rc::new(open));
        self
    }
}

impl Styled for ArtifactTile {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The document a `data:image/svg+xml` source holds, percent-decoded. Other sources give nothing.
fn document_of(src: &str) -> Option<SharedString> {
    let (head, body) = src.strip_prefix("data:")?.split_once(',')?;
    if !head.starts_with("image/svg+xml") || head.ends_with(";base64") {
        return None;
    }
    let raw = body.as_bytes();
    let mut bytes = Vec::with_capacity(raw.len());
    let mut at = 0;
    while at < raw.len() {
        match raw[at] {
            b'%' if raw.len() >= at + 3 => {
                let hex = std::str::from_utf8(&raw[at + 1..at + 3]).ok()?;
                bytes.push(u8::from_str_radix(hex, 16).ok()?);
                at += 3;
            }
            byte => {
                bytes.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8(bytes).ok().map(Into::into)
}

impl RenderOnce for ArtifactTile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.board.artifact_tile;
        let id = self.id;
        let asks = self.asks;
        let shell = card(&id, Shape::Card, self.current, self.on_open.clone())
            .class(&STYLES, "tile")
            .when(asks, |shell| shell.attr("data-asks", "true"))
            .refine(&self.style);
        let picture = match self.picture.as_deref().and_then(document_of) {
            Some(svg) => El::new()
                .tag("img")
                .on(div().id((id.clone(), "image")).role(Role::Image))
                .observed()
                .class(&STYLES, "image")
                .element(Picture::new(svg).contained()),
            None if self.picture.is_some() => El::new()
                .tag("img")
                .on(div().id((id.clone(), "image")).role(Role::Image))
                .observed()
                .class(&STYLES, "image")
                .when_some(
                    self.picture.as_deref().and_then(addressed),
                    |image, shot| {
                        image.element(
                            shot.absolute()
                                .size_full()
                                .object_fit(gpui_kit::ObjectFit::Cover),
                        )
                    },
                ),
            None => el(&STYLES, "glyph").tag("span").child(
                El::new()
                    .tag("svg")
                    .styling(Icon::new(IconName::Boards).size(24.)),
            ),
        };
        let chip = el(&STYLES, "chip")
            .tag("div")
            .when(asks, |chip| chip.attr("data-asks", "true"))
            .map(|chip| match asks {
                true => chip.child(
                    El::new()
                        .tag("svg")
                        .styling(Icon::new(IconName::Boards).size(11.)),
                ),
                false => chip.element(LiveDot::new((id.clone(), "live"))),
            })
            .text(self.word.clone());
        let title = card_title(&id, self.title.clone(), self.on_open.clone(), window, cx)
            .class(&STYLES, "title");
        let art = el(&STYLES, "art")
            .child(el(&STYLES, "picture").tag("span").child(picture))
            .child(chip)
            .child(title);
        let ask = self.question.clone().map(|question| {
            let (said, choices) = match &question {
                Question::Words(said) => (said.clone(), None),
                Question::Choices {
                    text: said,
                    options,
                    on_answer,
                } if !options.is_empty() => {
                    (said.clone(), Some((options.clone(), on_answer.clone())))
                }
                Question::Choices { text: said, .. } => (said.clone(), None),
            };
            let group = choices.map(|(options, on_answer)| {
                let buttons: Vec<El> = options
                    .into_iter()
                    .map(|one| {
                        let label = SharedString::from(text.answer(&one.label));
                        let value = one.value.clone();
                        let on_answer = on_answer.clone();
                        let (root, pointer) = Pressable {
                            on_click: Some(Rc::new(
                                move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                                    crate::own_press(cx);
                                    on_answer(&value)
                                },
                            )),
                            ..Pressable::new(
                                (
                                    id.clone(),
                                    SharedString::from(format!("choice-{}", one.value)),
                                )
                                    .into(),
                                label,
                                forced::take(Kind::new("button")),
                            )
                        }
                        .build(window, cx);
                        el(&STYLES, "choice")
                            .tag("button")
                            .attr("type", "button")
                            .pointer(pointer)
                            .on(root)
                            .observed()
                            .text(one.label)
                    })
                    .collect();
                el(&STYLES, "choices")
                    .tag("fieldset")
                    .on(div()
                        .id((id.clone(), "choices"))
                        .role(Role::Group)
                        .aria_label(said.clone()))
                    .observed()
                    .children(buttons)
            });
            el(&STYLES, "ask")
                .child(el(&STYLES, "question").tag("p").text(said))
                .when_some(group, |ask, group| ask.child(group))
        });
        let doing = match (&self.question, self.doing) {
            (None, Some(doing)) if !doing.is_empty() => {
                Some(el(&STYLES, "doing").tag("p").text(doing))
            }
            _ => None,
        };
        shell
            .child(art)
            .when_some(ask, |shell, ask| shell.child(ask))
            .when_some(doing, |shell, doing| shell.child(doing))
    }
}
