//! `thread/Canvas/CanvasPanel`: one of the project's canvases beside the conversation (ADR-104), on the workbench:
//! its title and the version shown; a step back and on through its versions; Comment, which writes a note on the
//! canvas, or on the words selected in a document, that waits in the composer with the person's next message, as a
//! comment on a page does; and the comments already sent on it. What is on it (a document, a diagram, a picture or a
//! page) is the host's to draw, as wide as the panel: it is given as children. A version the person reads stays
//! while a newer one is published: the bar says so, with Show. Its host adds what the artifact offers beside Comment
//! (`extra`: saving it to a repository, downloading it), a bar of its own under what is on it (`bar`), and a way back
//! to where it was opened from.
//!
//! Drawn from `Canvas.module.css`.
//!
//! **The canvas's page.** A page canvas (`html`) and a canvas of boards are drawn by a web view of their own, which
//! belongs to the web-content session (CEF, the `althar-web-view` crate): [`CanvasPagePlace`] is only the place the
//! host lays that view over, the `.page` box with its size and its ground and nothing inside. A still of the canvas,
//! shown while its view is aside, and what the host draws over it are given to it.
//!
//! Not as the web's:
//! - `actionsIn` is a DOM element the web portals its versions and actions into. Here the host asks for them:
//!   [`CanvasPanel::in_room`] gives the row's end and the panel apart, for the host to put each in its place. Drawn
//!   as it is with `in_room` set (the web's `actionsIn={null}`, while the row is laid out), it has no head and no
//!   actions;
//! - the chip floats over what is on the canvas by being drawn after it, as `z-index` isn't drawn; over a file with a
//!   bar of its own (`apart`) it is a row above, first, as on the web;
//! - a picture ([`CanvasPicture`]) is the host's element in the `<img>`'s place, since what reads a picture's bytes is
//!   the host's.

use std::{rc::Rc, sync::Arc};

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{Icon, IconName},
    primitives::{
        ActionButton, IconButton, IconButtonSize, LinkButton, NoteForm, NoteFormText, Pressable,
        Problem, Reveal, Revealed, SidePanel, SidePanelTitle, Skeleton, Tipped as _, Width,
    },
};
use althar_words::{types::CanvasPanelText, words};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement, RenderOnce,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::canvas_chip::CanvasChip;

static STYLES: Module = Module::new("thread/Canvas/Canvas.module.css");

/// A comment the person sent on the canvas, as its list under the canvas shows it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CanvasPanelComment {
    pub id: SharedString,
    pub version: u32,
    pub body: SharedString,
    /// Where it points, in words: “Whole canvas”, the words it is on.
    pub place: SharedString,
    pub answered: bool,
    /// What the agent that answered it said, where it said something.
    pub answer: Option<SharedString>,
    /// Its pin's number, where it is pinned to a part of a board.
    pub n: Option<u32>,
}

/// Beside a conversation, never in its header: no head of its own, and what it is floats on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CanvasPanelChip {
    /// The canvas's own view draws the chip, among its other controls: the panel draws none.
    pub drawn_by_view: bool,
    /// Over a file with a bar of its own: a row above it, so it covers none of it.
    pub apart: bool,
}

/// What a story's JSON gives a panel, beside its handlers and what the host draws.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CanvasPanelProps {
    pub name: SharedString,
    pub title: SharedString,
    /// The version shown, and the latest there is.
    pub version: u32,
    pub latest: u32,
    /// A newer version came while this one shows: the bar says so, with Show. None where the one shown follows the
    /// latest, or is it.
    pub newer: Option<u32>,
    /// Asks for a comment on it from outside the panel (a chip its own view draws): each new count opens the comment.
    pub comment_asked: u32,
    /// The words selected in the canvas, which a comment would be on.
    pub selected: Option<SharedString>,
    /// Comments already sent on the canvas, any version.
    pub comments: Vec<CanvasPanelComment>,
    /// Where its head is someone else's, as in an artifact's room, whose one top row is the artifact's: the panel
    /// draws no head of its own (`actionsIn`, there in a story's JSON, null or not).
    #[serde(rename = "actionsIn", deserialize_with = "there")]
    pub in_room: bool,
    pub chip: Option<CanvasPanelChip>,
    /// What is on it runs edge to edge (a page, a picture); otherwise it scrolls at reading width.
    pub fill: bool,
    pub loading: bool,
    pub error: Option<SharedString>,
}

impl Default for CanvasPanelProps {
    fn default() -> CanvasPanelProps {
        CanvasPanelProps {
            name: SharedString::default(),
            title: SharedString::default(),
            version: 1,
            latest: 1,
            newer: None,
            comment_asked: 0,
            selected: None,
            comments: Vec::new(),
            in_room: false,
            chip: None,
            fill: false,
            loading: false,
            error: None,
        }
    }
}

/// A field that is there, null or not.
fn there<'de, D: serde::Deserializer<'de>>(de: D) -> Result<bool, D::Error> {
    serde::de::IgnoredAny::deserialize(de).map(|_| true)
}

impl CanvasPanelProps {
    /// There is an older version than the one shown, and a later one.
    fn older(&self) -> bool {
        self.version > 1
    }

    fn later(&self) -> bool {
        self.version < self.latest
    }

    /// What is on it runs edge to edge: what stands in for it, still being read or unreadable, sits at reading width
    /// even where it would fill.
    fn fills(&self) -> bool {
        self.fill && !self.loading && self.error.is_none()
    }

    /// The version Show goes to: the newer one that came, else the latest.
    fn shown_next(&self) -> u32 {
        self.newer.unwrap_or(self.latest)
    }
}

/// What a comment's line of facts says: where it points, the version it is on, and that it was answered.
fn comment_facts(comment: &CanvasPanelComment, t: &CanvasPanelText) -> String {
    let mut facts = format!(
        "{} · {}",
        comment.place,
        t.on_version(f64::from(comment.version))
    );
    if comment.answered {
        facts.push_str(" · ");
        facts.push_str(t.answered);
    }
    facts
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;
type OnVersion = Rc<dyn Fn(u32, &mut Window, &mut App)>;
type OnComment = Rc<dyn Fn(SharedString, Option<SharedString>, &mut Window, &mut App)>;
type OnPick = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// What the panel keeps between frames.
struct Kept {
    /// A comment is being written.
    writing: bool,
    /// What the comment is on, as Comment was pressed.
    aimed: Option<SharedString>,
    /// The last `comment_asked` seen.
    asked_seen: u32,
    /// How many times the comment has opened: each opening has a fresh field.
    opened: usize,
    /// The last time a comment was asked to be brought into view, and what scrolls the foot there.
    brought: u32,
    reveal: Reveal,
}

/// In an artifact's room: the panel's versions and actions, for the end of the room's one row, and the panel under
/// it, which is only what is on the canvas, edge to edge.
pub struct CanvasRoom {
    pub actions: AnyElement,
    pub panel: AnyElement,
}

/// One part of what the panel holds: an element of its own tree, or one the host gave.
#[allow(
    clippy::large_enum_variant,
    reason = "a piece lives for one frame, as it is laid out"
)]
enum Piece {
    El(El),
    Any(AnyElement),
}

/// A canvas beside the conversation: `CanvasPanel::new("canvas", props, on_close).child(what_is_on_it)`.
#[derive(IntoElement)]
pub struct CanvasPanel {
    id: ElementId,
    props: CanvasPanelProps,
    on_close: Then,
    on_version: Option<OnVersion>,
    on_comment: Option<OnComment>,
    on_reload: Option<Then>,
    on_back: Option<Then>,
    on_comment_pick: Option<OnPick>,
    on_chip_open: Option<Then>,
    extra: Vec<AnyElement>,
    bar: Option<AnyElement>,
    children: Vec<AnyElement>,
    brought: Option<(SharedString, u32)>,
    text: CanvasPanelText,
}

impl CanvasPanel {
    pub fn new(
        id: impl Into<ElementId>,
        props: CanvasPanelProps,
        on_close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> CanvasPanel {
        CanvasPanel {
            id: id.into(),
            props,
            on_close: Rc::new(on_close),
            on_version: None,
            on_comment: None,
            on_reload: None,
            on_back: None,
            on_comment_pick: None,
            on_chip_open: None,
            extra: Vec::new(),
            bar: None,
            children: Vec::new(),
            brought: None,
            text: words().kit.thread.canvas_panel,
        }
    }

    /// Shows another version; without it, the versions don't step.
    pub fn on_version(mut self, on: impl Fn(u32, &mut Window, &mut App) + 'static) -> CanvasPanel {
        self.on_version = Some(Rc::new(on));
        self
    }

    /// Writes a comment on the version shown: on the words selected in it as Comment was pressed, else on the whole
    /// canvas. The words are kept as it opens, so typing the comment, which moves the selection, doesn't change what
    /// it is on.
    pub fn on_comment(
        mut self,
        on: impl Fn(SharedString, Option<SharedString>, &mut Window, &mut App) + 'static,
    ) -> CanvasPanel {
        self.on_comment = Some(Rc::new(on));
        self
    }

    /// Loads the page again, for a page canvas.
    pub fn on_reload(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CanvasPanel {
        self.on_reload = Some(Rc::new(on));
        self
    }

    /// Back to where it was opened from, such as every artifact of the project.
    pub fn on_back(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CanvasPanel {
        self.on_back = Some(Rc::new(on));
        self
    }

    /// A comment in the list pressed: its pin shows on its part.
    pub fn on_comment_pick(
        mut self,
        on: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> CanvasPanel {
        self.on_comment_pick = Some(Rc::new(on));
        self
    }

    /// Brings the comment `id` into view in the list under the canvas, as its pin pressed on the canvas does, once for
    /// each new `asked`.
    pub fn bring_into_view(mut self, id: impl Into<SharedString>, asked: u32) -> CanvasPanel {
        self.brought = Some((id.into(), asked));
        self
    }

    /// Beside a conversation: the chip's name opens the artifact itself (`chip.onOpen`).
    pub fn on_chip_open(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CanvasPanel {
        self.on_chip_open = Some(Rc::new(on));
        self
    }

    /// What else the artifact offers, before Comment: saving it to a repository, downloading it.
    pub fn extra(mut self, extra: impl IntoElement) -> CanvasPanel {
        self.extra.push(extra.into_any_element());
        self
    }

    /// A bar of its own under what is on it: a canvas of boards' pages, view, tools and zoom.
    pub fn bar(mut self, bar: impl IntoElement) -> CanvasPanel {
        self.bar = Some(bar.into_any_element());
        self
    }

    /// In a room whose top row is the artifact's: the panel's versions and actions for that row's end, and the panel
    /// with no head of its own.
    pub fn in_room(mut self, window: &mut Window, cx: &mut App) -> CanvasRoom {
        self.props.in_room = true;
        let id = self.id.clone();
        let title = self.props.title.clone();
        let made = self.make(window, cx);
        let actions = made
            .actions
            .into_iter()
            .fold(el(&STYLES, "inRow").tag("span"), El::element);
        CanvasRoom {
            actions: actions.into_any_element(),
            panel: bare(id, title, None, made.content).into_any_element(),
        }
    }

    /// Its versions and actions, and what it holds under its head, with what it keeps between frames.
    fn make(self, window: &mut Window, cx: &mut App) -> Made {
        let CanvasPanel {
            id,
            props,
            on_close,
            on_version,
            on_comment,
            on_reload,
            on_back,
            on_comment_pick,
            on_chip_open,
            extra,
            bar,
            children,
            brought,
            text: t,
        } = self;
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(id.clone()), what.to_owned().into());
        let kept = window.use_keyed_state(child("kept"), cx, {
            let asked = props.comment_asked;
            move |_, _| Kept {
                writing: false,
                aimed: None,
                asked_seen: asked,
                opened: 0,
                brought: 0,
                reveal: Reveal::default(),
            }
        });
        // Asked from outside (a chip the canvas's own view draws): the comment opens, as Comment opens it.
        if kept.read(cx).asked_seen != props.comment_asked {
            let (asked, selected) = (props.comment_asked, props.selected.clone());
            kept.update(cx, |kept, _| {
                kept.asked_seen = asked;
                kept.aimed = selected;
                if !kept.writing {
                    kept.opened += 1;
                }
                kept.writing = true;
            });
        }
        if let Some((_, asked)) = &brought
            && kept.read(cx).brought != *asked
        {
            let asked = *asked;
            kept.update(cx, |kept, _| {
                kept.brought = asked;
                kept.reveal.ask();
            });
        }
        let reveal = kept.read(cx).reveal.clone();
        let (writing, aimed, opened) = {
            let kept = kept.read(cx);
            (kept.writing, kept.aimed.clone(), kept.opened)
        };
        let comments_here = on_comment.is_some() && props.error.is_none();
        let toggle: Then = {
            let (kept, selected) = (kept.clone(), props.selected.clone());
            Rc::new(move |window, cx| {
                kept.update(cx, |kept, _| {
                    kept.aimed = selected.clone();
                    kept.writing = !kept.writing;
                    if kept.writing {
                        kept.opened += 1;
                    }
                });
                window.refresh();
            })
        };
        let put_away: Then = {
            let kept = kept.clone();
            Rc::new(move |window, cx| {
                kept.update(cx, |kept, _| kept.writing = false);
                window.refresh();
            })
        };
        let (version, latest) = (props.version, props.latest);

        // Its versions step only in its own room: beside a conversation, the artifact itself is a press away.
        let mut actions: Vec<AnyElement> = Vec::new();
        if let (Some(on), true, true) = (&on_version, latest > 1, props.in_room) {
            let (back, on_from_here) = (on.clone(), on.clone());
            actions.push(
                el(&STYLES, "versions")
                    .tag("span")
                    .element(
                        IconButton::new(child("older"), IconName::ChevronL, t.older)
                            .kbd("[")
                            .size(IconButtonSize::Small)
                            .disabled(!props.older())
                            .on_click(move |_, window, cx| {
                                back(version.saturating_sub(1), window, cx)
                            })
                            .tipped(child("older-tip"), window, cx),
                    )
                    .child(
                        el(&STYLES, "versionWord")
                            .tag("span")
                            .text(t.version(f64::from(version), f64::from(latest))),
                    )
                    .element(
                        IconButton::new(child("newer"), IconName::Chevron, t.newer)
                            .kbd("]")
                            .size(IconButtonSize::Small)
                            .disabled(!props.later())
                            .on_click(move |_, window, cx| on_from_here(version + 1, window, cx))
                            .tipped(child("newer-tip"), window, cx),
                    )
                    .into_any_element(),
            );
        }
        if let Some(reload) = on_reload {
            actions.push(
                IconButton::new(child("reload"), IconName::Reload, t.reload)
                    .size(IconButtonSize::Small)
                    .on_click(move |_, window, cx| reload(window, cx))
                    .tipped(child("reload-tip"), window, cx)
                    .into_any_element(),
            );
        }
        actions.extend(extra);
        if comments_here {
            let toggle = toggle.clone();
            actions.push(
                ActionButton::new(child("comment"), t.comment)
                    .icon(IconName::Comment)
                    .pressed(writing)
                    .on_click(move |_, window, cx| toggle(window, cx))
                    .into_any_element(),
            );
        }

        let mut content: Vec<Piece> = Vec::new();
        // Only what the person can act on: a newer version than the one shown.
        if let (Some(on), true) = (&on_version, props.later()) {
            let (on, next) = (on.clone(), props.shown_next());
            let (said, show) = match props.newer {
                Some(newer) => (t.newer_out(f64::from(newer)), t.show),
                None => (t.not_latest.to_owned(), t.latest),
            };
            content.push(Piece::El(
                el(&STYLES, "facts").child(
                    el(&STYLES, "behind").tag("span").text(said).element(
                        LinkButton::new(child("show"), show)
                            .on_click(move |_, window, cx| on(next, window, cx)),
                    ),
                ),
            ));
        }
        let mut body = el(
            &STYLES,
            if props.fills() {
                "body fill"
            } else {
                "body reading"
            },
        )
        .attr("data-canvas-body", "")
        .id(child("body"));
        if props.loading {
            let bar = |at: &str, width: f32| Skeleton::new(child(at)).width(Width::Share(width));
            body = body.child(
                el(&STYLES, "loading")
                    .attr("aria-busy", "true")
                    .element(bar("reading-0", 0.54).height(14.))
                    .element(bar("reading-1", 0.96))
                    .element(bar("reading-2", 0.81)),
            );
        } else if let Some(error) = &props.error {
            body = body.element(
                Problem::new(
                    child("problem"),
                    SharedString::from(format!("{} {error}", t.failed)),
                )
                .banner(true),
            );
        } else {
            body = children.into_iter().fold(body, El::element);
        }
        content.push(Piece::El(body));
        if let Some(bar) = bar {
            content.push(Piece::Any(bar));
        }
        if writing || !props.comments.is_empty() {
            let mut foot = el(&STYLES, "foot").on(div()
                .id(child("foot"))
                .overflow_y_scroll()
                .track_scroll(reveal.scroll()));
            if let (true, Some(on), true) = (writing, &on_comment, comments_here) {
                let (on, aimed_at, put_away_sent) = (on.clone(), aimed.clone(), put_away.clone());
                let cancel = put_away.clone();
                foot = foot.element(
                    NoteForm::new(
                        child(&format!("write-{opened}")),
                        move |body, window, cx| {
                            on(body, aimed_at.clone(), window, cx);
                            put_away_sent(window, cx);
                        },
                        move |window, cx| cancel(window, cx),
                    )
                    .text(NoteFormText {
                        placeholder: Some(
                            match &aimed {
                                None => t.comment_on(f64::from(version)),
                                Some(aimed) => t.comment_on_words(aimed),
                            }
                            .into(),
                        ),
                        submit: Some(t.add.into()),
                        ..NoteFormText::default()
                    })
                    .w_full(),
                );
            }
            if !props.comments.is_empty() {
                let mut list = el(&STYLES, "comments")
                    .tag("ol")
                    .on(div()
                        .id(child("comments"))
                        .role(Role::List)
                        .aria_label(t.sent(props.comments.len() as f64)))
                    .observed();
                for comment in &props.comments {
                    let item_id = child(&format!("comment-{}", comment.id));
                    let mut item = el(&STYLES, "comment")
                        .tag("li")
                        .attr("data-comment", comment.id.clone())
                        .when(comment.answered, |item| item.class(&STYLES, "answered"))
                        .when(comment.n.is_some(), |item| item.class(&STYLES, "pinned"))
                        .on(div().id(item_id.clone()).role(Role::ListItem))
                        .observed();
                    if let Some(n) = comment.n {
                        let name = t.pin(f64::from(n));
                        item = item.child(match &on_comment_pick {
                            None => el(&STYLES, "pinMark")
                                .tag("span")
                                .attr("aria-label", name)
                                .text(n.to_string()),
                            Some(pick) => {
                                let press = ElementId::NamedChild(Arc::new(item_id), "pin".into());
                                let (pick, picked) = (pick.clone(), comment.id.clone());
                                let (host, pointer) = Pressable {
                                    on_click: Some(Rc::new(move |_, window, cx| {
                                        pick(&picked, window, cx)
                                    })),
                                    ..Pressable::new(
                                        press.clone(),
                                        name.into(),
                                        forced::take(Kind::new("button").attr("class", "pinMark")),
                                    )
                                }
                                .build(window, cx);
                                el(&STYLES, "pinMark")
                                    .tag("button")
                                    .id(press)
                                    .pointer(pointer)
                                    .on(host)
                                    .observed()
                                    .text(n.to_string())
                            }
                        });
                    }
                    item = item
                        .child(
                            el(&STYLES, "commentBody")
                                .tag("span")
                                .text(comment.body.clone()),
                        )
                        .child(
                            el(&STYLES, "commentFacts")
                                .tag("span")
                                .text(comment_facts(comment, &t)),
                        );
                    if let (true, Some(answer)) = (
                        comment.answered,
                        comment.answer.clone().filter(|answer| !answer.is_empty()),
                    ) {
                        item = item.child(el(&STYLES, "answer").tag("span").text(answer));
                    }
                    // Over all of it, taking no room: where it lies is where the foot scrolls to.
                    if brought.as_ref().is_some_and(|(id, _)| *id == comment.id) {
                        item =
                            item.element(Revealed::new(div().absolute().inset_0(), true, &reveal));
                    }
                    list = list.child(item);
                }
                foot = foot.child(list);
            }
            content.push(Piece::El(foot));
        }

        // Beside a conversation: what it is, floating on it, unless the canvas's own view draws it.
        let chip = props.chip.filter(|chip| !chip.drawn_by_view).map(|chip| {
            let close = on_close.clone();
            let mut made =
                CanvasChip::new(child("chip"), props.title.clone(), move |window, cx| {
                    close(window, cx)
                })
                .close_text(words().kit.primitives.side_panel.close);
            if chip.apart {
                made = made.class(&STYLES, "chipApart");
            }
            if let Some(open) = on_chip_open.clone() {
                made = made.on_open(move |window, cx| open(window, cx));
            }
            if comments_here {
                let toggle = toggle.clone();
                made = made.comment(writing, move |window, cx| toggle(window, cx));
            }
            (chip.apart, made.into_any_element())
        });

        Made {
            id,
            title: props.title,
            name: props.name,
            mode: match (props.chip, props.in_room) {
                (Some(_), _) => Mode::Chip(chip),
                (None, true) => Mode::Room,
                (None, false) => Mode::Panel,
            },
            actions,
            content,
            on_close,
            on_back,
        }
    }
}

/// How the panel is headed.
enum Mode {
    /// Its own head, in the side panel.
    Panel,
    /// Beside a conversation: no head, and its chip, with whether it is a row apart.
    Chip(Option<(bool, AnyElement)>),
    /// In a room whose top row is the artifact's: no head of its own.
    Room,
}

struct Made {
    id: ElementId,
    title: SharedString,
    name: SharedString,
    mode: Mode,
    actions: Vec<AnyElement>,
    content: Vec<Piece>,
    on_close: Then,
    on_back: Option<Then>,
}

/// The panel with no head of its own: only what is on it, edge to edge, and its chip where it has one.
fn bare(
    id: ElementId,
    title: SharedString,
    chip: Option<(bool, AnyElement)>,
    content: Vec<Piece>,
) -> El {
    let mut panel = el(&STYLES, "panel bare")
        .tag("aside")
        .on(div().id(id).role(Role::Complementary).aria_label(title))
        .observed();
    let (apart, floating) = match chip {
        Some((true, chip)) => (Some(chip), None),
        Some((false, chip)) => (None, Some(chip)),
        None => (None, None),
    };
    if let Some(chip) = apart {
        panel = panel.element(chip);
    }
    for piece in content {
        panel = match piece {
            Piece::El(piece) => panel.child(piece),
            Piece::Any(piece) => panel.element(piece),
        };
    }
    // after what it floats on, so it is painted over it
    if let Some(chip) = floating {
        panel = panel.element(chip);
    }
    panel
}

impl ParentElement for CanvasPanel {
    /// What is on it: the host draws it, as wide as the panel.
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for CanvasPanel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let made = self.make(window, cx);
        let child =
            |what: &str| ElementId::NamedChild(Arc::new(made.id.clone()), what.to_owned().into());
        match made.mode {
            Mode::Chip(chip) => bare(made.id, made.title, chip, made.content).into_any_element(),
            // The room's row isn't laid out yet: its versions and actions wait for it.
            Mode::Room => bare(made.id, made.title, None, made.content).into_any_element(),
            Mode::Panel => {
                let close = made.on_close;
                let mut panel =
                    SidePanel::new(made.id.clone(), made.title.clone(), move |window, cx| {
                        close(window, cx)
                    })
                    .head(
                        el(&STYLES, "panelTile")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .child(
                                El::new()
                                    .tag("svg")
                                    .styling(Icon::new(IconName::Canvas).size(14.)),
                            ),
                    )
                    .head(
                        el(&STYLES, "panelHead")
                            .tag("span")
                            .element(SidePanelTitle::new(child("title"), made.title))
                            .child(el(&STYLES, "panelName").tag("span").text(made.name)),
                    )
                    .actions(made.actions);
                if let Some(back) = made.on_back {
                    panel = panel.on_back(move |window, cx| back(window, cx));
                }
                for piece in made.content {
                    panel = match piece {
                        Piece::El(piece) => panel.child(piece),
                        Piece::Any(piece) => panel.child(piece),
                    };
                }
                panel.into_any_element()
            }
        }
    }
}

/// A picture on a canvas, an SVG's or a picture's: at its own size, or the panel's where that is smaller, on the
/// page's ground. `image` stands where the web's `<img>` does.
#[derive(IntoElement)]
pub struct CanvasPicture {
    image: AnyElement,
}

impl CanvasPicture {
    pub fn new(image: impl IntoElement) -> CanvasPicture {
        CanvasPicture {
            image: image.into_any_element(),
        }
    }
}

impl RenderOnce for CanvasPicture {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        el(&STYLES, "picture").child(El::new().tag("img").element(self.image))
    }
}

/// Where a page canvas is drawn: the place the host lays the canvas's own view over, as wide and tall as the panel.
/// The view is the web-content session's (CEF): here it is the place alone, on its ground.
#[derive(IntoElement)]
pub struct CanvasPagePlace {
    id: ElementId,
    canvas: SharedString,
    still: Option<AnyElement>,
    children: Vec<AnyElement>,
}

impl CanvasPagePlace {
    /// `canvas` is the canvas's id, which the host finds its place by (`data-canvas-page`).
    pub fn new(id: impl Into<ElementId>, canvas: impl Into<SharedString>) -> CanvasPagePlace {
        CanvasPagePlace {
            id: id.into(),
            canvas: canvas.into(),
            still: None,
            children: Vec::new(),
        }
    }

    /// A picture of the canvas, drawn in its place while its view is aside for something over it.
    pub fn still(mut self, still: impl IntoElement) -> CanvasPagePlace {
        self.still = Some(still.into_any_element());
        self
    }
}

impl ParentElement for CanvasPagePlace {
    /// What the host draws over it, such as a comment being written on a part of it.
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for CanvasPagePlace {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let mut page = el(&STYLES, "page")
            .attr("data-canvas-page", self.canvas)
            .id(self.id);
        if let Some(still) = self.still {
            page = page.child(el(&STYLES, "pageStill").tag("img").element(still));
        }
        self.children.into_iter().fold(page, El::element)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(json: &str) -> CanvasPanelProps {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn its_versions_step_back_from_the_second_and_on_before_the_latest() {
        let first = props(r#"{ "version": 1, "latest": 3 }"#);
        assert!(!first.older() && first.later());
        let last = props(r#"{ "version": 3, "latest": 3 }"#);
        assert!(last.older() && !last.later());
    }

    #[test]
    fn show_goes_to_the_newer_version_that_came_else_the_latest() {
        assert_eq!(
            props(r#"{ "version": 2, "latest": 4, "newer": 3 }"#).shown_next(),
            3
        );
        assert_eq!(props(r#"{ "version": 2, "latest": 4 }"#).shown_next(), 4);
        assert_eq!(
            props(r#"{ "version": 2, "latest": 4, "newer": null }"#).shown_next(),
            4
        );
    }

    #[test]
    fn what_stands_in_for_it_sits_at_reading_width_even_where_it_would_fill() {
        assert!(props(r#"{ "fill": true }"#).fills());
        assert!(!props(r#"{ "fill": true, "loading": true }"#).fills());
        assert!(!props(r#"{ "fill": true, "error": "Its files aren’t here." }"#).fills());
        assert!(!props(r#"{}"#).fills());
    }

    #[test]
    fn a_room_is_where_its_actions_go_elsewhere_laid_out_or_not() {
        assert!(props(r#"{ "actionsIn": null }"#).in_room);
        assert!(props(r#"{ "actionsIn": {} }"#).in_room);
        assert!(!props(r#"{}"#).in_room);
    }

    #[test]
    fn a_comments_facts_say_where_it_points_its_version_and_that_it_was_answered() {
        let t = words().kit.thread.canvas_panel;
        let comment: CanvasPanelComment = serde_json::from_str(
            r#"{ "id": "c1", "version": 2, "body": "The providers should stay visible.", "place": "Whole canvas",
                 "answered": true, "answer": "Unfolded in v3." }"#,
        )
        .unwrap();
        assert_eq!(
            comment_facts(&comment, &t),
            format!("Whole canvas · {} · {}", t.on_version(2.), t.answered)
        );
        let open = CanvasPanelComment {
            answered: false,
            ..comment
        };
        assert_eq!(
            comment_facts(&open, &t),
            format!("Whole canvas · {}", t.on_version(2.))
        );
    }

    #[test]
    fn its_props_read_from_a_storys_json() {
        let read = props(
            r#"{ "name": "gift-a-class", "title": "Gift a class", "version": 3, "latest": 3, "fill": true,
                 "newer": null, "selected": null, "commentAsked": 0, "loading": false,
                 "chip": { "drawnByView": true },
                 "comments": [{ "id": "c1", "version": 3, "body": "Say what happens.", "place": "button.go",
                                "answered": false, "n": 1 }] }"#,
        );
        assert_eq!(read.comments[0].n, Some(1));
        assert_eq!(
            read.chip,
            Some(CanvasPanelChip {
                drawn_by_view: true,
                apart: false
            })
        );
        assert!(read.fill && !read.in_room);
    }
}

#[cfg(test)]
mod window_tests {
    use gpui_kit::{IntoElement as _, ParentElement as _, Role, Styled as _, div, px};

    use super::{CanvasPanel, CanvasPanelProps};
    use crate::harness::{app, frame, open, with_role};

    #[test]
    fn a_comment_asked_for_is_scrolled_into_view_in_the_list_under_the_canvas() {
        let comments: Vec<String> = (1..=20)
            .map(|n| {
                format!(
                    r#"{{ "id": "c{n}", "version": 1, "body": "Say what happens.", "place": "button.go",
                         "answered": false, "n": {n} }}"#
                )
            })
            .collect();
        let props: CanvasPanelProps = serde_json::from_str(&format!(
            r#"{{ "title": "Sign-in flow", "version": 1, "latest": 1, "chip": {{}}, "comments": [{}] }}"#,
            comments.join(",")
        ))
        .unwrap();
        let asked = std::rc::Rc::new(std::cell::Cell::new(0));
        let mut app = app();
        let cx = open(&mut app, {
            let asked = asked.clone();
            move |_, _| {
                let mut panel = CanvasPanel::new("canvas", props.clone(), |_, _| {});
                if asked.get() > 0 {
                    panel = panel.bring_into_view("c20", asked.get());
                }
                div()
                    .w(px(420.))
                    .h(px(500.))
                    .flex()
                    .flex_col()
                    .child(panel)
                    .into_any_element()
            }
        });
        let shows = |cx: &mut gpui_kit::VisualTestContext| {
            let items = with_role(Role::ListItem, cx);
            items.last().expect("the comments are listed").visible
        };
        assert!(!shows(cx), "the last is under the foot's end");
        asked.set(1);
        frame(cx);
        frame(cx);
        assert!(shows(cx));
    }
}
