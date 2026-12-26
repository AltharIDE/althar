//! Where a task's graph puts things (`thread/StepGraph/layout.ts`): a lane for each agent, a column for each step in the
//! order the steps ran, rounds of work one after another with a wider gap between them, and the lines between steps,
//! straight along a lane and turning at right angles in the gap before a card. Pure, so the drawing and how it is looked
//! at (the view: where it is panned to, how far zoomed) are worked out apart from the window. Numbers are `f64`, as the
//! web's are, so the lines' paths read as the web's do.

use althar_kit::foundations::vocabulary::GraphNodeState;

/// A card's size, on the canvas before zooming.
pub const CARD_W: f64 = 176.;
pub const CARD_H: f64 = 82.;
/// A lane's height, a card in its middle.
pub const LANE: f64 = CARD_H + 44.;
/// The gap between cards of a round, and the wider one between rounds.
const GAP: f64 = 48.;
const ROUND_GAP: f64 = 88.;
/// The canvas's own margin round what it draws.
const PAD: f64 = 40.;
/// The radius a line turns with.
const TURN: f64 = 8.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeLook {
    Done,
    Next,
    Live,
    You,
    Round,
}

#[derive(Clone, Debug)]
pub struct LayoutStep<'a> {
    pub id: &'a str,
    pub lane: &'a str,
    pub round: &'a str,
    pub state: GraphNodeState,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlacedCard {
    pub id: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlacedEdge {
    /// The card it goes into: there is one line into each card but the first.
    pub id: String,
    pub d: String,
    pub look: EdgeLook,
}

/// A round's span, from the line before it to the line after.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedRound {
    pub id: String,
    pub x: f64,
    pub w: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlacedLane {
    pub id: String,
    pub y: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub w: f64,
    pub h: f64,
    pub cards: Vec<PlacedCard>,
    pub edges: Vec<PlacedEdge>,
    pub rounds: Vec<PlacedRound>,
    pub lanes: Vec<PlacedLane>,
    /// The middle of the card where the task stands, else of the last; the middle of the canvas with none.
    pub focus: (f64, f64),
}

/// Whether a step is where the task stands: at work, or waiting on someone.
pub fn is_current(state: GraphNodeState) -> bool {
    matches!(
        state,
        GraphNodeState::Now
            | GraphNodeState::Waiting
            | GraphNodeState::Held
            | GraphNodeState::Proposed
    )
}

/// A line's look, by where it goes: into the card at work, live; into one that waits on you, yours; between done
/// steps, done.
fn look_of(from: GraphNodeState, to: GraphNodeState) -> EdgeLook {
    match to {
        GraphNodeState::Now => EdgeLook::Live,
        GraphNodeState::Waiting | GraphNodeState::Proposed => EdgeLook::You,
        _ if from == GraphNodeState::Done && to == GraphNodeState::Done => EdgeLook::Done,
        _ => EdgeLook::Next,
    }
}

/// Out of one card's right side into the next's left: straight along a lane, else across at right angles, its corners
/// rounded.
pub fn across(x1: f64, y1: f64, x2: f64, y2: f64) -> String {
    if y1 == y2 {
        return format!("M {x1} {y1} H {x2}");
    }
    let turn_at = x2 - GAP / 2.;
    let down = if y2 > y1 { 1. } else { -1. };
    let r = TURN.min((y2 - y1).abs() / 2.);
    format!(
        "M {x1} {y1} H {} Q {turn_at} {y1} {turn_at} {} V {} Q {turn_at} {y2} {} {y2} H {x2}",
        turn_at - r,
        y1 + down * r,
        y2 - down * r,
        turn_at + r,
    )
}

/// Places a task's steps, in the order given, each in its lane's row and its own column; a step whose lane isn't given
/// has nowhere to go and is left out. Rounds follow in the order their steps first come.
pub fn layout_of(lanes: &[&str], steps: &[LayoutStep]) -> Layout {
    let row = |id: &str| lanes.iter().position(|lane| *lane == id);
    let card_y = |index: usize| PAD + index as f64 * LANE + (LANE - CARD_H) / 2.;
    let mut cards: Vec<PlacedCard> = Vec::new();
    let mut edges: Vec<PlacedEdge> = Vec::new();
    let mut rounds: Vec<PlacedRound> = Vec::new();
    let mut x = PAD + ROUND_GAP / 2.;
    // The last card placed: where it is, its state and its round.
    let mut last: Option<(f64, f64, GraphNodeState, &str)> = None;
    for step in steps {
        let Some(index) = row(step.lane) else {
            continue;
        };
        let opens = last.is_none_or(|(_, _, _, round)| round != step.round);
        if opens && last.is_some() {
            x += ROUND_GAP - GAP;
        }
        if opens {
            rounds.push(PlacedRound {
                id: step.round.to_string(),
                x: x - ROUND_GAP / 2.,
                w: 0.,
            });
        }
        let y = card_y(index);
        if let Some((lx, ly, lstate, _)) = last {
            edges.push(PlacedEdge {
                id: step.id.to_string(),
                d: across(lx + CARD_W, ly + CARD_H / 2., x, y + CARD_H / 2.),
                look: if opens {
                    EdgeLook::Round
                } else {
                    look_of(lstate, step.state)
                },
            });
        }
        cards.push(PlacedCard {
            id: step.id.to_string(),
            x,
            y,
        });
        last = Some((x, y, step.state, step.round));
        x += CARD_W + GAP;
    }
    // Each round reaches the line before the next, the last as far past its last card as the first starts before its
    // first.
    let end = x - GAP + ROUND_GAP / 2.;
    let starts: Vec<f64> = rounds.iter().map(|round| round.x).collect();
    for (index, round) in rounds.iter_mut().enumerate() {
        round.w = starts.get(index + 1).copied().unwrap_or(end) - round.x;
    }
    let h = PAD * 2. + lanes.len() as f64 * LANE;
    let w = end + PAD;
    let current = steps
        .iter()
        .rev()
        .find(|step| is_current(step.state) && row(step.lane).is_some());
    let at = current
        .and_then(|current| cards.iter().find(|card| card.id == current.id))
        .or(cards.last());
    Layout {
        w,
        h,
        cards: cards.clone(),
        edges,
        rounds,
        lanes: lanes
            .iter()
            .enumerate()
            .map(|(index, id)| PlacedLane {
                id: id.to_string(),
                y: PAD + index as f64 * LANE,
            })
            .collect(),
        focus: match at {
            None => (w / 2., h / 2.),
            Some(at) => (at.x + CARD_W / 2., at.y + CARD_H / 2.),
        },
    }
}

/// How the canvas is looked at: where its top left is on screen, and how far it is zoomed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub x: f64,
    pub y: f64,
    pub k: f64,
}

/// The room the canvas has on screen, and what covers its left and top (the agents, the markers).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub w: f64,
    pub h: f64,
    pub left: f64,
    pub top: f64,
}

pub const ZOOM_MIN: f64 = 0.3;
pub const ZOOM_MAX: f64 = 1.6;
/// The smallest zoom it opens at to show a task whole; below it, it opens readable on where the task stands.
const WHOLE: f64 = 0.8;
/// The zoom it opens at, and goes back to, where the whole wouldn't be readable.
const READABLE: f64 = 0.9;

fn clamp(n: f64, lo: f64, hi: f64) -> f64 {
    n.max(lo).min(hi)
}

/// All of it, as large as fits and never larger than life: centred across, its lanes from the top, under the markers.
pub fn fit_view(layout: &Layout, room: Room) -> View {
    let aw = room.w - room.left;
    let ah = room.h - room.top;
    let k = clamp(
        (aw / layout.w).min(ah / layout.h).min(1.),
        ZOOM_MIN,
        ZOOM_MAX,
    );
    View {
        k,
        x: room.left + (aw - layout.w * k) / 2.,
        y: room.top,
    }
}

/// Where the task stands, in the middle, at least readable.
pub fn now_view(layout: &Layout, room: Room, k: f64) -> View {
    let at = k.max(READABLE);
    View {
        k: at,
        x: room.left + (room.w - room.left) / 2. - layout.focus.0 * at,
        y: room.top + (room.h - room.top) / 2. - layout.focus.1 * at,
    }
}

/// Where it opens: all of it, where that is readable; else readable, with the round at work from its start where the
/// step at work still shows, or else that step a little right of the middle.
pub fn opening_view(layout: &Layout, room: Room) -> View {
    let fit = fit_view(layout, room);
    if fit.k >= WHOLE {
        return fit;
    }
    let k = READABLE;
    let aw = room.w - room.left;
    let ah = room.h - room.top;
    let w = layout.w * k;
    let h = layout.h * k;
    let start = layout.rounds.last().map_or(0., |round| round.x);
    let from_start = (layout.focus.0 + CARD_W / 2. - start) * k <= aw - 24.;
    // From its start, the line before it tucked under the agents' edge, so the two don't read as a double line.
    let x = if from_start {
        room.left - 1. - start * k
    } else {
        // `clamp(n, lo, hi)` as the web's: `lo` is the smaller bound it names first, as `Math.min(hi, Math.max(lo, n))`.
        clamp(
            room.left + aw * 0.62 - layout.focus.0 * k,
            room.left + aw - w,
            room.left,
        )
    };
    View {
        k,
        x: if w <= aw {
            room.left + (aw - w) / 2.
        } else {
            x
        },
        y: if h <= ah {
            room.top
        } else {
            clamp(
                room.top + ah / 2. - layout.focus.1 * k,
                room.top + ah - h,
                room.top,
            )
        },
    }
}

/// Zoomed by a factor about a point on screen, which stays where it is.
pub fn zoom_about(view: View, factor: f64, point: (f64, f64)) -> View {
    let k = clamp(view.k * factor, ZOOM_MIN, ZOOM_MAX);
    View {
        k,
        x: point.0 - (point.0 - view.x) * (k / view.k),
        y: point.1 - (point.1 - view.y) * (k / view.k),
    }
}

/// Moved just enough that a card is in the room, with a margin; as it is where the card already shows.
pub fn showing(view: View, card: &PlacedCard, room: Room, margin: f64) -> View {
    let left = view.x + card.x * view.k;
    let top = view.y + card.y * view.k;
    let right = left + CARD_W * view.k;
    let bottom = top + CARD_H * view.k;
    let dx = if left < room.left + margin {
        room.left + margin - left
    } else if right > room.w - margin {
        room.w - margin - right
    } else {
        0.
    };
    let dy = if top < room.top + margin {
        room.top + margin - top
    } else if bottom > room.h - margin {
        room.h - margin - bottom
    } else {
        0.
    };
    if dx == 0. && dy == 0. {
        view
    } else {
        View {
            x: view.x + dx,
            y: view.y + dy,
            ..view
        }
    }
}

/// A round marker's room: the padding before it, and the gap kept between it and the next one.
pub const MARKER_PAD: f64 = 10.;
pub const MARKER_GAP: f64 = 6.;

/// A round's span on the strip, in pixels: where it starts (below 0 where it panned off to the left) and how wide it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkerSpan {
    pub from: f64,
    pub w: f64,
}

/// How wide a marker is whole, and without its "· 57m later".
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MarkerSize {
    pub full: f64,
    pub bare: f64,
}

/// Where a marker goes on the strip, how wide it is, and whether it keeps its "· 57m later".
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkerSlot {
    pub left: f64,
    pub width: f64,
    pub after: bool,
}

/// Where each round's marker goes. One holds at the strip's left edge while its round is in view past it, and the next
/// round's marker pushes it out as it arrives, like a sticky header; none passes its round's end, so no two ever
/// overlap. A label wider than its round drops its "after" first, then is cut (its `width` is less than its size). A
/// marker wholly out of view is `None`.
pub fn marker_slots(spans: &[MarkerSpan], sizes: &[MarkerSize]) -> Vec<Option<MarkerSlot>> {
    spans
        .iter()
        .enumerate()
        .map(|(index, span)| {
            let size = sizes.get(index).copied().unwrap_or_default();
            let room = (span.w - MARKER_PAD - MARKER_GAP).max(0.);
            let after = size.full <= room;
            let width = if after {
                size.full
            } else {
                size.bare.min(room)
            };
            let left = if span.from >= 0. {
                span.from
            } else {
                (span.from + span.w - MARKER_PAD - width - MARKER_GAP).min(0.)
            };
            (left + MARKER_PAD + width > 0.).then_some(MarkerSlot { left, width, after })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use GraphNodeState as S;

    const LANES: [&str; 3] = ["lead", "reviewer", "althar"];

    fn step<'a>(id: &'a str, lane: &'a str, round: &'a str, state: S) -> LayoutStep<'a> {
        LayoutStep {
            id,
            lane,
            round,
            state,
        }
    }

    fn the_loop() -> Vec<LayoutStep<'static>> {
        vec![
            step("implement", "lead", "r1", S::Done),
            step("review-1", "reviewer", "r1", S::Done),
            step("settle-1", "lead", "r1", S::Now),
            step("review-2", "reviewer", "r1", S::Next),
            step("publish", "althar", "r1", S::Next),
        ]
    }

    #[test]
    fn puts_each_step_in_its_lanes_row_and_its_own_column_in_the_order_given() {
        let steps = the_loop();
        let layout = layout_of(&LANES, &steps);
        let ids: Vec<&str> = layout.cards.iter().map(|card| card.id.as_str()).collect();
        assert_eq!(ids, steps.iter().map(|one| one.id).collect::<Vec<_>>());
        let (implement, review, settle) = (&layout.cards[0], &layout.cards[1], &layout.cards[2]);
        assert_eq!(review.x - implement.x, settle.x - review.x);
        assert_eq!(review.y - implement.y, LANE);
        assert_eq!(settle.y, implement.y);
        let ys: Vec<f64> = layout.lanes.iter().map(|lane| lane.y).collect();
        assert_eq!(ys, vec![40., 40. + LANE, 40. + 2. * LANE]);
        assert_eq!(layout.h, 80. + 3. * LANE);
    }

    #[test]
    fn draws_a_line_into_each_card_but_the_first_its_look_from_where_it_goes() {
        let steps = vec![
            the_loop()[0].clone(),
            the_loop()[1].clone(),
            step("settle-1", "lead", "r1", S::Waiting),
            step("review-2", "reviewer", "r1", S::Proposed),
            step("publish", "althar", "r1", S::Now),
            step("follow-up", "lead", "r2", S::Next),
            step("review-3", "reviewer", "r2", S::Next),
        ];
        let layout = layout_of(&LANES, &steps);
        let got: Vec<(&str, EdgeLook)> = layout
            .edges
            .iter()
            .map(|e| (e.id.as_str(), e.look))
            .collect();
        assert_eq!(
            got,
            vec![
                ("review-1", EdgeLook::Done),
                ("settle-1", EdgeLook::You),
                ("review-2", EdgeLook::You),
                ("publish", EdgeLook::Live),
                ("follow-up", EdgeLook::Round),
                ("review-3", EdgeLook::Next),
            ]
        );
    }

    #[test]
    fn runs_a_line_straight_along_a_lane_and_across_at_right_angles_between_lanes() {
        assert_eq!(across(0., 10., 50., 10.), "M 0 10 H 50");
        assert_eq!(
            across(0., 10., 100., 110.),
            "M 0 10 H 68 Q 76 10 76 18 V 102 Q 76 110 84 110 H 100"
        );
        assert_eq!(
            across(0., 110., 100., 10.),
            "M 0 110 H 68 Q 76 110 76 102 V 18 Q 76 10 84 10 H 100"
        );
        assert_eq!(
            across(0., 10., 100., 14.),
            "M 0 10 H 74 Q 76 10 76 12 V 12 Q 76 14 78 14 H 100"
        );
    }

    #[test]
    fn opens_a_wider_gap_where_a_round_starts_each_round_reaching_to_the_line_before_the_next() {
        let steps = vec![
            the_loop()[0].clone(),
            the_loop()[1].clone(),
            step("follow-up", "lead", "r2", S::Now),
        ];
        let layout = layout_of(&LANES, &steps);
        let (first, second) = (&layout.rounds[0], &layout.rounds[1]);
        let ids: Vec<&str> = layout
            .rounds
            .iter()
            .map(|round| round.id.as_str())
            .collect();
        assert_eq!(ids, vec!["r1", "r2"]);
        assert_eq!(first.x + first.w, second.x);
        let (review, follow_up) = (&layout.cards[1], &layout.cards[2]);
        assert_eq!(follow_up.x - (review.x + CARD_W), 88.);
        assert_eq!(second.x, review.x + CARD_W + 44.);
        assert_eq!(layout.w, second.x + second.w + 40.);
    }

    #[test]
    fn leaves_out_a_step_whose_lane_it_doesnt_have() {
        let steps = vec![
            the_loop()[0].clone(),
            the_loop()[1].clone(),
            step("lost", "nobody", "r1", S::Done),
            the_loop()[2].clone(),
        ];
        let layout = layout_of(&LANES, &steps);
        let cards: Vec<&str> = layout.cards.iter().map(|card| card.id.as_str()).collect();
        assert_eq!(cards, vec!["implement", "review-1", "settle-1"]);
        let edges: Vec<&str> = layout.edges.iter().map(|edge| edge.id.as_str()).collect();
        assert_eq!(edges, vec!["review-1", "settle-1"]);
    }

    #[test]
    fn stands_where_the_task_does() {
        let layout = layout_of(&LANES, &the_loop());
        let settle = &layout.cards[2];
        assert_eq!(
            layout.focus,
            (settle.x + CARD_W / 2., settle.y + CARD_H / 2.)
        );
        let done_steps: Vec<LayoutStep> = the_loop()[..2]
            .iter()
            .map(|one| LayoutStep {
                state: S::Done,
                ..one.clone()
            })
            .collect();
        let done = layout_of(&LANES, &done_steps);
        assert_eq!(done.focus.0, done.cards[1].x + CARD_W / 2.);
        let empty = layout_of(&LANES, &[]);
        assert_eq!(empty.focus, (empty.w / 2., empty.h / 2.));
        assert!(
            [S::Now, S::Waiting, S::Held, S::Proposed]
                .into_iter()
                .all(is_current)
        );
        assert!(
            ![S::Done, S::Next, S::Added, S::Stopped]
                .into_iter()
                .any(is_current)
        );
    }

    const ROOM: Room = Room {
        w: 1440.,
        h: 720.,
        left: 168.,
        top: 44.,
    };

    fn long() -> Layout {
        let steps: Vec<LayoutStep> = (0..16)
            .map(|i| LayoutStep {
                id: Box::leak(format!("s{i}").into_boxed_str()),
                lane: if i % 2 == 0 { "lead" } else { "reviewer" },
                round: if i < 12 { "r1" } else { "r2" },
                state: if i == 13 { S::Now } else { S::Done },
            })
            .collect();
        layout_of(&LANES, &steps)
    }

    #[test]
    fn opens_on_all_of_it_where_all_of_it_is_readable_never_larger_than_life() {
        let short = layout_of(&LANES, &the_loop());
        let view = opening_view(&short, ROOM);
        assert_eq!(view, fit_view(&short, ROOM));
        assert_eq!(view.k, 1.);
        assert_eq!(
            view.x + short.w * view.k / 2.,
            ROOM.left + (ROOM.w - ROOM.left) / 2.
        );
    }

    #[test]
    fn opens_readable_on_the_round_at_work_from_its_start_where_all_of_it_wouldnt_be() {
        let long = long();
        let view = opening_view(&long, ROOM);
        assert_eq!(view.k, 0.9);
        assert_eq!(view.x, ROOM.left - 1. - long.rounds[1].x * 0.9);
    }

    #[test]
    fn opens_on_the_step_at_work_where_the_round_at_work_is_too_long_to_show_from_its_start() {
        let narrow = Room { w: 600., ..ROOM };
        let steps: Vec<LayoutStep> = (0..12)
            .map(|i| LayoutStep {
                id: Box::leak(format!("s{i}").into_boxed_str()),
                lane: "lead",
                round: "r1",
                state: if i == 10 { S::Now } else { S::Done },
            })
            .collect();
        let one = layout_of(&LANES, &steps);
        let view = opening_view(&one, narrow);
        let focus = view.x + one.focus.0 * view.k;
        assert!(focus > narrow.left);
        assert!(focus < narrow.w);
    }

    #[test]
    fn fits_all_of_it_comes_back_to_where_the_task_stands_and_zooms_about_a_point_that_stays_put() {
        let long = long();
        assert!(fit_view(&long, ROOM).k < 1.);
        let now = now_view(&long, ROOM, 0.5);
        assert_eq!(now.k, 0.9);
        assert_eq!(
            now.x + long.focus.0 * now.k,
            ROOM.left + (ROOM.w - ROOM.left) / 2.
        );
        let view = View {
            x: 10.,
            y: 20.,
            k: 1.,
        };
        let zoomed = zoom_about(view, 2., (110., 120.));
        assert_eq!(zoomed.k, 1.6);
        assert_eq!((110. - zoomed.x) / zoomed.k, (110. - view.x) / view.k);
        assert_eq!(zoom_about(view, 0.01, (0., 0.)).k, ZOOM_MIN);
    }

    #[test]
    fn moves_just_enough_to_show_a_card_and_not_at_all_where_it_shows() {
        let view = View {
            x: 0.,
            y: 0.,
            k: 1.,
        };
        let card = PlacedCard {
            id: "c".into(),
            x: 2000.,
            y: 900.,
        };
        let moved = showing(view, &card, ROOM, 24.);
        assert_eq!(moved.x + card.x + CARD_W, ROOM.w - 24.);
        assert_eq!(moved.y + card.y + CARD_H, ROOM.h - 24.);
        let behind = showing(
            view,
            &PlacedCard {
                id: "c".into(),
                x: 0.,
                y: 0.,
            },
            ROOM,
            24.,
        );
        assert_eq!((behind.x, behind.y), (ROOM.left + 24., ROOM.top + 24.));
        let inside = PlacedCard {
            id: "c".into(),
            x: 400.,
            y: 200.,
        };
        assert_eq!(showing(view, &inside, ROOM, 24.), view);
    }

    const SIZE: MarkerSize = MarkerSize {
        full: 120.,
        bare: 90.,
    };

    fn span(from: f64, w: f64) -> MarkerSpan {
        MarkerSpan { from, w }
    }

    #[test]
    fn puts_a_marker_at_its_rounds_start_whole_where_it_fits() {
        assert_eq!(
            marker_slots(&[span(40., 400.)], &[SIZE]),
            vec![Some(MarkerSlot {
                left: 40.,
                width: 120.,
                after: true
            })]
        );
    }

    #[test]
    fn holds_a_marker_at_the_left_edge_while_its_round_shows_past_it() {
        assert_eq!(
            marker_slots(&[span(-100., 400.)], &[SIZE]),
            vec![Some(MarkerSlot {
                left: 0.,
                width: 120.,
                after: true
            })]
        );
    }

    #[test]
    fn has_the_next_marker_push_a_held_one_out_to_the_left() {
        let slots = marker_slots(&[span(-100., 180.), span(80., 300.)], &[SIZE, SIZE]);
        assert_eq!(
            slots[0],
            Some(MarkerSlot {
                left: 80. - MARKER_GAP - MARKER_PAD - 120.,
                width: 120.,
                after: true
            })
        );
    }

    #[test]
    fn drops_the_after_first_then_cuts_the_label_in_a_round_narrower_than_it() {
        let slots = marker_slots(&[span(0., 120.), span(200., 60.)], &[SIZE, SIZE]);
        assert_eq!(
            slots[0],
            Some(MarkerSlot {
                left: 0.,
                width: 90.,
                after: false
            })
        );
        assert_eq!(
            slots[1],
            Some(MarkerSlot {
                left: 200.,
                width: 60. - MARKER_PAD - MARKER_GAP,
                after: false
            })
        );
    }

    #[test]
    fn leaves_out_a_marker_pushed_wholly_out_of_view() {
        assert_eq!(marker_slots(&[span(-300., 100.)], &[SIZE]), vec![None]);
    }

    #[test]
    fn never_overlaps_two_markers_at_any_pan_with_short_rounds_in_a_row() {
        let widths = [90., 140., 60., 200., 75.];
        let mut pan = -400.;
        while pan <= 900. {
            let mut x = pan;
            let spans: Vec<MarkerSpan> = widths
                .iter()
                .map(|&w| {
                    let one = span(x, w);
                    x += w;
                    one
                })
                .collect();
            let slots = marker_slots(&spans, &[SIZE; 5]);
            let placed: Vec<(usize, f64, f64)> = slots
                .iter()
                .enumerate()
                .filter_map(|(i, slot)| {
                    slot.map(|s| (i, s.left + MARKER_PAD, s.left + MARKER_PAD + s.width))
                })
                .collect();
            for (at, (index, _, to)) in placed.iter().enumerate() {
                let span = spans[*index];
                assert!(*to <= span.from + span.w);
                if let Some((_, from, _)) = placed.get(at + 1) {
                    assert!(*to + MARKER_GAP <= from - MARKER_PAD + 1e-9);
                }
            }
            pan += 7.;
        }
    }
}
