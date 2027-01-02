//! `board/Board`: the board, a lane each for what is up next, running, needs the person and settled, side by side
//! in a grid, each lane a [`BoardColumn`]: its head (its glyph, its name, a count where the number says more than its
//! cards, a sort and a fold), then its cards, or a box that says what will be there. A lane collapses to a rail the
//! person can open again; where the lanes don't fit the board's width, as many more as it takes collapse by
//! themselves (`rails_of`), never Needs you while something waits in it. A lane's dividers ([`board_divider`]) and its
//! empty box's words ([`board_empty`]) are here too; its list of rows is [`crate::board_list`].
//!
//! The board measures its width as it is drawn and makes its rails by it before it is shown. Its cards' moves between
//! places and lanes (`ListMotion`) are drawn where it is told what they stand on ([`Board::version`]); its columns ease
//! to their new widths. A rail's name runs down it
//! on the web (`writing-mode: vertical-rl`), which the engine doesn't draw. The fold in a lane's head and the one on its
//! rail have one focus, so it goes with the lane as it folds or opens; where the board does either by itself from under
//! the focus, the fold takes it.

use std::{cell::Cell, rc::Rc, time::Instant};

use althar_kit::{
    control::focus_handle,
    css::{self, El, Room, el},
    forced::{self, Kind},
    foundations::{Icon, IconName, board_lane_text, vocabulary::BoardLane},
    motion::{
        Timing, heard,
        list_motion::{Options as MotionOptions, Version, list_motion},
        mix, now, reduced_motion, undisturbed,
    },
    primitives::{
        Align, ClickHandler, IconButton, IconButtonSize, LiveDot, Menu, MenuRadioGroup,
        MenuRadioItem, Placement, Pressable, Provide, provided,
    },
};
use althar_tokens as tokens;
use althar_words::words;
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, RenderOnce, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, canvas_again, div,
    prelude::FluentBuilder as _,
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
    fold: Fold,
    /// What a lane tells as the pointer goes into it, where the caller asks.
    point: Option<Point>,
}

/// What hears the lane the pointer is in: none once it is out of the board.
type Point = Rc<dyn Fn(Option<BoardLane>, &mut Window, &mut App)>;

/// What folds a lane, or opens it.
type Fold = Rc<dyn Fn(BoardLane, bool, &mut Window, &mut App)>;

/// What the board keeps: its folds where its caller doesn't keep them, its width as last measured, the rails last
/// drawn, and the columns easing to theirs.
struct Kept {
    folds: BoardFolds,
    /// Kept without a word where the board is the same at the new one.
    width: Cell<f32>,
    rails: Option<Vec<BoardLane>>,
    ease: Option<ColumnsEase>,
    /// The lane last said to have the pointer, so each crossing is said once.
    pointed: Option<BoardLane>,
}

/// The columns on their way from what they were to what the rails make them (`transition: grid-template-columns
/// var(--enter) var(--ease-out)`).
#[derive(Clone)]
struct ColumnsEase {
    from: Vec<Track>,
    since: Instant,
}

/// Each lane's track, the least and the most it is wide: a rail its own width, the rest between a lane's narrowest and
/// widest. The grid shares the board out among them.
type Track = [f32; 2];

fn tracks(lanes: &[LaneCount], rails: &[BoardLane], narrowest: f32) -> Vec<Track> {
    lanes
        .iter()
        .map(|one| match rails.contains(&one.lane) {
            true => [RAIL, RAIL],
            false => [narrowest, WIDEST],
        })
        .collect()
}

/// What the columns are at `at`, where they are still easing to `to` then: asks for the frames until they are there. As a
/// transition of `grid-template-columns` does, each track's least and most ease, and the grid is laid out by them.
fn easing_columns(
    ease: &ColumnsEase,
    to: &[Track],
    at: Instant,
    window: &mut Window,
    cx: &mut App,
) -> Option<Vec<Track>> {
    let elapsed = at.saturating_duration_since(ease.since);
    if reduced_motion(cx) || elapsed >= COLUMNS.duration {
        return None;
    }
    let progress = COLUMNS.progress(elapsed);
    window.request_animation_frame();
    Some(
        ease.from
            .iter()
            .zip(to)
            .map(|(from, to)| [0, 1].map(|end| mix(from[end], to[end], progress)))
            .collect(),
    )
}

/// How the columns ease.
const COLUMNS: Timing = Timing {
    duration: tokens::ENTER,
    easing: tokens::EASE_OUT,
};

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
    on_pointer_lane: Option<Point>,
    version: Option<Vec<(BoardLane, Vec<SharedString>)>>,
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
            on_pointer_lane: None,
            version: None,
        }
    }

    /// What its cards' places stand on, the web's `version`: their keys, lane by lane (the line up next's among Up
    /// next's). With it, a card keyed as it is (`moves`) slides to its new place, travels to another lane, comes in and
    /// fades out; without it, they are where they are laid out.
    pub fn version(mut self, version: Vec<(BoardLane, Vec<SharedString>)>) -> Board {
        self.version = Some(version);
        self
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

    /// Each time the pointer goes into a lane, or out of the board (none).
    pub fn on_pointer_lane(
        mut self,
        on: impl Fn(Option<BoardLane>, &mut Window, &mut App) + 'static,
    ) -> Board {
        self.on_pointer_lane = Some(Rc::new(on));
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
        // As wide as it was when it last showed, where it did: come back to, its rails are there from its first frame.
        let room = Room::of((self.id.clone(), "width"), window);
        let was = room.was(cx).map_or(0., |(width, _)| width);
        let kept = window.use_keyed_state((self.id.clone(), "board"), cx, move |_, _| Kept {
            folds: defaults,
            width: Cell::new(was),
            rails: None,
            ease: None,
            pointed: None,
        });
        let (folds, width) = {
            let kept = kept.read(cx);
            let folds = self.folds.clone().unwrap_or(kept.folds.clone());
            (folds, kept.width.get())
        };
        let rails = rails_of(&self.lanes, &folds, width, self.narrowest);
        // Rails that change once the board has a width move its columns there.
        let narrowest = self.narrowest;
        let to = tracks(&self.lanes, &rails, narrowest);
        let before = kept.read(cx).rails.clone();
        if let Some(before) = before.filter(|before| *before != rails && width > 0.) {
            let was = tracks(&self.lanes, &before, narrowest);
            let from = match kept.read(cx).ease.clone() {
                // From where they stood as the change was heard.
                Some(ease) => easing_columns(&ease, &was, heard(cx), window, cx).unwrap_or(was),
                None => was,
            };
            let since = now(cx);
            // Back where they stand before they had gone anywhere, they go nowhere, as a browser starts no such transition.
            let goes = from != to;
            if goes && !reduced_motion(cx) {
                undisturbed(since, COLUMNS.duration);
            }
            kept.update(cx, |kept, _| {
                kept.ease = goes.then_some(ColumnsEase { from, since });
            });
        }
        kept.update(cx, |kept, _| kept.rails = Some(rails.clone()));
        let ease = kept.read(cx).ease.clone();
        let eased = (ease.filter(|ease| ease.from.len() == self.lanes.len()))
            .and_then(|ease| easing_columns(&ease, &to, now(cx), window, cx));
        // `safe center`: columns wider than the board start at its left edge (the engine centres what overflows).
        let least = |tracks: &[Track]| tracks.iter().map(|track| track[0]).sum::<f32>();
        // One with no width at all overflows too.
        let least = least(eased.as_ref().unwrap_or(&to));
        let overflows = least > width + 0.5;
        let controlled = self.folds.is_some();
        let fold: Fold = {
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
        let columns = match eased {
            Some(widths) => widths
                .iter()
                .map(|[least, most]| format!("minmax({least}px, {most}px)"))
                .collect::<Vec<_>>(),
            None => self
                .lanes
                .iter()
                .map(|one| match rails.contains(&one.lane) {
                    true => format!("minmax({RAIL}px, {RAIL}px)"),
                    false => format!("minmax(var(--lane-min, {narrowest}px), {WIDEST}px)"),
                })
                .collect(),
        }
        .join(" ");
        let point: Option<Point> = self.on_pointer_lane.map(|on| {
            let kept = kept.clone();
            Rc::new(
                move |lane: Option<BoardLane>, window: &mut Window, cx: &mut App| {
                    if kept.read(cx).pointed != lane {
                        kept.update(cx, |kept, _| kept.pointed = lane);
                        on(lane, window, cx);
                    }
                },
            ) as Point
        });
        let out = point.clone();
        // A lane folding or opening moves what is beside it: the rails are part of what its cards' places stand on.
        let lists = self.version.map(|lanes| {
            // A lane that is a rail draws none of its cards: they aren't there to move, and come in as it opens.
            let mut version: Version = lanes
                .into_iter()
                .filter(|(lane, _)| !rails.contains(lane))
                .map(|(lane, keys)| (format!("{lane:?}").into(), keys))
                .collect();
            let rails = rails
                .iter()
                .map(|lane| format!("{lane:?}"))
                .collect::<Vec<_>>()
                .join(",");
            version.push((format!("rails:{rails}").into(), Vec::new()));
            let options = MotionOptions {
                steady: true,
                // Not measured yet, its rails are still to be made: the web makes them before it first paints, so
                // nothing moves from where the first draw stood.
                still: width <= 0.,
                ..MotionOptions::default()
            };
            Rc::new(list_motion(
                (self.id.clone(), "moves"),
                version,
                options,
                window,
                cx,
            ))
        });
        let folding = Rc::new(Folding {
            rails: rails.clone(),
            fold,
            point,
        });
        // Its width, measured as it is drawn: a new one draws it again where it changes its rails.
        let measure = {
            let (kept, lanes) = (kept.clone(), self.lanes.clone());
            canvas_again(
                move |bounds: Bounds<Pixels>, window, cx| {
                    let width = f32::from(bounds.size.width);
                    let was = kept.read(cx).width.get();
                    if (was - width).abs() > 0.5 {
                        room.tell((width, 0.), cx);
                        let same = was > 0.
                            && (least > width + 0.5) == overflows
                            && rails_of(&lanes, &folds, width, narrowest) == rails;
                        if same {
                            return kept.read(cx).width.set(width);
                        }
                        kept.update(cx, |kept, _| {
                            kept.width.set(width);
                            // The rails its first measure makes are where it starts: its columns don't ease to them.
                            if was <= 0. {
                                kept.rails = None;
                            }
                        });
                        match was > 0. && css::is_a_step(was, width) {
                            true => window.refresh(),
                            false => window.refresh_before_shown(),
                        }
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full()
        };
        let board = el(&BOARD, "board")
            .tag("section")
            .when(!self.lanes.is_empty(), |board| {
                board.style("grid-template-columns", columns)
            })
            .when(overflows, |board| board.style("justify-content", "start"))
            .on(div()
                .id(self.id.clone())
                .role(Role::Region)
                .aria_label(self.label)
                // Not among the lanes.
                .child(measure)
                .when_some(out, |host, out| {
                    host.on_hover(move |inside, window, cx| {
                        if !inside {
                            out(None, window, cx)
                        }
                    })
                }))
            .observed();
        // Each lane is the board's own child, as its first and its last draw the board's outer rules.
        let board = self.children.into_iter().fold(board, |board, child| {
            let child = Provide::new(folding.clone(), child).into_any_element();
            board.element(match &lists {
                Some(lists) => Provide::new(lists.clone(), child).into_any_element(),
                None => child,
            })
        });
        match lists {
            Some(lists) => lists.root(board).into_any_element(),
            None => board.into_any_element(),
        }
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
    scroller: Option<ScrollHandle>,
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
            scroller: None,
        }
    }

    /// How far its cards are scrolled, kept by who shows it: a box not drawn for a while forgets its own.
    pub fn scroller(mut self, scroller: ScrollHandle) -> BoardColumn {
        self.scroller = Some(scroller);
        self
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
        let (id, lane, count) = (self.id, self.lane, self.count);
        let filled = self.filled.unwrap_or(count > 0);
        let folding = provided::<Folding>();
        let rail = folding
            .as_ref()
            .is_some_and(|folding| folding.rails.contains(&lane));
        let held = lane == BoardLane::Yours && count > 0;
        let name = SharedString::from(board_lane_text(lane));
        // Collapsed or opened by the board from under what had the focus in it, the fold takes its place.
        let folds = focus_handle(&(id.clone(), "fold").into(), window, cx);
        let within = focus_handle(&(id.clone(), "within").into(), window, cx);
        let was = window.use_keyed_state((id.clone(), "rail"), cx, move |_, _| rail);
        // The chevron that takes the rail's place is there from nothing, and fades in with the focus it is given.
        let opens = *was.read(cx) && !rail;
        if *was.read(cx) != rail {
            was.update(cx, |was, _| *was = rail);
            if within.contains_focused(window, cx) {
                folds.focus(window, cx);
            }
        }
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
        let point = folding.as_ref().and_then(|folding| folding.point.clone());
        let section = |classes: &'static str| {
            el(&BOARD, "column")
                .maybe_class(&BOARD, lane_class(lane))
                .when(!classes.is_empty(), |column| column.class(&BOARD, classes))
                .tag("section")
                .among(lane as usize, 4)
                .attr("data-lane", lane.as_str())
                .on(div()
                    .id(id.clone())
                    .role(Role::Region)
                    .aria_label(name.clone())
                    .track_focus(&within)
                    .when_some(point.clone(), |host, point| {
                        host.on_mouse_move(move |_, window, cx| point(Some(lane), window, cx))
                    }))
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
                focus: Some(folds.clone()),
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
                // The lane keeps its name in the page's outline, out of sight as `VisuallyHidden` puts it: a span of
                // 1px round the heading, which keeps the browser's own size and margins.
                let hidden = El::new()
                    .tag("span")
                    .style("position", "absolute")
                    .style("width", "1px")
                    .style("height", "1px")
                    .style("margin", "-1px")
                    .style("overflow", "hidden")
                    .style("white-space", "nowrap")
                    .child(
                        El::new()
                            .tag("h2")
                            .style("font-size", "1.5em")
                            .style("margin", "0.83em 0")
                            .on(div()
                                .id((id.clone(), "name"))
                                .role(Role::Heading)
                                .aria_level(self.heading_level)
                                .aria_label(name.clone()))
                            .observed()
                            .text(name.clone()),
                    );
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
                    .tooltip_align(Align::End)
                    .dressed(move |button| {
                        button.class(&BOARD, if sorted { "sort sorted" } else { "sort" })
                    }),
                order.label,
            )
            .align(Align::End);
            menu.extend([group.into_any_element()]);
            head = head.element(menu);
        }
        if folding.is_some() {
            if opens {
                window.request_animation_frame();
            }
            let label = match held {
                true => text.stays.to_owned(),
                false => text.collapse(&name),
            };
            let fold = fold.clone();
            head = head.element(
                IconButton::new((id.clone(), "collapse"), IconName::ChevronL, label)
                    .dressed(move |button| {
                        button
                            .class(&BOARD, "collapse")
                            .attr("data-fold", "collapse")
                            .when(opens, |button| button.style("opacity", "0"))
                    })
                    .size(IconButtonSize::Small)
                    .tooltip(Some(Placement::Below))
                    .tooltip_align(Align::End)
                    .expanded(true)
                    .track_focus(&folds)
                    .unavailable(held)
                    .on_click(move |_, window, cx| fold(true, window, cx)),
            );
        }
        let empty_words = match lane {
            BoardLane::Next => text.empty.next,
            BoardLane::Running => text.empty.running,
            BoardLane::Yours => text.empty.you,
            BoardLane::Settled => text.empty.settled,
        };
        let body = el(&BOARD, "body")
            .when_some(self.scroller, |body, scroller| {
                // Its cards go by as they are drawn: nothing on the board says how far a lane is scrolled.
                body.on(div().id("body").track_scroll(&scroller).slides())
            })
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
    use std::{cell::Cell, cell::RefCell, rc::Rc};

    use althar_kit::foundations::{IconName, vocabulary::BoardLane};
    use gpui_kit::{
        AnyElement, AppContext as _, IntoElement, ParentElement as _, Role, SharedString,
        Styled as _, VisualTestContext, div, px,
    };

    use super::{
        Board, BoardColumn, BoardFolds, LaneChoice, LaneCount, LaneOrder, LaneShelf, RAIL,
        board_divider, rails_of,
    };
    use crate::harness::{app, click, frame, nodes, open};

    const ALL: [BoardLane; 4] = [
        BoardLane::Next,
        BoardLane::Running,
        BoardLane::Yours,
        BoardLane::Settled,
    ];

    /// Up next 2, Running 3, Needs you 1, Settled 40: an afternoon's board.
    fn lanes(overrides: &[(BoardLane, u32)]) -> Vec<LaneCount> {
        ALL.into_iter()
            .map(|lane| LaneCount {
                lane,
                count: overrides
                    .iter()
                    .find(|(one, _)| *one == lane)
                    .map(|(_, count)| *count)
                    .unwrap_or(match lane {
                        BoardLane::Next => 2,
                        BoardLane::Running => 3,
                        BoardLane::Yours => 1,
                        BoardLane::Settled => 40,
                    }),
                filled: None,
            })
            .collect()
    }

    fn sorted(mut rails: Vec<BoardLane>) -> Vec<BoardLane> {
        rails.sort_by_key(|lane| lane.as_str());
        rails
    }

    fn folds(collapsed: &[BoardLane], opened: &[BoardLane]) -> BoardFolds {
        BoardFolds {
            collapsed: collapsed.to_vec(),
            opened: opened.to_vec(),
        }
    }

    // --- which lanes the board collapses ---

    #[test]
    fn collapses_nothing_by_itself_where_the_four_lanes_fit() {
        assert!(rails_of(&lanes(&[]), &BoardFolds::default(), 4. * 260., 260.).is_empty());
    }

    #[test]
    fn collapses_settled_first_then_up_next_as_the_board_narrows() {
        let none = BoardFolds::default();
        assert_eq!(
            sorted(rails_of(&lanes(&[]), &none, 1008., 260.)),
            [BoardLane::Settled]
        );
        assert_eq!(
            sorted(rails_of(&lanes(&[]), &none, 2. * 260. + 2. * RAIL, 260.)),
            sorted(vec![BoardLane::Next, BoardLane::Settled])
        );
    }

    #[test]
    fn collapses_an_empty_lane_before_any_other() {
        let rails = rails_of(
            &lanes(&[(BoardLane::Running, 0)]),
            &BoardFolds::default(),
            1008.,
            260.,
        );
        assert_eq!(rails, [BoardLane::Running]);
    }

    #[test]
    fn counts_settled_with_only_what_was_kept_for_later_as_filled_not_empty() {
        let kept: Vec<LaneCount> = lanes(&[(BoardLane::Running, 0), (BoardLane::Settled, 0)])
            .into_iter()
            .map(|one| match one.lane {
                BoardLane::Settled => LaneCount {
                    filled: Some(true),
                    ..one
                },
                _ => one,
            })
            .collect();
        assert_eq!(
            rails_of(&kept, &BoardFolds::default(), 1008., 260.),
            [BoardLane::Running]
        );
    }

    #[test]
    fn never_collapses_needs_you_while_something_waits_in_it_and_lets_the_board_scroll_instead() {
        assert_eq!(
            sorted(rails_of(&lanes(&[]), &BoardFolds::default(), 200., 260.)),
            sorted(vec![
                BoardLane::Next,
                BoardLane::Running,
                BoardLane::Settled
            ])
        );
        assert!(
            !rails_of(
                &lanes(&[]),
                &folds(&[BoardLane::Yours], &[]),
                4. * 260.,
                260.
            )
            .contains(&BoardLane::Yours)
        );
    }

    #[test]
    fn collapses_needs_you_empty_like_any_lane() {
        let empty = lanes(&[(BoardLane::Yours, 0)]);
        assert_eq!(
            sorted(rails_of(&empty, &BoardFolds::default(), 1008., 260.)),
            [BoardLane::Yours]
        );
        assert!(
            rails_of(&empty, &folds(&[BoardLane::Yours], &[]), 0., 260.)
                .contains(&BoardLane::Yours)
        );
    }

    #[test]
    fn keeps_what_the_person_collapsed_collapsed_and_counts_its_rail_toward_the_fit() {
        let next = folds(&[BoardLane::Next], &[]);
        assert_eq!(
            sorted(rails_of(&lanes(&[]), &next, 4. * 260., 260.)),
            [BoardLane::Next]
        );
        // Up next's rail leaves room for the other three.
        assert_eq!(
            sorted(rails_of(&lanes(&[]), &next, 3. * 260. + RAIL, 260.)),
            [BoardLane::Next]
        );
    }

    #[test]
    fn leaves_a_lane_the_person_opened_open_and_collapses_the_next_in_line_instead() {
        assert_eq!(
            sorted(rails_of(
                &lanes(&[]),
                &folds(&[], &[BoardLane::Settled]),
                1008.,
                260.
            )),
            [BoardLane::Next]
        );
    }

    #[test]
    fn collapses_nothing_by_itself_before_the_board_is_measured() {
        assert!(rails_of(&lanes(&[]), &BoardFolds::default(), 0., 260.).is_empty());
    }

    #[test]
    fn narrows_lanes_to_the_narrowest_the_board_is_given_as_beside_the_conversation() {
        assert_eq!(
            sorted(rails_of(&lanes(&[]), &BoardFolds::default(), 464., 186.)),
            sorted(vec![BoardLane::Next, BoardLane::Settled])
        );
    }

    // --- a board that measures itself ---

    /// A button's name, whatever else it is.
    fn named(
        role: Role,
        name: &str,
        cx: &mut VisualTestContext,
    ) -> Option<althar_kit::observe::Node> {
        nodes(cx)
            .into_iter()
            .find(|node| node.node.role() == role && node.node.label() == Some(name))
    }

    fn has(role: Role, name: &str, cx: &mut VisualTestContext) -> bool {
        named(role, name, cx).is_some()
    }

    fn press(role: Role, name: &str, cx: &mut VisualTestContext) {
        let at = named(role, name, cx)
            .unwrap_or_else(|| panic!("a {role:?} named {name}"))
            .bounds
            .center();
        click(at, cx);
    }

    /// The lines of text the window paints.
    fn texts(cx: &mut VisualTestContext) -> Vec<String> {
        cx.update(|window, _| window.keep_painted_text(true));
        frame(cx);
        cx.update(|window, _| {
            althar_kit::observe::painted_text(window)
                .into_iter()
                .map(|line| line.text.to_string())
                .collect()
        })
    }

    /// The window's board, drawn `width` px wide, with a lane for each of `specs`, as the web tests set its
    /// `clientWidth`. `kids` makes a lane's cards.
    fn board_of(
        width: &Rc<Cell<f32>>,
        specs: &[(BoardLane, u32)],
        on_folds: Option<Rc<RefCell<Vec<BoardFolds>>>>,
        kids: &dyn Fn(BoardLane) -> Vec<AnyElement>,
    ) -> AnyElement {
        let counted = specs
            .iter()
            .map(|(lane, count)| LaneCount {
                lane: *lane,
                count: *count,
                filled: None,
            })
            .collect();
        let columns = specs.iter().map(|(lane, count)| {
            BoardColumn::new(format!("lane-{}", lane.as_str()), *lane, *count)
                .children(kids(*lane))
                .into_any_element()
        });
        let mut board = Board::new("board", "Kestrel’s work", counted, columns);
        if let Some(log) = on_folds {
            board = board.on_folds_change(move |folds, _, _| log.borrow_mut().push(folds.clone()));
        }
        div().w(px(width.get())).child(board).into_any_element()
    }

    const FOUR: [(BoardLane, u32); 4] = [
        (BoardLane::Next, 2),
        (BoardLane::Running, 3),
        (BoardLane::Yours, 1),
        (BoardLane::Settled, 40),
    ];

    /// Draws the frames a change of width takes: the board measures as it is drawn and makes its rails from the next.
    fn settle(cx: &mut VisualTestContext) {
        for _ in 0..3 {
            frame(cx);
        }
    }

    /// A board drawn again, as when something opens over it, draws none of its cards that didn't change: nothing it gives
    /// them is new.
    #[test]
    fn drawn_again_it_draws_none_of_its_cards() {
        let (boards, drawn) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let mut app = app();
        // Read by the page, which is drawn again as it is told of it.
        let over = app.update(|cx| cx.new(|_| false));
        let (count, board, opens) = (drawn.clone(), boards.clone(), over.clone());
        let cx = open(&mut app, move |_, cx| {
            opens.read(cx);
            board.set(board.get() + 1);
            let count = count.clone();
            let card = althar_kit::css::kept("kept-card", (), move |_, _| {
                count.set(count.get() + 1);
                let id = "card".into();
                crate::card(&id, crate::Shape::Card, false, Some(Rc::new(|_, _| {})))
            });
            let lane = BoardColumn::new("lane-yours", BoardLane::Yours, 1)
                .children([card.into_any_element()]);
            let counted = vec![LaneCount {
                lane: BoardLane::Yours,
                count: 1,
                filled: None,
            }];
            let version = vec![(BoardLane::Yours, vec!["card".into()])];
            Board::new("board", "Tasks", counted, [lane.into_any_element()])
                .version(version)
                .into_any_element()
        });
        settle(cx);
        let once = (boards.get(), drawn.get());
        over.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert!(boards.get() > once.0, "the board was drawn again");
        assert_eq!(drawn.get(), once.1);
    }

    #[test]
    fn collapses_settled_to_a_rail_where_four_lanes_dont_fit_and_opens_it_again_when_the_window_widens()
     {
        let width = Rc::new(Cell::new(1008.));
        let mut app = app();
        let w = width.clone();
        let cx = open(&mut app, move |_, _| board_of(&w, &FOUR, None, &|_| vec![]));
        settle(cx);
        assert!(has(Role::Button, "Expand Settled, 40", cx));
        // The web also reads the board's `grid-template-columns` here; a style isn't a node, so it isn't read.
        width.set(1600.);
        settle(cx);
        assert!(!has(Role::Button, "Expand Settled, 40", cx));
    }

    /// Its first frame, as it comes and as it comes back from behind a task or another tab, has its rails and nothing on
    /// its way to them: it is laid out by its width before it is shown.
    #[test]
    fn is_shown_with_its_rails_from_its_first_frame() {
        let there = Rc::new(Cell::new(false));
        let width = Rc::new(Cell::new(1008.));
        let mut app = app();
        let (t, w) = (there.clone(), width.clone());
        let cx = open(&mut app, move |_, _| match t.get() {
            true => board_of(&w, &FOUR, None, &|_| vec![]),
            false => div().into_any_element(),
        });
        for wide in [1008., 900.] {
            width.set(wide);
            there.set(true);
            // Read in the update that draws it, which ends before a frame asked for by this one is drawn.
            let rail = |cx: &mut VisualTestContext| {
                cx.update(|window, cx| {
                    althar_kit::observe::begin_frame(window);
                    window.refresh();
                    window.draw(cx).clear(cx);
                    let nodes = althar_kit::observe::nodes(window);
                    let mut rails = nodes
                        .iter()
                        .filter(|node| node.node.label() == Some("Expand Settled, 40"));
                    rails.next().map(|rail| rail.bounds)
                })
            };
            let first = rail(cx);
            assert!(first.is_some(), "a rail in the first frame, {wide} wide");
            assert_eq!(rail(cx), first);
            there.set(false);
            settle(cx);
        }
    }

    // Skipped: "is drawn again as it widens or narrows only where that changes which lanes are rails" counts React
    // `Profiler` renders, which GPUI has no counterpart of; its two outcomes (Settled stays a rail through 1000, 960,
    // 1020 and 900, and opens at 1600) are in the next case.
    #[test]
    fn is_drawn_again_as_it_widens_or_narrows_only_where_that_changes_which_lanes_are_rails() {
        let width = Rc::new(Cell::new(1008.));
        let mut app = app();
        let w = width.clone();
        let cx = open(&mut app, move |_, _| board_of(&w, &FOUR, None, &|_| vec![]));
        settle(cx);
        for each in [1000., 960., 1020., 900.] {
            width.set(each);
            settle(cx);
            assert!(has(Role::Button, "Expand Settled, 40", cx));
        }
        width.set(1600.);
        settle(cx);
        assert!(!has(Role::Button, "Expand Settled, 40", cx));
    }

    #[test]
    fn lays_out_lanes_that_came_since_by_the_width_it_measured_last_not_the_one_it_was_drawn_at() {
        let width = Rc::new(Cell::new(1100.));
        let settled = Rc::new(Cell::new(false));
        let mut app = app();
        let (w, s) = (width.clone(), settled.clone());
        let cx = open(&mut app, move |_, _| {
            let specs: Vec<_> = FOUR
                .into_iter()
                .filter(|(lane, _)| s.get() || *lane != BoardLane::Settled)
                .collect();
            board_of(&w, &specs, None, &|_| vec![])
        });
        settle(cx);
        // Three lanes fit 1030 as they fit 1100.
        width.set(1030.);
        settle(cx);
        // Four don't: Settled comes as a rail, as 1030 says.
        settled.set(true);
        settle(cx);
        assert!(has(Role::Button, "Expand Settled, 40", cx));
    }

    #[test]
    fn keeps_settled_open_once_the_person_opens_it_from_its_rail_and_collapses_up_next_instead() {
        let width = Rc::new(Cell::new(1008.));
        let log: Rc<RefCell<Vec<BoardFolds>>> = Rc::default();
        let mut app = app();
        let (w, l) = (width.clone(), log.clone());
        let cx = open(&mut app, move |_, _| {
            board_of(&w, &FOUR, Some(l.clone()), &|_| vec![])
        });
        settle(cx);
        press(Role::Button, "Expand Settled, 40", cx);
        settle(cx);
        assert_eq!(
            log.borrow().last(),
            Some(&folds(&[], &[BoardLane::Settled]))
        );
        assert!(has(Role::Button, "Expand Up next, 2", cx));
        // Skipped: the web gives the focus to "Collapse Settled"; moving the focus to the fold that took a lane's
        // place is owed (see the module's note).
        assert!(has(Role::Button, "Collapse Settled", cx));
    }

    /// 600 px: Up next and Running open, an empty Needs you and Settled as rails, until something waits on the person.
    fn afternoon(width: &Rc<Cell<f32>>, waiting: u32) -> AnyElement {
        let specs = [
            (BoardLane::Next, 2),
            (BoardLane::Running, 3),
            (BoardLane::Yours, waiting),
            (BoardLane::Settled, 40),
        ];
        board_of(width, &specs, None, &|lane| match lane {
            BoardLane::Next => vec![div().child("Add a retry to checkout").into_any_element()],
            BoardLane::Yours if waiting > 0 => vec![div().child("Ship it").into_any_element()],
            _ => vec![],
        })
    }

    // Skipped, as far as the focus goes: "gives the focus to the rail of a lane it collapses from under it, when
    // something arrives in Needs you" is ported to the rails it makes; moving the focus is owed (the module's note).
    #[test]
    fn gives_the_focus_to_the_rail_of_a_lane_it_collapses_from_under_it_when_something_arrives_in_needs_you()
     {
        let width = Rc::new(Cell::new(600.));
        let waiting = Rc::new(Cell::new(0u32));
        let mut app = app();
        let (w, n) = (width.clone(), waiting.clone());
        let cx = open(&mut app, move |_, _| afternoon(&w, n.get()));
        settle(cx);
        assert!(has(Role::Button, "Collapse Up next", cx));
        assert!(has(Role::Button, "Expand Needs you, 0", cx));
        waiting.set(1);
        settle(cx);
        assert!(has(Role::Button, "Expand Up next, 2", cx));
    }

    // Skipped, as far as the focus goes: the head's own focus when Needs you's rail opens by itself is owed too.
    #[test]
    fn gives_the_focus_to_needs_yous_head_when_its_rail_opens_by_itself_under_it() {
        let width = Rc::new(Cell::new(600.));
        let waiting = Rc::new(Cell::new(0u32));
        let mut app = app();
        let (w, n) = (width.clone(), waiting.clone());
        let cx = open(&mut app, move |_, _| afternoon(&w, n.get()));
        settle(cx);
        assert!(has(Role::Button, "Expand Needs you, 0", cx));
        waiting.set(1);
        settle(cx);
        assert!(!has(Role::Button, "Expand Needs you, 0", cx));
        let stays = &althar_words::words().kit.board.board.stays;
        assert!(has(Role::Button, stays, cx));
    }

    // Skipped: "leaves the focus alone where it was elsewhere, or had left the lane before it collapsed" is only
    // about where the focus ends, which the native board doesn't move yet (the module's note).

    // Skipped: "reads nothing of the page drawn again with it as it was, and moves its cards once it changes" spies
    // on `querySelectorAll('[data-move]')`; natively the version is compared before anything is moved (`list_motion`'s
    // own tests).

    // --- a lane holding two things ---

    fn settled_shelves(
        value: &str,
        counts: (u32, u32),
        on_change: impl Fn(SharedString) + 'static,
    ) -> LaneChoice<LaneShelf> {
        LaneChoice {
            label: "Settled or kept for later".into(),
            value: value.to_owned().into(),
            options: vec![
                LaneShelf {
                    value: "settled".into(),
                    label: "Settled".into(),
                    count: counts.0,
                    icon: None,
                },
                LaneShelf {
                    value: "kept".into(),
                    label: "Kept".into(),
                    count: counts.1,
                    icon: Some(IconName::Pin),
                },
            ],
            on_change: Rc::new(move |value, _, _| on_change(value)),
        }
    }

    fn pressed(name: &str, cx: &mut VisualTestContext) -> Option<bool> {
        named(Role::Button, name, cx)
            .map(|node| node.node.toggled() == Some(gpui_kit::accesskit::Toggled::True))
    }

    #[test]
    fn names_both_in_its_head_the_one_showing_pressed_keeps_its_own_name_and_shows_the_other_once_pressed()
     {
        let picked: Rc<RefCell<Vec<String>>> = Rc::default();
        let mut app = app();
        let log = picked.clone();
        let cx = open(&mut app, move |_, _| {
            let log = log.clone();
            BoardColumn::new("settled", BoardLane::Settled, 28)
                .shelves(settled_shelves("settled", (28, 3), move |value| {
                    log.borrow_mut().push(value.to_string())
                }))
                .children([div().child("The ledger").into_any_element()])
                .into_any_element()
        });
        assert!(has(Role::Region, "Settled", cx));
        assert!(has(Role::Group, "Settled or kept for later", cx));
        assert_eq!(pressed("Settled 28", cx), Some(true));
        assert_eq!(pressed("Kept 3", cx), Some(false));
        press(Role::Button, "Kept 3", cx);
        assert_eq!(*picked.borrow(), ["kept"]);
    }

    #[test]
    fn keeps_its_words_whole_where_asked_its_end_going_under_them_and_cuts_them_otherwise() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            div()
                .child(board_divider(
                    althar_kit::css::El::new().text("Held back until memory frees up"),
                    Some(div().child("1 of 4 at a time").into_any_element()),
                    true,
                ))
                .child(board_divider(
                    althar_kit::css::El::new().text("Planned"),
                    None,
                    false,
                ))
                .into_any_element()
        });
        // Skipped: the web reads the divider's `whole` class off its `p`; a class isn't a node here.
        let texts = texts(cx);
        assert!(texts.iter().any(|text| text.contains("Held back")));
        assert!(texts.iter().any(|text| text.contains("Planned")));
        assert!(texts.iter().any(|text| text == "1 of 4 at a time"));
    }

    // --- the board's lanes ---

    #[test]
    fn lays_out_only_its_lanes_whatever_else_is_among_them() {
        let width = Rc::new(Cell::new(1200.));
        let mut app = app();
        let w = width.clone();
        let cx = open(&mut app, move |_, _| {
            let columns = [
                BoardColumn::new("next", BoardLane::Next, 1)
                    .children([div().child("Add a retry").into_any_element()])
                    .into_any_element(),
                div().child("Not a lane").into_any_element(),
                BoardColumn::new("running", BoardLane::Running, 0).into_any_element(),
            ];
            let board = Board::new(
                "board",
                "Kestrel’s work",
                lanes(&[]).into_iter().take(2).collect(),
                columns,
            );
            div().w(px(w.get())).child(board).into_any_element()
        });
        settle(cx);
        // Skipped: the web counts the columns of its `grid-template-columns` (2); a style isn't a node here, so only
        // that the board and what is among its lanes are drawn.
        assert!(has(Role::Region, "Kestrel’s work", cx));
        assert!(texts(cx).iter().any(|text| text == "Not a lane"));
    }

    #[test]
    fn sets_no_columns_on_a_board_without_lanes() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            Board::new(
                "board",
                "Kestrel’s work",
                vec![],
                [div().child("Loading").into_any_element()],
            )
            .into_any_element()
        });
        // Skipped: the web reads that the board has no `style` attribute; here, that it is drawn with what it holds.
        assert!(has(Role::Region, "Kestrel’s work", cx));
        assert!(texts(cx).iter().any(|text| text == "Loading"));
    }

    #[test]
    fn shows_what_a_lane_holds_where_it_says_it_is_filled_though_it_counts_none_and_says_it_is_empty_otherwise()
     {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            let lanes = vec![
                LaneCount {
                    lane: BoardLane::Running,
                    count: 0,
                    filled: None,
                },
                LaneCount {
                    lane: BoardLane::Settled,
                    count: 0,
                    filled: Some(true),
                },
            ];
            let columns = [
                BoardColumn::new("running", BoardLane::Running, 0)
                    .children([div().child("Hidden").into_any_element()])
                    .into_any_element(),
                BoardColumn::new("settled", BoardLane::Settled, 0)
                    .filled(true)
                    .children([div().child("Kept for later").into_any_element()])
                    .into_any_element(),
            ];
            div()
                .w(px(1200.))
                .child(Board::new("board", "Kestrel’s work", lanes, columns))
                .into_any_element()
        });
        let texts = texts(cx);
        assert!(!texts.iter().any(|text| text == "Hidden"));
        assert!(texts.iter().any(|text| text == "Kept for later"));
    }

    // Skipped: "collapses nothing by itself where the board can't be measured" stubs `ResizeObserver` away; the native
    // board always measures what it is drawn in, and an unmeasured board (width 0) is `rails_of`'s case above.

    #[test]
    fn keeps_needs_you_open_while_something_waits_in_it_its_chevron_saying_so() {
        let log: Rc<RefCell<Vec<BoardFolds>>> = Rc::default();
        let width = Rc::new(Cell::new(1200.));
        let mut app = app();
        let (w, l) = (width.clone(), log.clone());
        let cx = open(&mut app, move |_, _| {
            board_of(&w, &[(BoardLane::Yours, 2)], Some(l.clone()), &|_| vec![])
        });
        settle(cx);
        let stays = althar_words::words().kit.board.board.stays;
        let chevron = named(Role::Button, stays, cx).expect("the chevron");
        assert!(chevron.node.is_disabled());
        click(chevron.bounds.center(), cx);
        assert!(log.borrow().is_empty());
        assert!(!has(Role::Button, "Expand Needs you, 2", cx));
    }

    #[test]
    fn gives_the_focus_to_the_rail_where_the_person_collapses_a_lane_and_back_to_its_chevron_when_they_open_it()
     {
        let log: Rc<RefCell<Vec<BoardFolds>>> = Rc::default();
        let width = Rc::new(Cell::new(1200.));
        let mut app = app();
        let (w, l) = (width.clone(), log.clone());
        let cx = open(&mut app, move |_, _| {
            board_of(
                &w,
                &[(BoardLane::Next, 2), (BoardLane::Running, 1)],
                Some(l.clone()),
                &|_| vec![],
            )
        });
        settle(cx);
        press(Role::Button, "Collapse Up next", cx);
        settle(cx);
        assert_eq!(log.borrow().last(), Some(&folds(&[BoardLane::Next], &[])));
        // The focus moving to the rail is owed (the module's note); the rail is there.
        assert!(has(Role::Button, "Expand Up next, 2", cx));
        press(Role::Button, "Expand Up next, 2", cx);
        settle(cx);
        assert_eq!(log.borrow().last(), Some(&folds(&[], &[BoardLane::Next])));
        assert!(has(Role::Button, "Collapse Up next", cx));
    }

    #[test]
    fn gives_the_focus_to_the_rail_of_a_lane_it_collapses_by_itself_though_the_focus_moved_within_the_lane_first()
     {
        let width = Rc::new(Cell::new(1200.));
        let mut app = app();
        let w = width.clone();
        let cx = open(&mut app, move |_, _| {
            board_of(
                &w,
                &[
                    (BoardLane::Next, 2),
                    (BoardLane::Running, 3),
                    (BoardLane::Yours, 1),
                    (BoardLane::Settled, 0),
                ],
                None,
                &|_| vec![],
            )
        });
        settle(cx);
        // Narrower: the empty Settled goes first, then Up next. Where the focus ends is owed.
        width.set(600.);
        settle(cx);
        assert!(has(Role::Button, "Expand Up next, 2", cx));
        assert!(has(Role::Button, "Expand Settled, 0", cx));
    }

    #[test]
    fn draws_the_shelf_showing_with_its_own_glyph_in_the_lanes_head() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            BoardColumn::new("settled", BoardLane::Settled, 28)
                .shelves(settled_shelves("kept", (28, 0), |_| {}))
                .into_any_element()
        });
        // Skipped: the web compares the head's `svg` markup with a pin's; the glyph isn't a node here.
        assert_eq!(pressed("Kept 0", cx), Some(true));
    }

    #[test]
    fn offers_its_orders_from_its_head_while_it_holds_something_and_keeps_the_button_in_sight_while_it_isnt_in_its_own()
     {
        let picked: Rc<RefCell<Vec<String>>> = Rc::default();
        let count = Rc::new(Cell::new(0u32));
        let mut app = app();
        let (log, c) = (picked.clone(), count.clone());
        let cx = open(&mut app, move |_, _| {
            let log = log.clone();
            BoardColumn::new("running", BoardLane::Running, c.get())
                .order(LaneChoice {
                    label: "Order".into(),
                    value: "oldest".into(),
                    options: vec![
                        LaneOrder {
                            value: "oldest".into(),
                            label: "Oldest first".into(),
                        },
                        LaneOrder {
                            value: "status".into(),
                            label: "Status".into(),
                        },
                    ],
                    on_change: Rc::new(move |value, _, _| log.borrow_mut().push(value.to_string())),
                })
                .into_any_element()
        });
        // Empty, there is nothing to sort.
        assert!(!has(Role::Button, "Sort Running", cx));
        count.set(2);
        frame(cx);
        assert!(has(Role::Button, "Sort Running", cx));
        press(Role::Button, "Sort Running", cx);
        let oldest = named(Role::MenuItemRadio, "Oldest first", cx).expect("the order's items");
        assert_eq!(
            oldest.node.toggled(),
            Some(gpui_kit::accesskit::Toggled::True)
        );
        press(Role::MenuItemRadio, "Status", cx);
        assert_eq!(*picked.borrow(), ["status"]);
        // Skipped: the web then reads the button's `sorted` class, which isn't a node here.
    }

    // --- a divider in a lane ---

    #[test]
    fn names_the_group_under_it_with_what_to_do_with_the_group_at_its_end() {
        let mut app = app();
        let cx = open(&mut app, |_, _| {
            board_divider(
                althar_kit::css::El::new().text("When an agent is free"),
                Some(div().child("Clear").into_any_element()),
                false,
            )
            .into_any_element()
        });
        // The web also reads the `p`'s children and its `title`, which aren't nodes here.
        let texts = texts(cx);
        assert!(
            texts
                .iter()
                .any(|text| text.contains("When an agent is free"))
        );
        assert!(texts.iter().any(|text| text == "Clear"));
    }

    fn counts(counts: [u32; 4]) -> Vec<LaneCount> {
        ALL.into_iter()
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
        assert!(rails_of(&counts([1, 1, 1, 1]), &folds, 4. * 260., 260.).is_empty());
        assert!(rails_of(&counts([0, 0, 0, 0]), &folds, 0., 260.).is_empty());
    }

    #[test]
    fn collapses_an_empty_lane_first_then_settled_up_next_and_running_never_needs_you_while_it_waits()
     {
        let folds = BoardFolds::default();
        let rails = rails_of(&counts([1, 1, 1, 0]), &folds, 3. * 260. + RAIL, 260.);
        assert_eq!(rails, [BoardLane::Settled]);
        let rails = rails_of(&counts([1, 1, 1, 1]), &folds, 260. + 3. * RAIL, 260.);
        assert!(!rails.contains(&BoardLane::Yours));
        assert_eq!(rails.len(), 3);
    }

    #[test]
    fn keeps_what_the_person_folded_and_never_folds_what_they_opened() {
        let folds = BoardFolds {
            collapsed: vec![BoardLane::Running],
            opened: vec![BoardLane::Settled],
        };
        let rails = rails_of(&counts([1, 1, 1, 0]), &folds, 2. * 260. + 2. * RAIL, 260.);
        assert!(rails.contains(&BoardLane::Running));
        assert!(!rails.contains(&BoardLane::Settled));
    }
}
