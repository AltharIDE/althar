//! `setup/OtherTools`: what other tools left for a project, to bring in (docs/decisions/folders-and-runs.md,
//! "Bringing in other tools' work"): a tile for each tool, its mark, how much it has and its most pressing fact. A
//! press on a tile takes all of it, or leaves all of it; its chevron opens what's in it in a panel under its row, to
//! pick inside. Escape closes it.
//!
//! What is written here, beside the module's `El`s, where the kit's CSS can't say it:
//!
//! - **The columns.** `grid-template-columns: repeat(auto-fill, minmax(176px, 1fr))` isn't read: the grid's width is
//!   measured as it is drawn, the columns counted as CSS fills them ([`columns_of`]) and said inline as
//!   `repeat(n, minmax(0, 1fr))`. The web reads the same count back from the grid to know each tile's row.
//! - **The panel's clip.** `clip-path: inset(-10px -8px 0 -8px)` clips the panel below as it grows and never above,
//!   where its notch reaches up to the tile. Here an element between `.drawer` and `.drawerInner` clips what folds
//!   (`overflow: hidden`), and the notch stands outside it, a child of `.drawer`, placed as its `translate` places
//!   it on the web: `calc((100cqw + 8px) * var(--notch) - 4px)` is a share of the panel and a few px, said as its
//!   `left`. Its triangle (`clip-path: polygon(…)`) is a path filled in `--sunk`.
//! - **The chevron's turn.** `rotate: 180deg` isn't drawn: an open tile's chevron is the one pointing up.
//! - **What `@starting-style` starts.** The tick popping in, the panel growing from the opened tile and its rows
//!   rising one after another all start from an `@starting-style`, which the kit's CSS doesn't draw: each is worked
//!   out here from when it was first drawn, on the module's own times and curves, and said inline until it is over.
//!   The panel's height is eased the same way as it opens, from the frame it opens on (the web measures what's in it
//!   before that frame is drawn; here it is measured as it is drawn, a frame late for a `transition`); shutting, it is
//!   the module's `transition`. The notch, outside what its panel scales and fades, is given the same scale and
//!   opacity; shutting, it goes at once. What the panel showed before another tile of its row took it (`.was`, a
//!   fade that starts from an `@starting-style` too) isn't drawn.
//! - **The page keeping pace.** The web scrolls the page with the fold so an opened panel comes into view
//!   (`followFold`): here the page is the [`Scroller`] its screen gives it, and each frame takes its share of what
//!   is still to go, measured again. Where none is given, nothing scrolls.
//! - **Escape** is heard by the window on the web; here by the part, so where the focus is inside it.

use std::{
    cell::Cell,
    collections::HashSet,
    rc::Rc,
    time::{Duration, Instant},
};

use althar_kit::{
    ActiveTheme as _,
    css::{El, Module, State, el},
    dom::Scroller,
    forced::{self, Kind},
    foundations::{Brand, BrandMark, Icon, IconName},
    motion::{self, Timing},
    observe::ObservePart as _,
    primitives::{LinkButton, Pressable, provided},
    theme::colour,
};
use althar_tokens as tokens;
use althar_words::{types::OtherToolsText, words};
use gpui_kit::{
    App, ClickEvent, ElementId, Entity, Hsla, InteractiveElement as _, IntoElement, PathBuilder,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, StyleRefinement, Styled,
    Window, canvas, div, point, prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::said::{Bit, Said};

static STYLES: Module = Module::new("setup/OtherTools/OtherTools.module.css");

/// How long a panel folding shut stays, while another opens in another row.
const LEAVES: Duration = Duration::from_millis(420);

/// The fold a panel opens on, and its scale grows on: `--fold`, `--ease-fold`.
const FOLDS: Timing = Timing {
    duration: tokens::FOLD,
    easing: tokens::EASE_FOLD,
};
/// What rises as the panel opens: `--fold`, `--ease-out`.
const RISES: Timing = Timing {
    duration: tokens::FOLD,
    easing: tokens::EASE_OUT,
};
/// The tick's pop: `--enter`, on the kit's spring (`--ease-move`).
const POPS: Timing = Timing {
    duration: tokens::ENTER,
    easing: tokens::EASE_MOVE,
};
/// The notch grows once its panel has started to: `80ms`.
const NOTCH_WAITS: Duration = Duration::from_millis(80);

/// The panel the page is scrolling to: whose, since when, how much of the fold is behind it, and whether it is done.
#[derive(Clone)]
struct Following {
    tile: SharedString,
    since: Instant,
    gone: f32,
    done: bool,
}

/// What the page needs to bring an open panel into view: measured as the parts are drawn, read once all are.
struct Follow {
    state: Entity<Option<Following>>,
    scroller: Rc<Scroller>,
    /// The panel's whole height.
    full: f32,
    /// Over the first row, the heading above it stays in view; over another, the row.
    first: bool,
    panel_top: Rc<Cell<f32>>,
    tile_top: Rc<Cell<f32>>,
}

/// How long after the fold the page takes its last step, once the panel is laid out whole.
const SETTLES: Duration = Duration::from_millis(40);

/// Scrolls the page by this frame's share of what is left to show of the panel, as `followFold` does: never so far
/// that the row it opened from, or the heading over the first, leaves the top.
fn follow_fold(follow: &Follow, heading_top: f32, window: &mut Window, cx: &mut App) {
    let Some(mut at) = follow.state.read(cx).clone() else {
        return;
    };
    if at.done {
        return;
    }
    let scroll = &follow.scroller.0;
    let view = scroll.bounds();
    let row = if follow.first {
        heading_top
    } else {
        follow.tile_top.get()
    };
    let left = (follow.panel_top.get() + follow.full + 16. - f32::from(view.bottom()))
        .min(row - f32::from(view.top()) - 12.);
    let elapsed = motion::now(cx).saturating_duration_since(at.since);
    let reduced = motion::reduced_motion(cx);
    let share = if reduced { 1. } else { FOLDS.progress(elapsed) };
    at.done = reduced || elapsed >= FOLDS.duration + SETTLES;
    let step = match share < 1. {
        true => left * (share - at.gone) / (1. - at.gone),
        false => left,
    };
    at.gone = share;
    if step > 0. {
        let offset = scroll.offset();
        // GPUI's offset grows negative as it scrolls down, and stops at its end.
        let y = (offset.y - px(step)).max(-scroll.max_offset().y);
        scroll.set_offset(point(offset.x, y));
        window.refresh();
    }
    if !at.done {
        window.request_animation_frame();
    }
    follow.state.update(cx, |state, _| *state = Some(at));
}

/// How long a thing has been drawn: since the first frame that asked by this id, on the kit's clock.
fn drawn_for(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Duration {
    let now = motion::now(cx);
    let first = *window.use_keyed_state(id.into(), cx, |_, _| now).read(cx);
    now.saturating_duration_since(first)
}

/// When a row's panel opened, and whether it was open as it was first drawn: what `@starting-style` asks.
#[derive(Clone, Copy)]
struct Fold {
    opened: Option<Instant>,
    starting: bool,
}

/// One thing a tool left: a worktree, a conversation, its setup.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherToolItem {
    /// Its key, as picks name it.
    pub key: SharedString,
    pub title: SharedString,
    /// When it was last worked on, said.
    #[serde(default)]
    pub at: Option<SharedString>,
    /// A line under its title: a branch and folder, how long a conversation is.
    #[serde(skip)]
    pub place: Option<Said>,
    /// What's pressing about it, each on the line under.
    #[serde(skip)]
    pub facts: Vec<Said>,
    /// Its own mark, where it isn't the tile's: a conversation's agent.
    #[serde(default)]
    pub brand: Option<Brand>,
    /// Its line and its facts as a screen reader hears them, where they are more than words: what its tick's name
    /// ends with, after its title and when.
    #[serde(skip)]
    pub heard: Option<SharedString>,
}

/// What a tool left of one kind: its worktrees, its conversations.
#[derive(Deserialize)]
pub struct OtherToolGroup {
    pub title: SharedString,
    pub items: Vec<OtherToolItem>,
}

/// A tool, and what it left.
#[derive(Deserialize)]
pub struct OtherToolTile {
    pub id: SharedString,
    pub name: SharedString,
    /// Its mark; without one, `icon`, as a branch for worktrees made by hand.
    #[serde(default)]
    pub brand: Option<Brand>,
    #[serde(default)]
    pub icon: Option<IconName>,
    /// How much it has, said: "3 worktrees".
    pub size: SharedString,
    /// Its most pressing fact, under.
    #[serde(skip)]
    pub fact: Option<Said>,
    pub groups: Vec<OtherToolGroup>,
}

/// How much of a tool is picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Taken {
    On,
    Mixed,
    Off,
}

impl Taken {
    fn as_str(self) -> &'static str {
        match self {
            Taken::On => "on",
            Taken::Mixed => "mixed",
            Taken::Off => "off",
        }
    }
}

fn keys_of(tile: &OtherToolTile) -> Vec<SharedString> {
    tile.groups
        .iter()
        .flat_map(|group| group.items.iter().map(|item| item.key.clone()))
        .collect()
}

/// Whether all of `keys` are picked, some, or none, and how many.
fn state_of(keys: &[SharedString], picked: &HashSet<SharedString>) -> (Taken, usize) {
    let n = keys.iter().filter(|key| picked.contains(*key)).count();
    let taken = match n {
        0 => Taken::Off,
        n if n == keys.len() => Taken::On,
        _ => Taken::Mixed,
    };
    (taken, n)
}

/// How many columns `repeat(auto-fill, minmax(176px, 1fr))` with a gap of 8px makes of a grid `width` wide: as many
/// tracks of 176px as fit with their gaps, and one at least. Three before the grid is measured, as on the web.
fn columns_of(width: f32) -> usize {
    if width <= 0. {
        return 3;
    }
    (((width + 8.) / (176. + 8.)).floor() as usize).max(1)
}

/// The row a tile is in.
fn row_of(ids: &[SharedString], id: &SharedString, columns: usize) -> usize {
    ids.iter().position(|one| one == id).unwrap_or(0) / columns
}

/// What a press on a tile's chevron leaves open, and the panel that folds shut for it: the one that was open, where
/// nothing is open now or what is opens in another row.
fn toggled(
    open: Option<&SharedString>,
    id: &SharedString,
    ids: &[SharedString],
    columns: usize,
) -> (Option<SharedString>, Option<(usize, SharedString)>) {
    let next = (open != Some(id)).then(|| id.clone());
    let leaving = open
        .filter(|open| {
            next.as_ref()
                .is_none_or(|next| row_of(ids, next, columns) != row_of(ids, open, columns))
        })
        .map(|open| (row_of(ids, open, columns), open.clone()));
    (next, leaving)
}

/// The words of what a line says, where it has words.
fn words_of(said: &Said) -> Option<String> {
    match said {
        Said::Words(words) => Some(words.to_string()),
        Said::Element(_) => None,
        Said::Line(bits) => Some(
            bits.iter()
                .filter_map(|bit| match bit {
                    Bit::Words(words) => Some(words.as_ref()),
                    Bit::Inline(_) | Bit::Span(_) => None,
                })
                .collect::<Vec<_>>()
                .join(""),
        ),
    }
}

/// Words a space apart, as a browser joins an element's parts into its name.
fn joined(parts: impl IntoIterator<Item = Option<String>>) -> SharedString {
    parts
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .into()
}

type Pick = Rc<dyn Fn(&[SharedString], bool, &mut Window, &mut App)>;

/// What is open, and what folds shut.
#[derive(Clone, Default)]
struct Shown {
    open: Option<SharedString>,
    /// A panel folding shut while another opens in another row: its row, its tile, and since when.
    leaving: Option<(usize, SharedString, Instant)>,
}

/// What other tools left, a tile each: a press takes all of a tool, its chevron opens what's in it to pick inside.
#[derive(IntoElement)]
pub struct OtherTools {
    id: ElementId,
    tiles: Vec<OtherToolTile>,
    picked: HashSet<SharedString>,
    default_open: Option<SharedString>,
    text: OtherToolsText,
    on_pick: Option<Pick>,
    style: StyleRefinement,
}

impl OtherTools {
    /// The tiles, and the keys picked.
    pub fn new(
        id: impl Into<ElementId>,
        tiles: Vec<OtherToolTile>,
        picked: impl IntoIterator<Item = SharedString>,
    ) -> OtherTools {
        OtherTools {
            id: id.into(),
            tiles,
            picked: picked.into_iter().collect(),
            default_open: None,
            text: words().kit.setup.other_tools,
            on_pick: None,
            style: StyleRefinement::default(),
        }
    }

    /// The tile open at first.
    pub fn default_open(mut self, id: impl Into<SharedString>) -> OtherTools {
        self.default_open = Some(id.into());
        self
    }

    /// Its words, where they aren't the kit's.
    pub fn text(mut self, text: OtherToolsText) -> OtherTools {
        self.text = text;
        self
    }

    /// Picks or leaves these keys: a tile's all, a group's All or None, or one row.
    pub fn on_pick(
        mut self,
        on: impl Fn(&[SharedString], bool, &mut Window, &mut App) + 'static,
    ) -> OtherTools {
        self.on_pick = Some(Rc::new(on));
        self
    }
}

impl Styled for OtherTools {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A press that picks or leaves `keys`.
fn picks(
    on_pick: &Option<Pick>,
    keys: Vec<SharedString>,
    on: bool,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let on_pick = on_pick.clone();
    move |_, window, cx| {
        if let Some(on_pick) = &on_pick {
            on_pick(&keys, on, window, cx);
        }
    }
}

/// All and None, over the tiles or a group.
fn all_none(
    id: &ElementId,
    keys: &[SharedString],
    t: &OtherToolsText,
    on_pick: &Option<Pick>,
) -> El {
    el(&STYLES, "allNone")
        .tag("span")
        .element(LinkButton::new((id.clone(), "all"), t.all).on_click(picks(
            on_pick,
            keys.to_vec(),
            true,
        )))
        .element(
            LinkButton::new((id.clone(), "none"), t.none).on_click(picks(
                on_pick,
                keys.to_vec(),
                false,
            )),
        )
}

/// A tool's mark, or its icon: a branch where it has neither.
fn mark(brand: Option<Brand>, icon: Option<IconName>, size: f32) -> El {
    let mark = el(&STYLES, "mark")
        .tag("span")
        .attr("aria-hidden", "true")
        .style("width", format!("{size}px"))
        .style("height", format!("{size}px"));
    match brand {
        Some(brand) => mark.glyph(BrandMark::new(brand).size(size)),
        None => mark.child(
            El::new()
                .tag("svg")
                .styling(Icon::new(icon.unwrap_or(IconName::Branch)).size(size - 2.)),
        ),
    }
}

/// The tile's own tick: all of it, some, none. The tick or the dash pops in on the kit's spring, from when it is
/// first drawn (`@starting-style { .box > * { scale: 0.4; opacity: 0 } }`).
fn tick_box(tile: &ElementId, taken: Taken, window: &mut Window, cx: &mut App) -> El {
    let tick = el(&STYLES, "box")
        .tag("span")
        .attr("data-state", taken.as_str());
    let (mark, name) = match taken {
        Taken::On => (
            El::new()
                .tag("svg")
                .element(Icon::new(IconName::Check).size(11.)),
            "box svg",
        ),
        Taken::Mixed => (el(&STYLES, "dash").tag("span"), "dash"),
        Taken::Off => return tick,
    };
    let drawn = drawn_for(
        (tile.clone(), format!("tick-{}", taken.as_str())),
        window,
        cx,
    );
    let mut mark = mark
        .on(div().id((tile.clone(), "tick")))
        .finish(move |host| host.part(name).into_any_element());
    if !motion::reduced_motion(cx) && drawn < POPS.duration {
        mark = mark
            .style(
                "scale",
                motion::mix(0.4, 1., POPS.progress(drawn)).to_string(),
            )
            .style("opacity", motion::ENTER.progress(drawn).to_string())
            .style("transition", "none");
        window.request_animation_frame();
    }
    tick.child(mark)
}

/// A heading named by its words and its count: "Worktrees 2".
fn counted(
    id: ElementId,
    class: &'static str,
    tag: &'static str,
    level: usize,
    title: &str,
    count: usize,
) -> El {
    el(&STYLES, class)
        .tag(tag)
        .on(div()
            .id(id)
            .role(Role::Heading)
            .aria_level(level)
            .aria_label(format!("{title} {count}")))
        .observed()
        .text(title.to_owned())
        .child(el(&STYLES, "headCount").tag("span").text(count.to_string()))
}

/// The notch's triangle, `polygon(50% 0, 100% 100%, 0 100%)` of its box.
fn triangle(ink: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let scale = window.paint_scale();
            let points = [
                point(bounds.center().x, bounds.top()),
                point(bounds.right(), bounds.bottom()),
                point(bounds.left(), bounds.bottom()),
            ]
            .map(|at| scale.map_point(at));
            let mut path = PathBuilder::fill();
            path.add_polygon(&points, true);
            if let Ok(path) = path.build() {
                window.paint_path(path, ink);
            }
        },
    )
    .absolute()
    .inset_0()
}

/// What is picked, how picking is heard, and the words.
struct Picking<'a> {
    picked: &'a HashSet<SharedString>,
    t: &'a OtherToolsText,
    on_pick: &'a Option<Pick>,
    /// How long what's inside has been drawn, where it still rises in.
    risen: Option<Duration>,
    /// Whether its rows rise one after another, or all at once.
    staggered: bool,
}

/// What's in a tool, by group: a head with All and None, and a tick for each.
fn inside(
    id: &ElementId,
    brand: Option<Brand>,
    icon: Option<IconName>,
    groups: Vec<OtherToolGroup>,
    picking: &Picking,
    window: &mut Window,
    cx: &mut App,
) -> El {
    let Picking {
        picked,
        t,
        on_pick,
        risen,
        staggered,
    } = *picking;
    let mut all = el(&STYLES, "groups");
    // Numbered as they come, so they rise in one after another: each fades in over `--enter` and comes up 6px over
    // `--fold`, 70ms after the panel and 18ms after the one before (`@starting-style { .rise [data-rise] { … } }`).
    // A panel open as the part is first drawn (`defaultOpen`) has no such steps on the web, where its rows start
    // before they are numbered (`--i` is set in an effect): they all wait the 70ms, and so here.
    let mut rise = 0_usize;
    let mut rising = |part: El| {
        let at = rise.min(10);
        rise += 1;
        let part = part.attr("data-rise", "true").style("--i", at.to_string());
        let waits = Duration::from_millis(70 + if staggered { 18 * at as u64 } else { 0 });
        match risen {
            Some(risen) if risen < waits + RISES.duration => part
                .style("opacity", motion::ENTER.after(waits, risen).to_string())
                .style(
                    "translate",
                    format!("0px {}px", 6. * (1. - RISES.after(waits, risen))),
                )
                .style("transition", "none"),
            _ => part,
        }
    };
    for (at, group) in groups
        .into_iter()
        .filter(|group| !group.items.is_empty())
        .enumerate()
    {
        let group_id: ElementId = (id.clone(), format!("group-{at}")).into();
        let keys: Vec<SharedString> = group.items.iter().map(|item| item.key.clone()).collect();
        let mut head = rising(el(&STYLES, "head"))
            .on(div().id((group_id.clone(), "head")))
            .finish(|host| host.part("head").into_any_element())
            .child(counted(
                (group_id.clone(), "title").into(),
                "headTitle",
                "h4",
                4,
                &group.title,
                group.items.len(),
            ))
            .child(el(&STYLES, "grow").tag("span"));
        if group.items.len() > 1 {
            head = head.child(all_none(&group_id, &keys, t, on_pick));
        }
        let mut list = el(&STYLES, "list")
            .tag("ul")
            .on(div().id((group_id.clone(), "list")).role(Role::List))
            .observed();
        for item in group.items {
            let on = picked.contains(&item.key);
            let row_id: ElementId = (group_id.clone(), item.key.clone()).into();
            let tick_id: ElementId = (row_id.clone(), "tick").into();
            let said = item.heard.as_ref().map(ToString::to_string).or_else(|| {
                Some(
                    joined(
                        item.place
                            .as_ref()
                            .map(words_of)
                            .into_iter()
                            .chain(item.facts.iter().map(words_of)),
                    )
                    .to_string(),
                )
            });
            let name = joined([
                Some(item.title.to_string()),
                item.at.as_ref().map(ToString::to_string),
                said,
            ]);
            let toggle = {
                let (on_pick, key) = (on_pick.clone(), item.key.clone());
                Rc::new(move |window: &mut Window, cx: &mut App| {
                    if let Some(on_pick) = &on_pick {
                        on_pick(std::slice::from_ref(&key), !on, window, cx);
                    }
                })
            };
            let (root, pointer) = Pressable {
                pressed: Some(on),
                on_click: Some({
                    let toggle = toggle.clone();
                    // The row's label hears it otherwise, and would pick it twice.
                    Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        cx.stop_propagation();
                        toggle(window, cx);
                    })
                }),
                ..Pressable::new(
                    tick_id.clone(),
                    name,
                    forced::take(Kind::new("button").role("checkbox")),
                )
            }
            .build(window, cx);
            let tick = el(&STYLES, "tick")
                .tag("button")
                .attr("data-state", if on { "checked" } else { "unchecked" })
                .state(State::Checked, on)
                .id(tick_id)
                .pointer(pointer)
                .on(root.role(Role::CheckBox))
                .observed()
                .when(on, |tick| {
                    tick.child(
                        el(&STYLES, "tickMark")
                            .tag("span")
                            .attr("data-state", "checked")
                            .glyph(Icon::new(IconName::Check).size(10.)),
                    )
                });
            let mut main = el(&STYLES, "main").tag("span").child(
                el(&STYLES, "titleLine")
                    .tag("span")
                    .child(
                        el(&STYLES, "name")
                            .tag("span")
                            .attr("title", item.title.clone())
                            .text(item.title.clone()),
                    )
                    .when_some(item.at, |line, at| {
                        line.child(el(&STYLES, "at").tag("span").text(at))
                    }),
            );
            if let Some(place) = item.place {
                main = main.child(place.into(el(&STYLES, "where").tag("span")));
            }
            if !item.facts.is_empty() {
                let mut facts = el(&STYLES, "facts").tag("span");
                for fact in item.facts {
                    facts = facts.child(fact.into(el(&STYLES, "fact").tag("span")));
                }
                main = main.child(facts);
            }
            let mut row = rising(el(&STYLES, "row").tag("li"))
                .on(div().id(row_id.clone()).role(Role::ListItem))
                .observed();
            if !on {
                row = row.attr("data-off", "true");
            }
            list = list.child(
                row.child(
                    el(&STYLES, "rowHit")
                        .tag("label")
                        .on(div()
                            .id((row_id, "label"))
                            .on_click(move |_, window, cx| toggle(window, cx)))
                        .child(tick)
                        .child(mark(item.brand.or(brand), icon, 16.))
                        .child(main),
                ),
            );
        }
        all = all.child(el(&STYLES, "group").tag("section").child(head).child(list));
    }
    all
}

/// The panel under a row: what's in the tile it opened from, its notch under that tile.
struct Drawer {
    tile: SharedString,
    brand: Option<Brand>,
    icon: Option<IconName>,
    groups: Vec<OtherToolGroup>,
    open: bool,
    column: usize,
    columns: usize,
}

impl RenderOnce for OtherTools {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let t = self.text;
        let on_pick = self.on_pick;
        let picked = self.picked;
        let default_open = self.default_open;
        let shown = window.use_keyed_state((id.clone(), "shown"), cx, |_, _| Shown {
            open: default_open,
            leaving: None,
        });
        let width = window.use_keyed_state((id.clone(), "width"), cx, |_, _| 0_f32);
        let columns = columns_of(*width.read(cx));
        let mounted_for = drawn_for((id.clone(), "mounted"), window, cx);
        // A panel folded shut is gone once its fold is over.
        let now = motion::now(cx);
        let Shown { open, leaving } = shown.update(cx, |shown, _| {
            if shown
                .leaving
                .as_ref()
                .is_some_and(|(_, _, since)| now.saturating_duration_since(*since) >= LEAVES)
            {
                shown.leaving = None;
            }
            shown.clone()
        });
        if leaving.is_some() {
            window.request_animation_frame();
        }
        let ids: Rc<Vec<SharedString>> =
            Rc::new(self.tiles.iter().map(|tile| tile.id.clone()).collect());
        let keys: Vec<Vec<SharedString>> = self.tiles.iter().map(keys_of).collect();
        let all: Vec<SharedString> = keys.iter().flatten().cloned().collect();
        let count = self.tiles.len();
        let open_row = open.as_ref().map(|open| row_of(&ids, open, columns));
        // The panel of each row that has one: the open tile's, or the one folding shut there.
        let here = |row: usize| -> Option<(SharedString, bool)> {
            match (&open, &leaving) {
                (Some(open), _) if open_row == Some(row) => Some((open.clone(), true)),
                (_, Some((leaves, id, _))) if *leaves == row => Some((id.clone(), false)),
                _ => None,
            }
        };

        let mut tiles = Vec::with_capacity(count);
        let mut drawers: Vec<(usize, Drawer)> = Vec::new();
        for (at, mut tile) in self.tiles.into_iter().enumerate() {
            let row = at / columns;
            if let Some((shown, open)) = here(row)
                && shown == tile.id
            {
                drawers.push((
                    row,
                    Drawer {
                        tile: tile.id.clone(),
                        brand: tile.brand,
                        icon: tile.icon,
                        groups: std::mem::take(&mut tile.groups),
                        open,
                        column: at % columns,
                        columns,
                    },
                ));
            }
            tiles.push(tile);
        }

        let scroller = provided::<Scroller>();
        let (panel_top, tile_top) = (Rc::new(Cell::new(0.)), Rc::new(Cell::new(0.)));
        let mut follow = None;
        let mut grid = el(&STYLES, "grid").style(
            "grid-template-columns",
            format!("repeat({columns}, minmax(0, 1fr))"),
        );
        for (at, tile) in tiles.into_iter().enumerate() {
            let tile_id: ElementId = (id.clone(), tile.id.clone()).into();
            let keys = keys[at].clone();
            let (taken, n) = state_of(&keys, &picked);
            let is_open = open.as_ref() == Some(&tile.id);
            let row = at / columns;
            let last_of_row = at == count.min((row + 1) * columns) - 1;

            let some = (taken == Taken::Mixed)
                .then(|| format!(" · {}", t.some_of(n as f64, keys.len() as f64)));
            let name = joined([
                Some(tile.name.to_string()),
                Some(format!(
                    "{}{}",
                    tile.size,
                    some.as_deref().unwrap_or_default()
                )),
                tile.fact.as_ref().and_then(words_of),
            ]);
            let take_id: ElementId = (tile_id.clone(), "take").into();
            let (root, pointer) = Pressable {
                pressed: Some(taken == Taken::On),
                on_click: Some(Rc::new(picks(&on_pick, keys, taken != Taken::On))),
                ..Pressable::new(take_id.clone(), name, forced::take(Kind::new("button")))
            }
            .build(window, cx);
            let mut fact = el(&STYLES, "tileFact").tag("span");
            if let Some(said) = tile.fact {
                fact = said.into(fact);
            }
            let take = el(&STYLES, "take")
                .tag("button")
                .attr(
                    "aria-pressed",
                    if taken == Taken::On { "true" } else { "false" },
                )
                .id(take_id)
                .pointer(pointer)
                .on(root)
                .observed()
                .child(
                    el(&STYLES, "faceTop")
                        .tag("span")
                        .child(mark(tile.brand, tile.icon, 22.))
                        .child(tick_box(&tile_id, taken, window, cx)),
                )
                .child(el(&STYLES, "tileName").tag("span").text(tile.name.clone()))
                .child(
                    el(&STYLES, "size")
                        .tag("span")
                        .text(tile.size.clone())
                        .when_some(some, |size, some| {
                            size.child(el(&STYLES, "some").tag("span").text(some))
                        }),
                )
                .child(fact);

            let open_id: ElementId = (tile_id.clone(), "open").into();
            let (root, pointer) = Pressable {
                expanded: Some(is_open),
                description: Some(t.look_inside.into()),
                on_click: Some({
                    let (shown, ids, tile) = (shown.clone(), ids.clone(), tile.id.clone());
                    Rc::new(move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        let now = motion::now(cx);
                        shown.update(cx, |shown, cx| {
                            let (next, leaving) =
                                toggled(shown.open.as_ref(), &tile, &ids, columns);
                            if let Some((row, id)) = leaving {
                                shown.leaving = Some((row, id, now));
                            }
                            shown.open = next;
                            cx.notify();
                        });
                    })
                }),
                ..Pressable::new(
                    open_id.clone(),
                    t.inside(&tile.name).into(),
                    forced::take(Kind::new("button")),
                )
            }
            .build(window, cx);
            let chevron = if is_open {
                IconName::ChevronU
            } else {
                IconName::ChevronD
            };
            let opens = el(&STYLES, "open")
                .tag("button")
                .attr("aria-expanded", if is_open { "true" } else { "false" })
                .attr("title", t.look_inside)
                .id(open_id)
                .pointer(pointer)
                // It lies over the tile's own button, which mustn't hear its press: what's inside is looked at, not
                // taken.
                .on(root.occlude())
                .observed()
                .child(El::new().tag("svg").styling(Icon::new(chevron).size(13.)));

            let mut face = el(&STYLES, "tile")
                .id(tile_id)
                .attr("data-state", taken.as_str());
            if is_open {
                face = face.attr("data-open", "true");
            }
            let mut face = face.child(take).child(opens);
            if is_open {
                let top = tile_top.clone();
                face = face.element(
                    canvas(
                        move |bounds, _, _| top.set(f32::from(bounds.top())),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                );
            }
            grid = grid.child(face);

            if last_of_row && let Some(found) = drawers.iter().position(|(of, _)| *of == row) {
                let (_, drawer) = drawers.swap_remove(found);
                let drawer_id: ElementId = (id.clone(), format!("row-{row}")).into();
                let reduced = motion::reduced_motion(cx);
                // The panel's own height, measured as it is drawn at whatever height it has: the change is the fold.
                let height =
                    window.use_keyed_state((drawer_id.clone(), "height"), cx, |_, _| 0_f32);
                let full = *height.read(cx);
                let fold = window.use_keyed_state((drawer_id.clone(), "fold"), cx, |_, _| Fold {
                    opened: drawer.open.then_some(now),
                    starting: drawer.open,
                });
                let Fold { opened, starting } = fold.update(cx, |fold, _| {
                    match (drawer.open, fold.opened) {
                        (true, None) => {
                            *fold = Fold {
                                opened: Some(now),
                                starting: false,
                            }
                        }
                        (false, Some(_)) => {
                            *fold = Fold {
                                opened: None,
                                starting: false,
                            }
                        }
                        _ => {}
                    }
                    *fold
                });
                let open_for = opened.map(|at| now.saturating_duration_since(at));
                // Opened, or given to another tile, the page follows it once its height is known.
                let following =
                    window.use_keyed_state((drawer_id.clone(), "follow"), cx, |_, _| {
                        None::<Following>
                    });
                if !drawer.open {
                    following.update(cx, |following, _| *following = None);
                } else if let Some(scroller) = &scroller
                    && full > 0.
                {
                    following.update(cx, |following, _| {
                        if following.as_ref().is_none_or(|at| at.tile != drawer.tile) {
                            *following = Some(Following {
                                tile: drawer.tile.clone(),
                                since: now,
                                gone: 0.,
                                done: false,
                            });
                        }
                    });
                    follow = Some(Follow {
                        state: following.clone(),
                        scroller: scroller.clone(),
                        full,
                        first: row == 0,
                        panel_top: panel_top.clone(),
                        tile_top: tile_top.clone(),
                    });
                }
                let top_of_panel = drawer.open.then(|| panel_top.clone());
                // While it opens, its height is the fold's share of what's in it.
                let folding = open_for.filter(|open_for| !reduced && *open_for < FOLDS.duration);
                let h = match (drawer.open, folding) {
                    (false, _) => 0.,
                    (true, Some(open_for)) => full * FOLDS.progress(open_for),
                    (true, None) => full,
                };
                // Open as it is first drawn, it grows from the opened tile, from `--scale-pop` with a fade.
                let grows = folding.filter(|_| starting);
                let (scale, opacity) = match grows {
                    Some(open_for) => (
                        motion::mix(motion::scale_pop(cx), 1., FOLDS.progress(open_for)),
                        motion::ENTER.progress(open_for),
                    ),
                    None => (1., 1.),
                };
                // The notch grows from the panel's edge once the panel has started to; shut, it has no height.
                let notch_grown = match open_for {
                    None => 0.,
                    Some(_) if reduced => 1.,
                    Some(open_for) => motion::ENTER.after(NOTCH_WAITS, open_for),
                };
                if folding.is_some()
                    || open_for
                        .is_some_and(|open_for| !reduced && open_for < NOTCH_WAITS + tokens::ENTER)
                {
                    window.request_animation_frame();
                }
                // What's inside rises in from when this tile's was first drawn here.
                let risen = drawn_for(
                    (drawer_id.clone(), format!("rise-{}", drawer.tile)),
                    window,
                    cx,
                );
                let risen = (!reduced && risen < Duration::from_millis(70 + 180) + RISES.duration)
                    .then_some(risen);
                if risen.is_some() {
                    window.request_animation_frame();
                }
                let staggered = risen.is_some_and(|risen| risen != mounted_for);
                let notch = (drawer.column as f32 + 0.5) / drawer.columns as f32;
                // Where the panel grows from, across it: under the middle of the opened tile.
                let wide = *width.read(cx);
                let from = match wide > 0. {
                    true => ((wide + 8.) * notch - 4.) / wide,
                    false => notch,
                };
                let measured = height.clone();
                let ink = colour(cx.theme().tokens.sunk);
                let is_drawer_open = drawer.open;
                let within = inside(
                    &drawer_id,
                    drawer.brand,
                    drawer.icon,
                    drawer.groups,
                    &Picking {
                        picked: &picked,
                        t: &t,
                        on_pick: &on_pick,
                        risen,
                        staggered,
                    },
                    window,
                    cx,
                );
                let mut panel = el(&STYLES, "drawer")
                    .on(div().id(drawer_id.clone()))
                    .finish(|host| host.sized_part("drawer").into_any_element())
                    .style("--h", format!("{h}px"))
                    .style("--notch", notch.to_string())
                    .style("position", "relative");
                if is_drawer_open {
                    panel = panel.attr("data-open", "true");
                }
                if folding.is_some() {
                    panel = panel.style("transition", "none");
                }
                let mut held = el(&STYLES, "inside")
                    .on(div().id((drawer_id.clone(), "inside")))
                    .finish(|host| host.part("inside").into_any_element())
                    .style("transform-origin", format!("{}% 0%", from * 100.));
                if grows.is_some() {
                    held = held
                        .style("scale", scale.to_string())
                        .style("opacity", opacity.to_string())
                        .style("transition", "none");
                }
                let notch_height = 8. * scale * notch_grown;
                grid = grid.child(
                    panel
                        .child(
                            El::new()
                                .style("height", "100%")
                                .style("overflow", "hidden")
                                .child(
                                    el(&STYLES, "drawerInner")
                                        .style("position", "relative")
                                        .child(held.child(el(&STYLES, "rise").child(within)))
                                        .element(
                                            canvas(
                                                move |bounds, window, cx| {
                                                    if let Some(top) = &top_of_panel {
                                                        top.set(f32::from(bounds.top()));
                                                    }
                                                    // `offsetHeight`, a whole number of px.
                                                    let now = f32::from(bounds.size.height).round();
                                                    if *measured.read(cx) != now {
                                                        measured
                                                            .update(cx, |height, _| *height = now);
                                                        window.refresh_before_shown();
                                                    }
                                                },
                                                |_, _, _, _| {},
                                            )
                                            .absolute()
                                            .inset_0(),
                                        ),
                                ),
                        )
                        .child(
                            el(&STYLES, "notch")
                                .tag("span")
                                .attr("aria-hidden", "true")
                                .on(div().id((drawer_id, "notch")))
                                .finish(|host| host.part("notch").into_any_element())
                                .style("background", "transparent")
                                .style("translate", "none")
                                .style("transition", "none")
                                .style("scale", "1")
                                .style(
                                    "opacity",
                                    if is_drawer_open { opacity } else { 0. }.to_string(),
                                )
                                .style("width", format!("{}px", 18. * scale))
                                .style("height", format!("{notch_height}px"))
                                .style("top", format!("{}px", -notch_height))
                                .style(
                                    "left",
                                    format!(
                                        "calc({}% + {}px)",
                                        notch * 100.,
                                        8. * notch - 4. - 9. * scale
                                    ),
                                )
                                .element(triangle(ink)),
                        ),
                );
            }
        }

        let measured = width.clone();
        let (escaped, ids_for_escape) = (shown.clone(), ids.clone());
        el(&STYLES, "wrap")
            .on(div().id(id.clone()).on_key_down(move |event, window, cx| {
                if event.keystroke.key != "escape" || window.default_prevented() {
                    return;
                }
                let now = motion::now(cx);
                escaped.update(cx, |shown, cx| {
                    if let Some(open) = shown.open.take() {
                        shown.leaving = Some((row_of(&ids_for_escape, &open, columns), open, now));
                        cx.notify();
                    }
                });
            }))
            .refine(&self.style)
            .style("position", "relative")
            .child(
                el(&STYLES, "top")
                    .child(counted(
                        (id.clone(), "heading").into(),
                        "heading",
                        "h3",
                        3,
                        t.heading,
                        count,
                    ))
                    .child(el(&STYLES, "grow").tag("span"))
                    .child(all_none(&id, &all, &t, &on_pick)),
            )
            .child(grid)
            .element(
                canvas(
                    move |bounds, window, cx| {
                        if let Some(follow) = &follow {
                            follow_fold(follow, f32::from(bounds.top()), window, cx);
                        }
                        let now = f32::from(bounds.size.width);
                        if *measured.read(cx) != now {
                            measured.update(cx, |width, _| *width = now);
                            window.refresh();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(0.)),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::{ParentElement as _, TestAppContext, VisualTestContext, accesskit::Toggled};

    use althar_kit::primitives::Provide;

    use super::*;
    use crate::harness::{after, app, click, keys, nodes, open};

    fn item(key: &str, title: &str) -> OtherToolItem {
        OtherToolItem {
            key: key.to_owned().into(),
            title: title.to_owned().into(),
            at: None,
            place: None,
            facts: Vec::new(),
            brand: None,
            heard: None,
        }
    }

    fn tile(
        id: &str,
        name: &str,
        size: &str,
        groups: Vec<(&str, Vec<OtherToolItem>)>,
    ) -> OtherToolTile {
        OtherToolTile {
            id: id.to_owned().into(),
            name: name.to_owned().into(),
            brand: None,
            icon: None,
            size: size.to_owned().into(),
            fact: None,
            groups: groups
                .into_iter()
                .map(|(title, items)| OtherToolGroup {
                    title: title.to_owned().into(),
                    items,
                })
                .collect(),
        }
    }

    /// The web tests' tiles: Conductor's two worktrees and its setup, one made by hand, and a tool with nothing.
    fn tiles() -> Vec<OtherToolTile> {
        let mut lima = item("a", "Lima");
        lima.at = Some("2h ago".into());
        lima.facts = vec![Said::Words("3 not committed".into())];
        let mut conductor = tile(
            "conductor",
            "Conductor",
            "2 worktrees",
            vec![
                ("Worktrees", vec![lima, item("b", "Oslo")]),
                ("Setup", vec![item("s", "Its setup script")]),
            ],
        );
        conductor.brand = Some(Brand::Conductor);
        conductor.fact = Some(Said::Words("1 failing check".into()));
        let mut hand = tile(
            "hand",
            "By hand",
            "1 worktree",
            vec![("Worktrees", vec![item("h", "Review")])],
        );
        hand.icon = Some(IconName::Branch);
        let mut empty = tile("empty", "Paradev", "nothing", vec![("Worktrees", vec![])]);
        empty.brand = Some(Brand::Paradev);
        vec![conductor, hand, empty]
    }

    type Log = Rc<RefCell<Vec<(Vec<String>, bool)>>>;
    type Kept = Rc<RefCell<Vec<&'static str>>>;

    fn drawn<'a>(
        picked: &Kept,
        default_open: Option<&'static str>,
        log: &Log,
        app: &'a mut TestAppContext,
    ) -> &'a mut VisualTestContext {
        let (picked, log) = (picked.clone(), log.clone());
        open(app, move |_, _| {
            let log = log.clone();
            let mut tools = OtherTools::new(
                "tools",
                tiles(),
                picked.borrow().iter().map(|key| SharedString::from(*key)),
            )
            .on_pick(move |keys, on, _, _| {
                log.borrow_mut()
                    .push((keys.iter().map(ToString::to_string).collect(), on))
            });
            if let Some(open) = default_open {
                tools = tools.default_open(open);
            }
            div().w(px(720.)).child(tools).into_any_element()
        })
    }

    fn found(
        cx: &mut VisualTestContext,
        role: Role,
        starts: &str,
    ) -> Vec<althar_kit::observe::Node> {
        nodes(cx)
            .into_iter()
            .filter(|node| {
                node.node.role() == role
                    && node
                        .node
                        .label()
                        .is_some_and(|label| label.starts_with(starts))
            })
            .collect()
    }

    fn one(cx: &mut VisualTestContext, role: Role, starts: &str) -> althar_kit::observe::Node {
        found(cx, role, starts)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("no {role:?} named {starts}…"))
    }

    fn last(log: &Log) -> (Vec<String>, bool) {
        log.borrow().last().cloned().expect("a pick")
    }

    fn strings(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|key| (*key).to_owned()).collect()
    }

    #[test]
    fn looks_inside_a_tool_without_taking_it() {
        let (picked, log) = (Kept::default(), Log::default());
        let mut app = app();
        let cx = drawn(&picked, None, &log, &mut app);
        let chevron = one(cx, Role::Button, "What’s in Conductor");
        click(chevron.bounds.center(), cx);
        assert!(
            log.borrow().is_empty(),
            "nothing is picked by looking inside"
        );
    }

    #[test]
    fn takes_a_whole_tool_with_a_press_and_leaves_it_with_another_once_it_is_all_taken() {
        let (picked, log) = (Kept::default(), Log::default());
        let mut app = app();
        let cx = drawn(&picked, None, &log, &mut app);
        click(one(cx, Role::Button, "Conductor").bounds.center(), cx);
        assert_eq!(last(&log), (strings(&["a", "b", "s"]), true));
        *picked.borrow_mut() = vec!["a", "b", "s"];
        after(Duration::from_millis(16), cx);
        let conductor = one(cx, Role::Button, "Conductor");
        assert_eq!(conductor.node.toggled(), Some(Toggled::True));
        click(conductor.bounds.center(), cx);
        assert_eq!(last(&log), (strings(&["a", "b", "s"]), false));
        // All and None over the tiles take and leave everything.
        click(one(cx, Role::Button, "None").bounds.center(), cx);
        assert_eq!(last(&log), (strings(&["a", "b", "s", "h"]), false));
    }

    #[test]
    fn says_how_much_of_a_tool_part_taken_is() {
        let (picked, log) = (Kept::new(RefCell::new(vec!["a"])), Log::default());
        let mut app = app();
        let cx = drawn(&picked, None, &log, &mut app);
        let conductor = one(cx, Role::Button, "Conductor");
        assert_eq!(
            conductor.node.label(),
            Some("Conductor 2 worktrees · 1 of 3 1 failing check")
        );
        assert_eq!(conductor.node.toggled(), Some(Toggled::False));
    }

    #[test]
    fn opens_whats_in_a_tool_under_its_row_to_pick_one_by_one_and_closes_on_escape() {
        let (picked, log) = (Kept::new(RefCell::new(vec!["a"])), Log::default());
        let mut app = app();
        let cx = drawn(&picked, None, &log, &mut app);
        click(
            one(cx, Role::Button, "What’s in Conductor").bounds.center(),
            cx,
        );
        // Its panel unfolds before a row of it can be pressed.
        after(Duration::from_millis(16), cx);
        after(Duration::from_millis(600), cx);
        assert_eq!(
            one(cx, Role::Button, "What’s in Conductor")
                .node
                .is_expanded(),
            Some(true)
        );
        assert_eq!(
            one(cx, Role::CheckBox, "Lima").node.toggled(),
            Some(Toggled::True)
        );
        assert_eq!(
            one(cx, Role::CheckBox, "Lima").node.label(),
            Some("Lima 2h ago 3 not committed")
        );
        click(one(cx, Role::CheckBox, "Oslo").bounds.center(), cx);
        assert_eq!(last(&log), (strings(&["b"]), true));
        // The tiles' All, then the Worktrees'; a group of one has no All and None of its own.
        let all = found(cx, Role::Button, "All");
        assert_eq!(all.len(), 2);
        click(all[1].bounds.center(), cx);
        assert_eq!(last(&log), (strings(&["a", "b"]), true));
        // Another tile takes the panel over; Escape closes it.
        click(
            one(cx, Role::Button, "What’s in By hand").bounds.center(),
            cx,
        );
        assert_eq!(
            one(cx, Role::Button, "What’s in By hand")
                .node
                .is_expanded(),
            Some(true)
        );
        assert_eq!(
            one(cx, Role::Button, "What’s in Conductor")
                .node
                .is_expanded(),
            Some(false)
        );
        keys("escape", cx);
        assert_eq!(
            one(cx, Role::Button, "What’s in By hand")
                .node
                .is_expanded(),
            Some(false)
        );
    }

    #[test]
    fn opens_on_the_tile_asked_for_and_its_own_chevron_closes_it() {
        let (picked, log) = (Kept::default(), Log::default());
        let mut app = app();
        let cx = drawn(&picked, Some("hand"), &log, &mut app);
        assert!(!found(cx, Role::Heading, "Found").is_empty());
        let hand = one(cx, Role::Button, "What’s in By hand");
        assert_eq!(hand.node.is_expanded(), Some(true));
        click(hand.bounds.center(), cx);
        assert_eq!(
            one(cx, Role::Button, "What’s in By hand")
                .node
                .is_expanded(),
            Some(false)
        );
    }

    /// "says its words as given". Only the heading can be said another way from outside the words crate, whose
    /// patterns are its own.
    #[test]
    fn says_its_words_as_given() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let mut text = words().kit.setup.other_tools;
            text.heading = "Gefunden";
            let tools = OtherTools::new("tools", tiles(), Vec::<SharedString>::new()).text(text);
            div().w(px(720.)).child(tools).into_any_element()
        });
        assert!(!found(cx, Role::Heading, "Gefunden").is_empty());
    }

    fn ids(ids: &[&str]) -> Vec<SharedString> {
        ids.iter()
            .map(|id| SharedString::from((*id).to_owned()))
            .collect()
    }

    /// As many columns as tracks of 176px fit with their 8px gaps, and one at least; three before it is measured.
    #[test]
    fn counts_the_columns_that_fit() {
        assert_eq!(columns_of(0.), 3);
        assert_eq!(columns_of(720.), 3);
        assert_eq!(columns_of(728.), 4);
        assert_eq!(columns_of(360.), 2);
        assert_eq!(columns_of(359.), 1);
        assert_eq!(columns_of(100.), 1);
    }

    /// A panel folds shut where nothing is open any more or what is opens in another row; in the same row, the panel
    /// stays and its notch moves.
    #[test]
    fn a_chevron_opens_closes_and_takes_over() {
        let all = ids(&["a", "b", "c", "d"]);
        let (a, b, d) = (all[0].clone(), all[1].clone(), all[3].clone());
        assert_eq!(toggled(None, &a, &all, 3), (Some(a.clone()), None));
        assert_eq!(toggled(Some(&a), &a, &all, 3), (None, Some((0, a.clone()))));
        assert_eq!(toggled(Some(&a), &b, &all, 3), (Some(b), None));
        assert_eq!(
            toggled(Some(&a), &d, &all, 3),
            (Some(d), Some((0, a.clone())))
        );
    }

    #[test]
    fn says_whether_all_some_or_none_of_a_tool_is_picked() {
        let keys = ids(&["a", "b", "s"]);
        let picked = |picked: &[&str]| ids(picked).into_iter().collect::<HashSet<_>>();
        assert_eq!(state_of(&keys, &picked(&[])), (Taken::Off, 0));
        assert_eq!(state_of(&keys, &picked(&["a", "x"])), (Taken::Mixed, 1));
        assert_eq!(state_of(&keys, &picked(&["a", "b", "s"])), (Taken::On, 3));
    }

    /// An opened panel past the page's foot is brought into view, with the fold or, with less motion, at once; its row
    /// stays in view.
    #[test]
    fn an_opened_panel_at_the_foot_of_the_page_is_brought_into_view() {
        use gpui_kit::StatefulInteractiveElement as _;

        for reduced in [false, true] {
            let scroll = gpui_kit::ScrollHandle::new();
            let held = scroll.clone();
            let mut app = app();
            let cx = open(&mut app, move |_, _| {
                let tools = OtherTools::new("tools", tiles(), []);
                div()
                    .id("page")
                    .w(px(720.))
                    .h(px(340.))
                    .overflow_y_scroll()
                    .track_scroll(&held)
                    // As at the foot of New project: what is above it, to scroll off.
                    .child(div().h(px(200.)))
                    .child(Provide::new(Rc::new(Scroller(held.clone())), tools))
                    .into_any_element()
            });
            cx.update(|_, cx| cx.set_reduce_motion(reduced));
            after(Duration::from_millis(16), cx);
            let chevron = one(cx, Role::Button, "What’s in Conductor");
            click(chevron.bounds.center(), cx);
            for _ in 0..if reduced { 4 } else { 40 } {
                after(Duration::from_millis(16), cx);
            }
            let gone = -f32::from(scroll.offset().y);
            assert!(gone > 0., "reduced {reduced}: not scrolled");
            let row = one(cx, Role::Button, "Conductor").bounds.top();
            assert!(
                row >= scroll.bounds().top(),
                "reduced {reduced}: the row left"
            );
        }
    }
}
