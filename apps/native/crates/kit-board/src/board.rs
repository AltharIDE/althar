//! `board/Board`: the board, a lane each for what is up next, running, needs the person and settled, side by side
//! in a grid, each lane a [`BoardColumn`]: its head (its glyph, its name, a count where the number says more than its
//! cards, a sort and a fold), then its cards, or a box that says what will be there. A lane collapses to a rail the
//! person can open again; where the lanes don't fit the board's width, as many more as it takes collapse by
//! themselves (`rails_of`), never Needs you while something waits in it. A lane's dividers ([`board_divider`]) and its
//! empty box's words ([`board_empty`]) are here too; its list of rows is [`crate::board_list`].
//!
//! The board measures its width as it is drawn and makes its rails from the next frame. Its cards' moves between
//! places and lanes (ListMotion), and its columns easing to their new widths, aren't drawn. A rail's name runs down it
//! on the web (`writing-mode: vertical-rl`), which the engine doesn't draw. Focus moving to the fold that took a
//! lane's place is owed.

use std::rc::Rc;

use althar_kit::{
    aria::{Aria, AriaExt as _},
    css::{El, Module, State, el},
    forced::{self, Kind},
    foundations::{Icon, IconName, vocabulary::BoardLane},
    observe::Observe as _,
    primitives::{
        Align, ClickHandler, IconButton, IconButtonSize, LiveDot, Menu, MenuRadioGroup,
        MenuRadioItem, Placement, Pressable, Provide, provided,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, RenderOnce, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, canvas, div, prelude::FluentBuilder as _,
};
use serde::Deserialize;

use crate::BOARD;

/// A collapsed lane's width, in px: a rail.
pub const RAIL: f32 = 40.;
/// A lane's narrowest, in px, where the board's container doesn't set `--lane-min`.
const NARROWEST: f32 = 260.;
/// A lane's widest, in px.
const WIDEST: f32 = 460.;

/// Which lanes collapse first when the board runs out of room, after what's empty.
fn first(lane: BoardLane) -> u8 {
    match lane {
        BoardLane::Settled => 0,
        BoardLane::Next => 1,
        BoardLane::Running => 2,
        BoardLane::Yours => 3,
    }
}

/// The lanes the person collapsed and opened.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct BoardFolds {
    pub collapsed: Vec<BoardLane>,
    pub opened: Vec<BoardLane>,
}

/// A lane as the board counts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneCount {
    pub lane: BoardLane,
    pub count: u32,
    /// Whether it has anything to show, where that is more than its count says.
    pub filled: Option<bool>,
}

impl LaneCount {
    fn empty(&self) -> bool {
        !self.filled.unwrap_or(self.count > 0)
    }

    /// Needs you, while something waits in it: it can't be collapsed.
    fn held(&self) -> bool {
        self.lane == BoardLane::Yours && self.count > 0
    }
}

/// The lanes shown as rails: those the person collapsed, and, where the lanes don't fit `width` at `narrowest` each,
/// as many more as it takes, an empty lane first, then Settled, Up next and Running. Never Needs you while something
/// waits in it; never by itself a lane the person opened. A width not known yet (0) collapses nothing by itself.
pub fn rails_of(
    lanes: &[LaneCount],
    folds: &BoardFolds,
    width: f32,
    narrowest: f32,
) -> Vec<BoardLane> {
    let mut rails: Vec<BoardLane> = lanes
        .iter()
        .filter(|one| folds.collapsed.contains(&one.lane) && !one.held())
        .map(|one| one.lane)
        .collect();
    if width <= 0. {
        return rails;
    }
    let mut candidates: Vec<&LaneCount> = lanes
        .iter()
        .filter(|one| {
            !rails.contains(&one.lane) && !one.held() && !folds.opened.contains(&one.lane)
        })
        .collect();
    candidates.sort_by_key(|one| (!one.empty(), first(one.lane)));
    for one in candidates {
        let fits =
            (lanes.len() - rails.len()) as f32 * narrowest + rails.len() as f32 * RAIL <= width;
        if fits {
            break;
        }
        rails.push(one.lane);
    }
    rails
}

/// A lane folded or opened by the person: off the other list, and on its own.
fn chose(folds: &BoardFolds, lane: BoardLane, collapse: bool) -> BoardFolds {
    let without = |list: &[BoardLane]| {
        list.iter()
            .copied()
            .filter(|one| *one != lane)
            .collect::<Vec<_>>()
    };
    match collapse {
        true => BoardFolds {
            collapsed: [without(&folds.collapsed), vec![lane]].concat(),
            opened: without(&folds.opened),
        },
        false => BoardFolds {
            collapsed: without(&folds.collapsed),
            opened: [without(&folds.opened), vec![lane]].concat(),
        },
    }
}

/// What the board tells its lanes: which are rails, and how to fold one.
struct Folding {
    rails: Vec<BoardLane>,
    fold: Rc<dyn Fn(BoardLane, bool, &mut Window, &mut App)>,
}

/// What the board keeps: its folds where its caller doesn't keep them, and its width as last measured.
struct Kept {
    folds: BoardFolds,
    width: f32,
}

/// What hears a change of folds.
type OnFolds = Rc<dyn Fn(&BoardFolds, &mut Window, &mut App)>;

/// The board.
#[derive(IntoElement)]
pub struct Board {
    id: ElementId,
    label: SharedString,
    lanes: Vec<LaneCount>,
    children: Vec<AnyElement>,
    folds: Option<BoardFolds>,
    default_folds: BoardFolds,
    on_folds_change: Option<OnFolds>,
    narrowest: f32,
}

impl Board {
    /// A board named `label`, its lanes counted as `lanes` (one for each [`BoardColumn`] among `children`).
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        lanes: Vec<LaneCount>,
        children: impl IntoIterator<Item = AnyElement>,
    ) -> Board {
        Board {
            id: id.into(),
            label: label.into(),
            lanes,
            children: children.into_iter().collect(),
            folds: None,
            default_folds: BoardFolds::default(),
            on_folds_change: None,
            narrowest: NARROWEST,
        }
    }

    /// The lanes the person collapsed and opened, where the caller keeps them.
    pub fn folds(mut self, folds: BoardFolds) -> Board {
        self.folds = Some(folds);
        self
    }

    pub fn default_folds(mut self, folds: BoardFolds) -> Board {
        self.default_folds = folds;
        self
    }

    pub fn on_folds_change(
        mut self,
        on: impl Fn(&BoardFolds, &mut Window, &mut App) + 'static,
    ) -> Board {
        self.on_folds_change = Some(Rc::new(on));
        self
    }

    /// A lane's narrowest, as its container's `--lane-min` sets it.
    pub fn narrowest(mut self, narrowest: f32) -> Board {
        self.narrowest = narrowest;
        self
    }
}

impl RenderOnce for Board {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let defaults = self.default_folds.clone();
        let kept = window.use_keyed_state((self.id.clone(), "board"), cx, move |_, _| Kept {
            folds: defaults,
            width: 0.,
        });
        let (folds, width) = {
            let kept = kept.read(cx);
            (self.folds.clone().unwrap_or(kept.folds.clone()), kept.width)
        };
        let rails = rails_of(&self.lanes, &folds, width, self.narrowest);
        let controlled = self.folds.is_some();
        let fold: Rc<dyn Fn(BoardLane, bool, &mut Window, &mut App)> = {
            let (kept, folds, on) = (kept.clone(), folds.clone(), self.on_folds_change.clone());
            Rc::new(move |lane, collapse, window, cx| {
                let next = chose(&folds, lane, collapse);
                if !controlled {
                    kept.update(cx, |kept, _| kept.folds = next.clone());
                }
                if let Some(on) = &on {
                    on(&next, window, cx);
                }
                window.refresh();
            })
        };
        let columns = self
            .lanes
            .iter()
            .map(|one| match rails.contains(&one.lane) {
                true => format!("minmax({RAIL}px, {RAIL}px)"),
                false => format!("minmax(var(--lane-min, {NARROWEST}px), {WIDEST}px)"),
            })
            .collect::<Vec<_>>()
            .join(" ");
        let folding = Rc::new(Folding { rails, fold });
        // Its width, measured as it is drawn: a new one draws it again where it changes its rails.
        let measure = {
            let kept = kept.clone();
            canvas(
                move |bounds: Bounds<Pixels>, window, cx| {
                    let width = f32::from(bounds.size.width);
                    if (kept.read(cx).width - width).abs() > 0.5 {
                        kept.update(cx, |kept, _| kept.width = width);
                        window.refresh();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full()
        };
        el(&BOARD, "board")
            .tag("section")
            .when(!self.lanes.is_empty(), |board| {
                board.style("grid-template-columns", columns)
            })
            .on(div()
                .id(self.id.clone())
                .role(Role::Region)
                .aria_label(self.label))
            .observed()
            .children(self.children.into_iter().map(|child| {
                El::new()
                    .style("display", "contents")
                    .element(Provide::new(folding.clone(), child))
            }))
            .element(measure)
    }
}

/// A lane's glyph, before its name.
fn glyph(id: &ElementId, lane: BoardLane) -> El {
    match lane {
        BoardLane::Next => el(&BOARD, "ring").tag("span"),
        BoardLane::Running => El::new().element(LiveDot::new((id.clone(), "glyph"))),
        BoardLane::Yours => el(&BOARD, "you").tag("span"),
        BoardLane::Settled => el(&BOARD, "settledGlyph")
            .tag("svg")
            .styling(Icon::new(IconName::Check).size(11.)),
    }
}

fn lane_class(lane: BoardLane) -> &'static str {
    match lane {
        BoardLane::Next => "column next",
        BoardLane::Running => "column running",
        BoardLane::Yours => "column you",
        BoardLane::Settled => "column settled",
    }
}

/// One of a lane's shelves: what it shows, picked in its head.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LaneShelf {
    pub value: SharedString,
    pub label: SharedString,
    pub count: u32,
    #[serde(default)]
    pub icon: Option<IconName>,
}

/// One of the orders a lane can be sorted in.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LaneOrder {
    pub value: SharedString,
    pub label: SharedString,
}

/// What picks a shelf or an order: its value.
pub type Pick = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;

/// A lane's choice in its head: its label, its options, the one picked and what picks one.
pub struct LaneChoice<T> {
    pub label: SharedString,
    pub options: Vec<T>,
    pub value: SharedString,
    pub on_change: Pick,
}

/// One lane of the board.
#[derive(IntoElement)]
pub struct BoardColumn {
    id: ElementId,
    lane: BoardLane,
    count: u32,
    filled: Option<bool>,
    shelves: Option<LaneChoice<LaneShelf>>,
    order: Option<LaneChoice<LaneOrder>>,
    children: Vec<AnyElement>,
    lead: Option<AnyElement>,
    empty: Option<AnyElement>,
    empty_parts: Vec<El>,
    heading_level: usize,
}

impl BoardColumn {
    pub fn new(id: impl Into<ElementId>, lane: BoardLane, count: u32) -> BoardColumn {
        BoardColumn {
            id: id.into(),
            lane,
            count,
            filled: None,
            shelves: None,
            order: None,
            children: Vec::new(),
            lead: None,
            empty: None,
            empty_parts: Vec::new(),
            heading_level: 2,
        }
    }

    /// Whether it has anything to show, where that is more than its count says.
    pub fn filled(mut self, filled: bool) -> BoardColumn {
        self.filled = Some(filled);
        self
    }

    /// Two shelves in its head in place of its name (Settled: done, kept for later).
    pub fn shelves(mut self, shelves: LaneChoice<LaneShelf>) -> BoardColumn {
        self.shelves = Some(shelves);
        self
    }

    /// The orders it can be sorted in, as a menu in its head.
    pub fn order(mut self, order: LaneChoice<LaneOrder>) -> BoardColumn {
        self.order = Some(order);
        self
    }

    /// Its cards or rows.
    pub fn children(mut self, children: impl IntoIterator<Item = AnyElement>) -> BoardColumn {
        self.children = children.into_iter().collect();
        self
    }

    /// What leads its body, over its cards.
    pub fn lead(mut self, lead: impl IntoElement) -> BoardColumn {
        self.lead = Some(lead.into_any_element());
        self
    }

    /// What its box says while it is empty, in place of the lane's own words.
    pub fn empty(mut self, empty: impl IntoElement) -> BoardColumn {
        self.empty = Some(empty.into_any_element());
        self
    }

    /// What its box says while it is empty, as [`board_empty`]'s parts, which the box centres.
    pub fn empty_parts(mut self, parts: Vec<El>) -> BoardColumn {
        self.empty_parts = parts;
        self
    }

    pub fn heading_level(mut self, level: usize) -> BoardColumn {
        self.heading_level = level;
        self
    }
}

impl RenderOnce for BoardColumn {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = &words().kit.board.board;
        let names = &words().kit.foundations.board_lane;
        let (id, lane, count) = (self.id, self.lane, self.count);
        let filled = self.filled.unwrap_or(count > 0);
        let folding = provided::<Folding>();
        let rail = folding
            .as_ref()
            .is_some_and(|folding| folding.rails.contains(&lane));
        let held = lane == BoardLane::Yours && count > 0;
        let name: SharedString = match lane {
            BoardLane::Next => names.next,
            BoardLane::Running => names.running,
            BoardLane::Yours => names.you,
            BoardLane::Settled => names.settled,
        }
        .into();
        let fold = {
            let folding = folding.clone();
            move |collapse: bool, window: &mut Window, cx: &mut App| {
                if let Some(folding) = &folding
                    && !(collapse && held)
                {
                    (folding.fold)(lane, collapse, window, cx);
                }
            }
        };
        let heading = |classes: &'static str| {
            el(&BOARD, classes)
                .tag("h2")
                .on(div()
                    .id((id.clone(), "name"))
                    .role(Role::Heading)
                    .aria_level(self.heading_level)
                    .aria_label(name.clone()))
                .observed()
                .text(name.clone())
        };
        let section = |classes: &'static str| {
            el(&BOARD, lane_class(lane))
                .when(!classes.is_empty(), |column| column.class(&BOARD, classes))
                .tag("section")
                .attr("data-lane", lane.as_str())
                .on(div()
                    .id(id.clone())
                    .role(Role::Region)
                    .aria_label(name.clone()))
                .observed()
        };
        let count_class = if count == 0 { "count none" } else { "count" };
        if rail {
            let expand_name = text.expand(&name, count as f64);
            let (root, pointer) = Pressable {
                on_click: Some(
                    Rc::new(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        fold(false, window, cx)
                    }) as ClickHandler,
                ),
                expanded: Some(false),
                ..Pressable::new(
                    (id.clone(), "expand").into(),
                    expand_name.into(),
                    forced::take(Kind::new("button")),
                )
            }
            .build(window, cx);
            return section("collapsed")
                .child(el(&BOARD, "railGlyph").tag("span").child(glyph(&id, lane)))
                .child(el(&BOARD, count_class).tag("span").text(count.to_string()))
                .child(heading("title railName"))
                .child(
                    el(&BOARD, "expand")
                        .tag("button")
                        .attr("type", "button")
                        .attr("data-fold", "expand")
                        .attr("aria-expanded", "false")
                        .pointer(pointer)
                        .on(root)
                        .observed(),
                );
        }
        let shown_icon = self
            .shelves
            .as_ref()
            .and_then(|shelves| {
                shelves
                    .options
                    .iter()
                    .find(|one| one.value == shelves.value)
            })
            .and_then(|one| one.icon);
        let mut head = el(&BOARD, "head").tag("header").child(match shown_icon {
            Some(icon) => el(&BOARD, "settledGlyph")
                .tag("svg")
                .styling(Icon::new(icon).size(11.)),
            None => glyph(&id, lane),
        });
        match self.shelves {
            None => {
                head = head.child(heading("title")).when(
                    filled && matches!(lane, BoardLane::Yours | BoardLane::Settled),
                    |head| head.child(el(&BOARD, count_class).tag("span").text(count.to_string())),
                );
            }
            Some(shelves) => {
                let buttons: Vec<El> = shelves
                    .options
                    .iter()
                    .map(|one| {
                        let on = shelves.on_change.clone();
                        let value = one.value.clone();
                        let pressed = one.value == shelves.value;
                        let (root, pointer) = Pressable {
                            on_click: Some(Rc::new(
                                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                                    on(value.clone(), window, cx)
                                },
                            ) as ClickHandler),
                            pressed: Some(pressed),
                            ..Pressable::new(
                                (id.clone(), one.value.clone()).into(),
                                format!("{} {}", one.label, one.count).into(),
                                forced::take(Kind::new("button")),
                            )
                        }
                        .build(window, cx);
                        el(&BOARD, "shelf")
                            .tag("button")
                            .attr("type", "button")
                            .attr("aria-pressed", if pressed { "true" } else { "false" })
                            .pointer(pointer)
                            .on(root)
                            .observed()
                            .text(format!("{} ", one.label))
                            .child(
                                el(
                                    &BOARD,
                                    if one.count == 0 {
                                        "shelfCount none"
                                    } else {
                                        "shelfCount"
                                    },
                                )
                                .tag("span")
                                .text(one.count.to_string()),
                            )
                    })
                    .collect();
                // The lane keeps its name in the page's outline, out of sight as `VisuallyHidden` puts it.
                let hidden = El::new()
                    .tag("h2")
                    .style("position", "absolute")
                    .style("width", "1px")
                    .style("height", "1px")
                    .style("margin", "-1px")
                    .style("overflow", "hidden")
                    .style("white-space", "nowrap")
                    .on(div()
                        .id((id.clone(), "name"))
                        .role(Role::Heading)
                        .aria_level(self.heading_level)
                        .aria_label(name.clone()))
                    .observed()
                    .text(name.clone());
                head = head.child(hidden).child(
                    el(&BOARD, "shelves")
                        .tag("fieldset")
                        .on(div()
                            .id((id.clone(), "shelves"))
                            .role(Role::Group)
                            .aria_label(shelves.label.clone()))
                        .observed()
                        .children(buttons),
                );
            }
        }
        if let Some(order) = self.order.filter(|_| filled) {
            let sorted = order
                .options
                .first()
                .is_some_and(|first| first.value != order.value);
            let label = text.sort(&name);
            let on = order.on_change.clone();
            let mut group = MenuRadioGroup::new(order.label.clone(), order.value.clone())
                .on_change(move |value, window, cx| on(value, window, cx));
            group.extend(order.options.iter().map(|one| {
                MenuRadioItem::new(one.value.clone(), one.label.clone()).into_any_element()
            }));
            let mut menu = Menu::new(
                (id.clone(), "sort"),
                IconButton::new((id.clone(), "sort-button"), IconName::Sort, label)
                    .size(IconButtonSize::Small)
                    .tooltip(Some(Placement::Below))
                    .tooltip_align(Align::End),
                order.label,
            )
            .align(Align::End);
            menu.extend([group.into_any_element()]);
            head =
                head.child(el(&BOARD, if sorted { "sort sorted" } else { "sort" }).element(menu));
        }
        if folding.is_some() {
            let label = match held {
                true => text.stays.to_owned(),
                false => text.collapse(&name),
            };
            let fold = fold.clone();
            head = head.child(
                el(&BOARD, "collapse")
                    .attr("data-fold", "collapse")
                    .when(held, |wrap| wrap.attr("aria-disabled", "true"))
                    .element(
                        IconButton::new((id.clone(), "collapse"), IconName::ChevronL, label)
                            .size(IconButtonSize::Small)
                            .tooltip(Some(Placement::Below))
                            .tooltip_align(Align::End)
                            .expanded(true)
                            .disabled(held)
                            .on_click(move |_, window, cx| fold(true, window, cx)),
                    ),
            );
        }
        let empty_words = match lane {
            BoardLane::Next => text.empty.next,
            BoardLane::Running => text.empty.running,
            BoardLane::Yours => text.empty.you,
            BoardLane::Settled => text.empty.settled,
        };
        let body = el(&BOARD, "body")
            .when_some(self.lead, |body, lead| body.element(lead))
            .map(|body| match filled {
                true => self
                    .children
                    .into_iter()
                    .fold(body, |body, child| body.element(child)),
                false => body.child(match self.empty {
                    Some(empty) => el(&BOARD, "empty says").element(empty),
                    None if !self.empty_parts.is_empty() => {
                        el(&BOARD, "empty says").children(self.empty_parts)
                    }
                    None => {
                        board_empty(empty_words.title.into(), Some(empty_words.how.into()), None)
                            .into_iter()
                            .fold(el(&BOARD, "empty says"), |box_, part| box_.child(part))
                    }
                }),
            });
        section("").child(head).child(body)
    }
}

/// What an empty lane's box says: what will be there, how it comes, and a way to make it come.
pub fn board_empty(
    title: SharedString,
    how: Option<SharedString>,
    action: Option<AnyElement>,
) -> Vec<El> {
    let mut parts = vec![el(&BOARD, "emptyTitle").tag("p").text(title)];
    if let Some(how) = how {
        parts.push(el(&BOARD, "emptyHow").tag("p").text(how));
    }
    if let Some(action) = action {
        parts.push(el(&BOARD, "emptyAction").element(action));
    }
    parts
}

/// A quiet line between groups in a lane, naming the group under it; at its end, what to do with the group. `whole`
/// keeps its words whole where the lane is narrow, its end going under them, rather than cut.
pub fn board_divider(label: El, end: Option<AnyElement>, whole: bool) -> El {
    el(&BOARD, if whole { "divider whole" } else { "divider" })
        .tag("p")
        .child(
            el(&BOARD, "dividerLead")
                .tag("span")
                .child(label.class(&BOARD, "dividerLabel").tag("span")),
        )
        .when_some(end, |divider, end| {
            divider.child(el(&BOARD, "dividerEnd").tag("span").element(end))
        })
}

#[cfg(test)]
mod tests {
    use althar_kit::foundations::vocabulary::BoardLane;

    use super::{BoardFolds, LaneCount, RAIL, rails_of};

    fn lanes(counts: [u32; 4]) -> Vec<LaneCount> {
        [
            BoardLane::Next,
            BoardLane::Running,
            BoardLane::Yours,
            BoardLane::Settled,
        ]
        .into_iter()
        .zip(counts)
        .map(|(lane, count)| LaneCount {
            lane,
            count,
            filled: None,
        })
        .collect()
    }

    #[test]
    fn collapses_nothing_by_itself_where_the_lanes_fit_or_the_width_isnt_known() {
        let folds = BoardFolds::default();
        assert!(rails_of(&lanes([1, 1, 1, 1]), &folds, 4. * 260., 260.).is_empty());
        assert!(rails_of(&lanes([0, 0, 0, 0]), &folds, 0., 260.).is_empty());
    }

    #[test]
    fn collapses_an_empty_lane_first_then_settled_up_next_and_running_never_needs_you_while_it_waits()
     {
        let folds = BoardFolds::default();
        let rails = rails_of(&lanes([1, 1, 1, 0]), &folds, 3. * 260. + RAIL, 260.);
        assert_eq!(rails, [BoardLane::Settled]);
        let rails = rails_of(&lanes([1, 1, 1, 1]), &folds, 260. + 3. * RAIL, 260.);
        assert!(!rails.contains(&BoardLane::Yours));
        assert_eq!(rails.len(), 3);
    }

    #[test]
    fn keeps_what_the_person_folded_and_never_folds_what_they_opened() {
        let folds = BoardFolds {
            collapsed: vec![BoardLane::Running],
            opened: vec![BoardLane::Settled],
        };
        let rails = rails_of(&lanes([1, 1, 1, 0]), &folds, 2. * 260. + 2. * RAIL, 260.);
        assert!(rails.contains(&BoardLane::Running));
        assert!(!rails.contains(&BoardLane::Settled));
    }
}
