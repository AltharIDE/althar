//! `board/BoardCard/Chips`: what a board card holds under its title: at most one card in the card (a pull request, a
//! branch, the files or pictures a task handed back) and one fact under it. Words and marks only: they sit inside the
//! card's one button, and nothing in them is pressed. The accept card draws its pull requests with the same chips.
//!
//! Each part is its element tree on `Chips.module.css`, so its look is the module's own.
//!
//! **`FactLine`** says its facts as one line and, where they don't fit, as a list. The web measures in a layout
//! effect (`scrollWidth` against `clientWidth`, on a `ResizeObserver`) and sets state in the same frame, before it is
//! painted. GPUI has no layout effect, so it measures in a keyed state, from `canvas` passes that read the boxes as
//! they are laid out: each fact's right edge, and the line's own box last. A line that overflows (a fact's edge past
//! its box by more than a pixel) records the width its facts need and stacks from the **next frame**, and a stacked
//! line goes back to one line from the frame after the room is as wide as that need. The room is the line's own
//! width while it is stacked, which is the whole of its parent's, as its `flex-basis: 100%` makes it where the parent
//! is a wrapping row (the board's foot is). So a window's first frame shows the line before it is measured, and a
//! change in the number of facts starts again from one line.
//!
//! The web's `title` on a branch's name (the whole of it on hover) has no counterpart in GPUI, and a picture's
//! `loading="lazy"` is the picture's own business here: it is drawn from its document where it is shown.

use std::{cell::Cell, rc::Rc};

use althar_kit::{
    ActiveTheme,
    aria::{Aria, AriaExt as _, Live},
    css::{El, Module, el},
    foundations::{BrandMark, CodeHost, Icon, IconName},
    observe::Observe as _,
    primitives::{Delta, LiveDot, Path, VisuallyHidden},
    theme::colour,
};
use althar_words::words;
use gpui_kit::StyledImage as _;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled, Window, canvas, div,
    prelude::FluentBuilder as _,
};
use serde::Deserialize;

static STYLES: Module = Module::new("board/BoardCard/Chips.module.css");

/// A glyph's size in a chip, as `<Icon size={12}>` says it.
const GLYPH: f32 = 12.;
/// A glyph's size in a fact.
const SMALL: f32 = 11.;

/// An svg element carrying `component`, as `.chip svg` reads it.
fn svg(component: impl Styled + IntoElement + 'static) -> El {
    El::new().tag("svg").styling(component)
}

/// A size's own sides: only the ones that are known, so a host that doesn't count shows none, rather than +0 −0.
fn sized(add: Option<u32>, del: Option<u32>) -> El {
    let delta = [add, del].into_iter().any(|side| side.is_some()).then(|| {
        let mut delta = Delta::new();
        if let Some(add) = add {
            delta = delta.added(add);
        }
        if let Some(del) = del {
            delta = delta.removed(del);
        }
        delta
    });
    let slot = el(&STYLES, "delta");
    match delta {
        Some(delta) => slot.element(delta),
        None => slot,
    }
}

fn counted(add: Option<u32>, del: Option<u32>) -> bool {
    add.is_some() || del.is_some()
}

/// What a story's JSON gives a pull request chip.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PullChipProps {
    /// Where it lives: its mark shows first.
    pub host: Option<CodeHost>,
    /// The repository, without its owner: kestrel-api. Someone else's pull request names whose it is instead.
    pub repo: Option<SharedString>,
    pub number: u32,
    /// Its lines added and deleted, where the host counts them.
    pub add: Option<u32>,
    pub del: Option<u32>,
    /// Whose it is, for someone else's pull request: its number then shows whole, and the name gives way first.
    pub by: Option<SharedString>,
}

/// A pull request: its host's mark, its repository, its number and its size; someone else's says its number and whose
/// it is.
#[derive(IntoElement)]
pub struct PullChip {
    props: PullChipProps,
    number: Option<Rc<dyn Fn(f64) -> String>>,
    style: gpui_kit::StyleRefinement,
}

impl PullChip {
    pub fn new(props: PullChipProps) -> PullChip {
        PullChip {
            props,
            number: None,
            style: Default::default(),
        }
    }

    /// The window's own words for a number (`text.number`): GitLab's `!`, in place of `#`.
    pub fn number_words(mut self, number: impl Fn(f64) -> String + 'static) -> PullChip {
        self.number = Some(Rc::new(number));
        self
    }
}

impl Styled for PullChip {
    fn style(&mut self) -> &mut gpui_kit::StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for PullChip {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let props = self.props;
        let number = match self.number {
            Some(number) => number(props.number as f64),
            None => words().kit.board.pull_chip.number(props.number as f64),
        };
        let brand = props.host.and_then(|host| host.brand);
        let counts = counted(props.add, props.del);
        el(&STYLES, "chip")
            .refine(&self.style)
            .when_some(brand, |chip, brand| {
                chip.child(svg(BrandMark::new(brand).size(GLYPH)))
            })
            .map(|chip| match props.by {
                None => chip
                    .when_some(props.repo, |chip, repo| {
                        chip.child(el(&STYLES, "name").tag("span").text(repo))
                    })
                    .child(el(&STYLES, "number").tag("span").text(number)),
                Some(by) => chip
                    .child(el(&STYLES, "whole").tag("span").text(number))
                    .child(el(&STYLES, "by").tag("span").text(by)),
            })
            .when(counts, |chip| chip.child(sized(props.add, props.del)))
    }
}

/// What a story's JSON gives a branch chip.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BranchChipProps {
    pub name: SharedString,
    /// How big its change is, where it is known.
    pub add: Option<u32>,
    pub del: Option<u32>,
}

/// A branch with no pull request yet: its name, cut at the end where the card is narrow, and how big its change is.
#[derive(IntoElement)]
pub struct BranchChip {
    props: BranchChipProps,
    style: gpui_kit::StyleRefinement,
}

impl BranchChip {
    pub fn new(props: BranchChipProps) -> BranchChip {
        BranchChip {
            props,
            style: Default::default(),
        }
    }
}

impl Styled for BranchChip {
    fn style(&mut self) -> &mut gpui_kit::StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for BranchChip {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let props = self.props;
        el(&STYLES, "chip")
            .refine(&self.style)
            .child(svg(Icon::new(IconName::Branch).size(GLYPH)))
            .child(
                el(&STYLES, "name")
                    .tag("span")
                    .attr("title", props.name.clone())
                    .text(props.name),
            )
            .when(counted(props.add, props.del), |chip| {
                chip.child(sized(props.add, props.del))
            })
    }
}

/// A file a task handed back: where it is, and the lines it added where that is known.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HandedFile {
    pub path: SharedString,
    #[serde(default)]
    pub add: Option<u32>,
}

/// The files a task handed back, a row each: the file's name kept whole, its folder giving way first where the row is
/// narrow.
#[derive(IntoElement)]
pub struct FileChips {
    id: ElementId,
    files: Vec<HandedFile>,
    style: gpui_kit::StyleRefinement,
}

impl FileChips {
    pub fn new(id: impl Into<ElementId>, files: Vec<HandedFile>) -> FileChips {
        FileChips {
            id: id.into(),
            files,
            style: Default::default(),
        }
    }
}

impl Styled for FileChips {
    fn style(&mut self) -> &mut gpui_kit::StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for FileChips {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tokens = cx.theme().tokens;
        let rows: Vec<El> = self
            .files
            .into_iter()
            .map(|file| {
                let id = ElementId::from((self.id.clone(), file.path.clone()));
                el(&STYLES, "chip")
                    .tag("li")
                    .on(div().id(id.clone()).role(Role::ListItem))
                    .observed()
                    .child(svg(Icon::new(IconName::File).size(GLYPH)))
                    // `.folder` and `.file`'s inks, which `Path` takes by colour.
                    .child(
                        // `Path`'s own root is `min-width: 0; overflow: hidden`, as `Path.module.css` says.
                        el(&STYLES, "path")
                            .attr("title", file.path.clone())
                            .style("min-width", "0")
                            .style("overflow", "hidden")
                            .element(
                                Path::new((id, "path"), file.path)
                                    .dir_color(colour(tokens.t_3))
                                    .name_color(colour(tokens.t_1)),
                            ),
                    )
                    .when_some(file.add, |chip, add| chip.child(sized(Some(add), None)))
            })
            .collect();
        el(&STYLES, "list")
            .tag("ul")
            .on(div().id(self.id).role(Role::List))
            .observed()
            .refine(&self.style)
            .children(rows)
    }
}

/// A picture a task handed back: where it is drawn from, small, and what it is called.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Thumb {
    pub id: SharedString,
    pub src: SharedString,
    pub name: SharedString,
}

/// What a story's JSON gives the thumbs.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThumbsProps {
    pub pictures: Vec<Thumb>,
    /// How many more are still being made: each shows as its place.
    pub making: u32,
}

/// Pictures a task handed back, small, three to a row; one still being made shows as its place.
#[derive(IntoElement)]
pub struct Thumbs {
    id: ElementId,
    props: ThumbsProps,
    label: Option<SharedString>,
    making: Option<SharedString>,
    style: gpui_kit::StyleRefinement,
}

impl Thumbs {
    pub fn new(id: impl Into<ElementId>, props: ThumbsProps) -> Thumbs {
        Thumbs {
            id: id.into(),
            props,
            label: None,
            making: None,
            style: Default::default(),
        }
    }

    /// The window's own words for the list's name (`text.label`).
    pub fn label(mut self, label: impl Into<SharedString>) -> Thumbs {
        self.label = Some(label.into());
        self
    }

    /// The window's own words for a picture still being made (`text.making`).
    pub fn making_words(mut self, making: impl Into<SharedString>) -> Thumbs {
        self.making = Some(making.into());
        self
    }
}

impl Styled for Thumbs {
    fn style(&mut self) -> &mut gpui_kit::StyleRefinement {
        &mut self.style
    }
}

/// The document a `data:image/svg+xml` source holds, percent-decoded, drawn from its top-left corner to cover its box
/// (`object-fit: cover; object-position: top left`). Other sources draw nothing.
fn picture_of(src: &str) -> Option<SharedString> {
    let (head, body) = src.strip_prefix("data:")?.split_once(',')?;
    if !head.starts_with("image/svg+xml") || head.ends_with(";base64") {
        return None;
    }
    let mut bytes = Vec::with_capacity(body.len());
    let raw = body.as_bytes();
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
    let svg = String::from_utf8(bytes).ok()?;
    let open = svg.find("<svg")? + "<svg".len();
    Some(
        format!(
            r#"{} preserveAspectRatio="xMinYMin slice"{}"#,
            &svg[..open],
            &svg[open..]
        )
        .into(),
    )
}

impl RenderOnce for Thumbs {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let text = &words().kit.board.thumbs;
        let label = self.label.unwrap_or(text.label.into());
        let making_words = self.making.unwrap_or(text.making.into());
        let pictures: Vec<El> = self
            .props
            .pictures
            .into_iter()
            .map(|picture| {
                let id = ElementId::from((self.id.clone(), picture.id.clone()));
                el(&STYLES, "thumb")
                    .tag("li")
                    .on(div().id(id.clone()).role(Role::ListItem))
                    .observed()
                    .child(
                        El::new()
                            .tag("img")
                            .on(div()
                                .id((id, "img"))
                                .role(Role::Image)
                                .aria_label(picture.name.clone()))
                            .observed()
                            .when_some(picture_of(&picture.src), |img, svg| {
                                img.element(
                                    althar_kit::foundations::picture::Picture::new(svg)
                                        .covering(althar_kit::foundations::picture::Kept::TopLeft)
                                        .intrinsic(),
                                )
                            })
                            .when_some(
                                althar_kit::foundations::picture::addressed(&picture.src),
                                |img, shot| {
                                    img.element(
                                        shot.absolute()
                                            .size_full()
                                            .object_fit(gpui_kit::ObjectFit::Cover),
                                    )
                                },
                            ),
                    )
            })
            .collect();
        let making = (0..self.props.making).map(|at| {
            let id = ElementId::from((self.id.clone(), SharedString::from(format!("making-{at}"))));
            el(&STYLES, "thumb making")
                .tag("li")
                .on(div().id(id).role(Role::ListItem))
                .observed()
                .inline(VisuallyHidden::new(making_words.clone()))
        });
        el(&STYLES, "thumbs")
            .tag("ul")
            .on(div().id(self.id.clone()).role(Role::List).aria_label(label))
            .observed()
            .refine(&self.style)
            .children(pictures.into_iter().chain(making).collect::<Vec<_>>())
    }
}

/// How a fact stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FactTone {
    /// A plain fact.
    #[default]
    Quiet,
    /// Something went well, its glyph green.
    Ok,
    /// It needs a hand, but nothing is lost, as with a merge conflict.
    Warm,
    /// Something failed.
    Danger,
    /// Someone else is at it, such as checks still running, with a cobalt dot.
    Live,
}

impl FactTone {
    fn class(self) -> &'static str {
        match self {
            FactTone::Quiet => "fact quiet",
            FactTone::Ok => "fact ok",
            FactTone::Warm => "fact warm",
            FactTone::Danger => "fact danger",
            FactTone::Live => "fact live",
        }
    }
}

/// One fact at a card's foot, with a glyph where it helps: checks passed, a conflict, checks still running.
#[derive(IntoElement)]
pub struct Fact {
    id: ElementId,
    text: SharedString,
    icon: Option<IconName>,
    tone: FactTone,
    role: Option<Role>,
    style: gpui_kit::StyleRefinement,
}

impl Fact {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Fact {
        Fact {
            id: id.into(),
            text: text.into(),
            icon: None,
            tone: FactTone::Quiet,
            role: None,
            style: Default::default(),
        }
    }

    /// A glyph before it, where one helps: a check for checks that passed, a branch for a conflict. A live fact has
    /// its dot instead.
    pub fn icon(mut self, icon: IconName) -> Fact {
        self.icon = Some(icon);
        self
    }

    pub fn tone(mut self, tone: FactTone) -> Fact {
        self.tone = tone;
        self
    }

    /// Says what it is to a screen reader (`role="alert"`).
    pub fn role(mut self, role: Role) -> Fact {
        self.role = Some(role);
        self
    }
}

impl Styled for Fact {
    fn style(&mut self) -> &mut gpui_kit::StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Fact {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let glyph = el(&STYLES, "glyph")
            .tag("span")
            .map(|glyph| match (self.tone, self.icon) {
                (FactTone::Live, _) => glyph.element(LiveDot::new((self.id.clone(), "dot"))),
                (_, Some(icon)) => glyph.child(svg(Icon::new(icon).size(SMALL))),
                (_, None) => glyph,
            });
        el(&STYLES, self.tone.class())
            .tag("span")
            .when_some(self.role, |fact, role| {
                fact.on(div().id(self.id.clone()).role(role))
                    .finish(move |host| {
                        // An alert is assertive, as ARIA implies and the browser says.
                        let aria = Aria {
                            live: (role == Role::Alert).then_some(Live::Assertive),
                            ..Aria::default()
                        };
                        host.aria(aria).observe().into_any_element()
                    })
            })
            .refine(&self.style)
            .child(glyph)
            .text(self.text)
    }
}

/// What a fact line has measured of itself.
#[derive(Clone, Copy, Default)]
struct Measured {
    /// Whether its facts are a list.
    stacked: bool,
    /// The width its facts take on one line, as last measured, to know when they fit again.
    need: f32,
    /// How many facts it measured, to start again where they change.
    facts: usize,
}

/// Facts said as one line, a middot between them, the most pressing first: “2 commits not on the PR · harness
/// failed”, only the first with its glyph. Where they don't fit on one line they are a short list instead, one to a
/// line, each with its glyph in a column of its own and no middot, so no line starts with a stray one and the words
/// line up. How it measures is in the module's doc.
#[derive(IntoElement)]
pub struct FactLine {
    id: ElementId,
    facts: Vec<AnyElement>,
    stacked: Option<bool>,
    style: gpui_kit::StyleRefinement,
}

impl FactLine {
    pub fn new(id: impl Into<ElementId>, facts: impl IntoIterator<Item = AnyElement>) -> FactLine {
        FactLine {
            id: id.into(),
            facts: facts.into_iter().collect(),
            stacked: None,
            style: Default::default(),
        }
    }

    /// Forces the list (true) or the one line (false); left out, it is whichever the facts fit in, measured.
    pub fn stacked(mut self, stacked: bool) -> FactLine {
        self.stacked = Some(stacked);
        self
    }
}

impl Styled for FactLine {
    fn style(&mut self) -> &mut gpui_kit::StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for FactLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let count = self.facts.len();
        let state = window.use_keyed_state((self.id.clone(), "measured"), cx, |_, _| Measured {
            facts: count,
            ..Measured::default()
        });
        if state.read(cx).facts != count {
            state.update(cx, |measured, _| {
                *measured = Measured {
                    facts: count,
                    ..Measured::default()
                }
            });
        }
        let forced = self.stacked;
        let stacked = forced.unwrap_or(state.read(cx).stacked);
        let right = Rc::new(Cell::new(0_f32));
        let parts: Vec<El> = self
            .facts
            .into_iter()
            .enumerate()
            .map(|(at, fact)| {
                let right = right.clone();
                el(&STYLES, "factLinePart")
                    .tag("span")
                    .when(stacked, |part| {
                        part.on(div()
                            .id((self.id.clone(), SharedString::from(format!("fact-{at}"))))
                            .role(Role::ListItem))
                            .observed()
                    })
                    .when(at > 0 && !stacked, |part| {
                        part.child(el(&STYLES, "dot").tag("span").text("·"))
                    })
                    .element(fact)
                    .element(
                        canvas(
                            move |bounds, _, _| {
                                right.set(right.get().max(f32::from(bounds.right())));
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
            })
            .collect();
        el(&STYLES, "factLine")
            .tag("span")
            .when(stacked, |line| {
                line.attr("data-stacked", "")
                    .on(div().id(self.id.clone()).role(Role::List))
                    .observed()
            })
            .refine(&self.style)
            .children(parts)
            .element(
                // Last, so the facts' edges are read by the time its own box is.
                canvas(
                    move |bounds, window, cx| {
                        let taken = right.replace(0.);
                        if forced.is_some() {
                            return;
                        }
                        let (width, wanted) = (
                            f32::from(bounds.size.width),
                            (taken - f32::from(bounds.left())).max(0.),
                        );
                        let mut next = *state.read(cx);
                        match next.stacked {
                            false => {
                                next.need = wanted;
                                next.stacked = wanted > width + 1.;
                            }
                            true => next.stacked = width < next.need,
                        }
                        let now = state.read(cx);
                        if now.stacked != next.stacked || (now.need - next.need).abs() > 0.01 {
                            state.update(cx, |measured, _| *measured = next);
                            window.refresh();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
    }
}

/// What a story's JSON gives the findings.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FindingsProps {
    pub count: u32,
    /// What they come to, quieter: 1 blocking · request changes.
    pub detail: Option<SharedString>,
}

/// How many findings a review has, in ink, a little louder than the facts beside it; then what they come to, quieter.
#[derive(IntoElement)]
pub struct Findings {
    props: FindingsProps,
    count: Option<Rc<dyn Fn(f64) -> String>>,
    style: gpui_kit::StyleRefinement,
}

impl Findings {
    pub fn new(props: FindingsProps) -> Findings {
        Findings {
            props,
            count: None,
            style: Default::default(),
        }
    }

    /// The window's own words for the count (`text.count`).
    pub fn count_words(mut self, count: impl Fn(f64) -> String + 'static) -> Findings {
        self.count = Some(Rc::new(count));
        self
    }
}

impl Styled for Findings {
    fn style(&mut self) -> &mut gpui_kit::StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Findings {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let props = self.props;
        let count = match self.count {
            Some(count) => count(props.count as f64),
            None => words().kit.board.findings.count(props.count as f64),
        };
        el(&STYLES, "findings")
            .tag("span")
            .refine(&self.style)
            .child(el(&STYLES, "count").tag("strong").text(count))
            .when_some(props.detail, |line, detail| line.text(detail))
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui_kit::{IntoElement, ParentElement as _, Role, Styled as _, div, px};

    use super::{Fact, FactLine, FactTone};
    use crate::harness::{app, frame, nodes, open};
    use althar_kit::{css::El, foundations::IconName};

    /// `FactLine` switches from one line to a list by measuring; the web's test says what jsdom measures and drives
    /// the observer by hand, here the line is laid out in a room of a width the test changes.
    #[test]
    fn becomes_a_list_where_its_facts_overflow_and_a_line_again_once_there_is_room() {
        let room = Rc::new(Cell::new(200_f32));
        let mut app = app();
        let width = room.clone();
        let cx = open(&mut app, move |_, _| {
            div()
                .w(px(width.get()))
                .flex()
                .flex_wrap()
                .child(
                    FactLine::new(
                        "facts",
                        [
                            Fact::new("a", "The push should resolve the conflict with main")
                                .icon(IconName::Up)
                                .tone(FactTone::Warm)
                                .into_any_element(),
                            Fact::new("b", "Checks running, 11 of 12 passed")
                                .tone(FactTone::Live)
                                .into_any_element(),
                        ],
                    )
                    .into_any_element(),
                )
                .into_any_element()
        });
        for _ in 0..3 {
            frame(cx);
        }
        let list = |cx: &mut gpui_kit::VisualTestContext| {
            let nodes = nodes(cx);
            let items = nodes
                .iter()
                .filter(|node| node.node.role() == Role::ListItem)
                .count();
            (
                nodes.iter().any(|node| node.node.role() == Role::List),
                items,
            )
        };
        // Overflowing: the facts are a list, one to an item, and no middot stands between them.
        assert_eq!(list(cx), (true, 2));
        room.set(900.);
        for _ in 0..3 {
            cx.update(|window, _| window.refresh());
            frame(cx);
        }
        assert_eq!(list(cx), (false, 0));
    }

    #[test]
    fn stays_a_line_where_its_facts_fit() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .w(px(400.))
                .flex()
                .flex_wrap()
                .child(
                    FactLine::new(
                        "facts",
                        [
                            Fact::new("a", "2 commits not on the PR").into_any_element(),
                            Fact::new("b", "harness failed")
                                .tone(FactTone::Danger)
                                .into_any_element(),
                        ],
                    )
                    .into_any_element(),
                )
                .into_any_element()
        });
        for _ in 0..3 {
            frame(cx);
        }
        assert!(nodes(cx).iter().all(|node| node.node.role() != Role::List));
    }

    /// In a line of a narrow block its words can't wrap, so it is as wide as they are and has nothing cut to stand in a
    /// list for: only a row of a card, which holds it to its width, makes it one.
    #[test]
    fn stays_a_line_as_wide_as_its_words_in_a_narrow_block() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            El::new()
                .style("width", "190px")
                .style("font-size", "11.5px")
                .inline(FactLine::new(
                    "facts",
                    [
                        Fact::new("a", "2 commits not on the PR")
                            .icon(IconName::Up)
                            .tone(FactTone::Warm)
                            .into_any_element(),
                        Fact::new("b", "harness / verify failed")
                            .tone(FactTone::Danger)
                            .into_any_element(),
                    ],
                ))
                .into_any_element()
        });
        for _ in 0..3 {
            frame(cx);
        }
        assert!(nodes(cx).iter().all(|node| node.node.role() != Role::List));
    }

    #[test]
    fn says_a_stacked_line_that_is_forced() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            FactLine::new("facts", [Fact::new("a", "One").into_any_element()])
                .stacked(true)
                .into_any_element()
        });
        assert!(nodes(cx).iter().any(|node| node.node.role() == Role::List));
    }
}
