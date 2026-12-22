//! `setup/CoAuthor`: whether Althar signs the work it sends to the code host, shown on a commit as the host shows one:
//! the message with the co-author line at its end, and under it the person's face with Althar's beside it. The person
//! stays the author; the agents' own credit lines are taken out either way. Turned off, the line is struck through and
//! Althar's face leaves the commit; and as it is turned off, once, on a card of its own over the commit, why it would be
//! kept: Althar is free, and this line is how most developers hear of it. Althar's mark comes up beside it, dot by dot,
//! in a little light. The card puts it back in one press, or is left off in another, which the person's choice is.
//! Opened again while off, it shows only what goes out. The switch is the consumer's, in the head of what holds this.
//!

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    ActiveTheme as _,
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{
        HalftoneMark, Logo,
        picture::{Picture, css},
    },
    observe::{Observe as _, ObservePart as _},
    primitives::{Button, ButtonVariant, LinkButton, Pressable},
    theme::colour,
};
use althar_words::{Part, words};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

/// The card's light, `radial-gradient(85% 120% at 100% 0%, var(--live-dim) 0%, transparent 62%)`, which the engine
/// doesn't draw: an ellipse of those shares of the card round its top right corner. Its corners are rounded for the
/// card's usual size.
fn light(cx: &App) -> impl IntoElement {
    let dim = css(colour(cx.theme().tokens.live_dim));
    let svg = format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" preserveAspectRatio="none">"#,
            r#"<defs><radialGradient id="g" cx="0" cy="0" r="1" "#,
            r#"gradientTransform="translate(1 0) scale(0.85 1.2)"><stop offset="0" stop-color="{dim}"/>"#,
            r#"<stop offset="0.62" stop-color="{dim}" stop-opacity="0"/></radialGradient></defs>"#,
            r#"<rect width="100" height="100" rx="2.8" ry="8" fill="url(#g)"/></svg>"#
        ),
        dim = dim,
    );
    div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .bottom_0()
        .child(Picture::new(svg))
}

static STYLES: Module = Module::new("setup/CoAuthor/CoAuthor.module.css");

type Turned = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A commit to show it on, as the code host would.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoAuthorCommit {
    pub subject: SharedString,
    /// Its message's body, a line or two.
    #[serde(default)]
    pub body: Option<SharedString>,
    /// Its short hash.
    pub sha: SharedString,
    /// When, as the host says it: committed 12 minutes ago.
    pub when: SharedString,
}

/// Which of the 25 cells are filled, row by row, for a name (`identicon.ts`): FNV-1a, so each name has its own face.
pub fn identicon(name: &str) -> [[bool; 5]; 5] {
    let mut hash: u32 = 0x811c_9dc5;
    for char in name.chars() {
        hash ^= char as u32;
        hash = hash.wrapping_mul(0x0100_0193);
    }
    let mut rows = [[false; 5]; 5];
    for (row, cells) in rows.iter_mut().enumerate() {
        let half: [bool; 3] = std::array::from_fn(|column| (hash >> (row * 3 + column)) & 1 == 1);
        *cells = [half[0], half[1], half[2], half[1], half[0]];
    }
    rows
}

/// Althar as co-author, on a commit as the code host shows it; turned off, it asks once, on a card of its own, why it
/// would stay.
#[derive(IntoElement)]
pub struct CoAuthor {
    id: ElementId,
    on: bool,
    trailer: SharedString,
    author: SharedString,
    commit: CoAuthorCommit,
    picture: Option<AnyElement>,
    asking: Option<bool>,
    on_change: Option<Turned>,
}

impl CoAuthor {
    pub fn new(
        id: impl Into<ElementId>,
        on: bool,
        trailer: impl Into<SharedString>,
        author: impl Into<SharedString>,
        commit: CoAuthorCommit,
    ) -> CoAuthor {
        CoAuthor {
            id: id.into(),
            on,
            trailer: trailer.into(),
            author: author.into(),
            commit,
            picture: None,
            asking: None,
            on_change: None,
        }
    }

    /// Althar's face as the code host shows it, the AltharAi account's picture. The mark on ink, without it.
    pub fn picture(mut self, picture: impl IntoElement) -> CoAuthor {
        self.picture = Some(picture.into_any_element());
        self
    }

    /// Whether it asks why it would stay. Without it, once it is turned off while it shows, until it is turned on
    /// again or left off.
    pub fn asking(mut self, asking: bool) -> CoAuthor {
        self.asking = Some(asking);
        self
    }

    pub fn on_change(
        mut self,
        on_change: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> CoAuthor {
        self.on_change = Some(Rc::new(on_change));
        self
    }
}

fn sub(id: &ElementId, name: &'static str) -> ElementId {
    (id.clone(), name).into()
}

/// A sentence the locale places elements in, as one line.
fn sentence(line: El, parts: Vec<Part<El>>) -> El {
    parts.into_iter().fold(line, |line, part| match part {
        Part::Words(words) => line.text(words.to_string()),
        Part::Item(item) => line.child(item),
    })
}

impl RenderOnce for CoAuthor {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.co_author;
        let (id, on) = (self.id, self.on);
        // Turned off while this shows: the ask, until it is turned on again, left off, or opened afresh.
        let turned_off = window.use_keyed_state((id.clone(), "turned-off"), cx, |_, _| false);
        let was = window.use_keyed_state((id.clone(), "was"), cx, |_, _| on);
        if *was.read(cx) != on {
            was.update(cx, |was, _| *was = on);
            turned_off.update(cx, |turned_off, _| *turned_off = !on);
        }
        let asking = !on && self.asking.unwrap_or(*turned_off.read(cx));

        // Set by the ask's own presses, which take it away with the focus on them.
        let land = window
            .use_keyed_state(sub(&id, "land"), cx, |_, _| Rc::new(Cell::new(false)))
            .read(cx)
            .clone();
        let ask = asking.then(|| {
            let again = {
                let on_change = self.on_change.clone();
                let mut again = Button::new(sub(&id, "again"), t.again).variant(ButtonVariant::Ink);
                if let Some(on_change) = on_change {
                    let land = land.clone();
                    again = again.on_click(move |_, window, cx| {
                        land.set(true);
                        on_change(true, window, cx)
                    });
                }
                again
            };
            let actions =
                el(&STYLES, "askActions")
                    .element(again)
                    .when(self.asking.is_none(), |actions| {
                        let turned_off = turned_off.clone();
                        let land = land.clone();
                        actions.element(LinkButton::new(sub(&id, "leave"), t.leave).on_click(
                            move |_, _, cx| {
                                land.set(true);
                                turned_off.update(cx, |turned_off, cx| {
                                    *turned_off = false;
                                    cx.notify();
                                })
                            },
                        ))
                    });
            el(&STYLES, "ask")
                .tag("section")
                .on(div()
                    .id(sub(&id, "ask"))
                    .role(Role::Region)
                    .aria_label(t.ask))
                .observed()
                .element(light(cx))
                .child(
                    el(&STYLES, "askWords")
                        .child(el(&STYLES, "big").tag("p").text(t.ask))
                        .child(el(&STYLES, "why").tag("p").text(t.why))
                        .child(actions),
                )
                .child(
                    el(&STYLES, "askMark")
                        .tag("span")
                        .attr("aria-hidden", "true")
                        .element(HalftoneMark::new(sub(&id, "mark")).size(88.).rise(true)),
                )
        });

        let commit = &self.commit;
        let faces = el(&STYLES, "faces")
            .tag("span")
            .attr("aria-hidden", "true")
            .child(person_face(&self.author, 20.))
            .child(
                face(!on, 20., self.picture, true)
                    .class(&STYLES, "althar")
                    .on(div().id(sub(&id, "face")))
                    .finish(|face| face.part("face").into_any_element()),
            );
        let who = sentence(
            el(&STYLES, "who").tag("span"),
            t.committed(
                El::new().tag("b").text(self.author.clone()),
                on.then(|| El::new().tag("b").text(t.althar)),
                &commit.when,
            ),
        );
        let figure = el(&STYLES, "commit")
            .tag("figure")
            .when(!on, |figure| figure.class(&STYLES, "off"))
            .on(div()
                .id(sub(&id, "commit"))
                .role(Role::Figure)
                .aria_label(t.commit))
            .observed()
            .child(
                el(&STYLES, "message")
                    .child(
                        el(&STYLES, "subject")
                            .tag("span")
                            .text(commit.subject.clone()),
                    )
                    .when_some(commit.body.clone(), |message, body| {
                        message.child(el(&STYLES, "body").tag("span").text(body))
                    })
                    .child(
                        el(&STYLES, "trailer")
                            .tag("code")
                            .on(div().id(sub(&id, "trailer")))
                            // Named as the web's motion names it, by its class.
                            .finish(|trailer| trailer.part("trailer").into_any_element())
                            .text(self.trailer),
                    ),
            )
            .child(
                el(&STYLES, "foot")
                    .tag("figcaption")
                    .child(faces)
                    .child(who)
                    .child(el(&STYLES, "sha").tag("code").text(commit.sha.clone())),
            );

        // Back from the ask, which went with the focus: it lands on the line that says what goes out now
        // (`useRefocus`).
        let said = althar_kit::control::focus_handle(&sub(&id, "said"), window, cx);
        if !asking && land.replace(false) {
            window.focus(&said, cx);
        }

        let after = if on {
            let href = "https://github.com/AltharIDE/althar";
            let (root, pointer) = Pressable {
                on_click: Some(Rc::new(
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        althar_kit::links::open(href, cx)
                    },
                )),
                ..Pressable::new(
                    sub(&id, "althar"),
                    t.althar.into(),
                    forced::take(Kind::new("a")),
                )
            }
            .build(window, cx);
            let link = El::new()
                .tag("a")
                .attr("href", href)
                .attr("target", "_blank")
                .attr("rel", "noreferrer")
                .id(sub(&id, "althar"))
                .pointer(pointer)
                .on(root)
                .finish(|link| link.role(Role::Link).observe().into_any_element())
                .text(t.althar);
            let sub_line = sentence(el(&STYLES, "sub").tag("span"), t.opened_by(link));
            sentence(el(&STYLES, "after").tag("p"), t.opened(sub_line))
        } else {
            // Off, it is what goes out now: the focus lands here as the ask goes.
            el(&STYLES, "after")
                .tag("p")
                .on(div().id(sub(&id, "after")).track_focus(&said))
                .text(t.alone)
        };

        el(&STYLES, "coAuthor")
            .id(id.clone())
            .when(on, |co| {
                co.child(
                    el(&STYLES, "line")
                        .tag("p")
                        .on(div().id(sub(&id, "line")).track_focus(&said))
                        .text(t.line),
                )
            })
            .when_some(ask, |co, ask| co.child(ask))
            .child(figure)
            .child(after)
    }
}

/// Althar's face as a code host shows it beside a commit: round. `ghost`: not there, only its outline, dashed, where it
/// would be.
#[derive(IntoElement)]
pub struct CoAuthorFace {
    picture: Option<AnyElement>,
    size: f32,
    ghost: bool,
}

impl CoAuthorFace {
    pub fn new() -> CoAuthorFace {
        CoAuthorFace {
            picture: None,
            size: 20.,
            ghost: false,
        }
    }

    /// The AltharAi account's picture. The mark on ink, without it.
    pub fn picture(mut self, picture: impl IntoElement) -> CoAuthorFace {
        self.picture = Some(picture.into_any_element());
        self
    }

    /// How large, in px.
    pub fn size(mut self, size: f32) -> CoAuthorFace {
        self.size = size;
        self
    }

    pub fn ghost(mut self, ghost: bool) -> CoAuthorFace {
        self.ghost = ghost;
        self
    }
}

impl Default for CoAuthorFace {
    fn default() -> CoAuthorFace {
        CoAuthorFace::new()
    }
}

impl RenderOnce for CoAuthorFace {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        face(self.ghost, self.size, self.picture, false)
    }
}

/// `<CoAuthorFace>`: a round tile, Althar's mark on ink or its dashed outline. `beside` is where the commit has it, with
/// `.althar` on it too (the caller adds it).
fn face(ghost: bool, size: f32, picture: Option<AnyElement>, _beside: bool) -> El {
    let face = el(&STYLES, if ghost { "face ghost" } else { "face mark" })
        .tag("span")
        .attr("aria-hidden", "true")
        .style("width", format!("{size}px"))
        .style("height", format!("{size}px"));
    if ghost {
        return face;
    }
    match picture {
        Some(picture) => face.element(picture),
        None => face.element(Logo::new().size((size * 0.6).round())),
    }
}

/// The person's face, as the host draws one for an account with no picture of its own: an `<svg viewBox="0 0 6 6">` of
/// the name's cells, which the kit's CSS can't draw, so they are cells of the face's own size.
fn person_face(name: &str, size: f32) -> El {
    let cell = size / 6.;
    El::new()
        .tag("svg")
        .class(&STYLES, "face")
        .class(&STYLES, "person")
        .attr("aria-hidden", "true")
        .style("width", format!("{size}px"))
        .style("height", format!("{size}px"))
        .element(PersonCells {
            cells: identicon(name),
            cell,
            size,
        })
}

#[derive(IntoElement)]
struct PersonCells {
    cells: [[bool; 5]; 5],
    cell: f32,
    size: f32,
}

impl RenderOnce for PersonCells {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let ink = colour(cx.theme().tokens.t_3);
        let mut grid = div().relative().w(px(self.size)).h(px(self.size));
        for (y, row) in self.cells.iter().enumerate() {
            for (x, filled) in row.iter().enumerate() {
                if *filled {
                    grid = grid.child(
                        div()
                            .absolute()
                            .left(px((0.5 + x as f32) * self.cell))
                            .top(px((0.5 + y as f32) * self.cell))
                            .w(px(self.cell))
                            .h(px(self.cell))
                            .bg(ink),
                    );
                }
            }
        }
        grid
    }
}
